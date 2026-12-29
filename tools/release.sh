#!/bin/bash
# Makes the store-free game for Macs, signs it, has Apple notarize it, and publishes it on GitHub.
#
#   tools/release.sh               release the version set in Cargo.toml
#   tools/release.sh --try         only test and build, with the best certificate there is; publishes nothing
#   tools/release.sh --skip-tests  leave out the tests, which open the game's window for some minutes
#
# Before a release: set the new version in Cargo.toml, run `cargo check`, commit, and push.
# The script makes the tag. Versions before 1.0.0 are betas: 0.1.1 gets the tag beta-0.1.1.

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
profile=eklab-notary # made once with `xcrun notarytool store-credentials eklab-notary`

die() { echo "Error: $*" >&2; exit 1; }
step() { printf '\n==> %s\n' "$*"; }
find_identity() { # $1: kind of certificate. Prints its fingerprint, the first if there are several
  security find-identity -v -p codesigning | awk -v kind="\"$1: " 'index($0, kind) { print $2; exit }'
}

try=0 tests=1
for arg in "$@"; do
  case $arg in
    --try) try=1 ;;
    --skip-tests) tests=0 ;;
    *) sed -n '2,/^$/s/^# \{0,1\}//p' tools/release.sh >&2; exit 2 ;;
  esac
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "unexpected version: $version"
tag=$version title="TrackGame $version" kind=()
if [[ $version == 0.* ]]; then tag=beta-$version title="TrackGame beta $version" kind=(--prerelease --latest=false); fi

identity=$(find_identity 'Developer ID Application')
if [[ $try -eq 1 ]]; then
  [[ -n $identity ]] || identity=$(find_identity 'Apple Development')
else
  step "Checking that $title can be released"
  [[ -n $identity ]] || die 'no "Developer ID Application" certificate in the Keychain'
  xcrun notarytool history --keychain-profile "$profile" > /dev/null 2>&1 ||
    die "cannot log in to Apple's notary service. Run: xcrun notarytool store-credentials $profile"
  gh auth status > /dev/null 2>&1 || die "not logged in to GitHub. Run: gh auth login"
  [[ -z $(git status --porcelain) ]] || die "there are changes that are not committed"
  git fetch --quiet --tags origin
  [[ -n $(git branch --remotes --contains HEAD) ]] || die "push your commits first"
  commit=$(git rev-parse HEAD)
  ! gh release view "$tag" > /dev/null 2>&1 || die "$tag is already released. Set a new version first"
  if git rev-parse -q --verify "refs/tags/$tag" > /dev/null; then
    [[ $(git rev-parse "$tag^{commit}") == "$commit" ]] || die "tag $tag exists on another commit"
  fi
fi

if [[ $tests -eq 1 ]]; then
  step "Testing"
  cargo clippy --release --locked --workspace --all-targets -- -D warnings
  cargo clippy --release --locked -p trackgame --features steam,demo -- -D warnings
  cargo test --release --locked --workspace
  cargo build --release --locked
  for script in tests/play/*.txt; do echo "$script"; ./target/release/trackgame --play "$script"; done
fi

step "Building and signing"
if [[ $try -eq 1 ]]; then
  SIGN=$identity tools/pack.sh plain
  step "Test build done. Nothing was notarized or published"
  exit 0
fi
SIGN=$identity NOTARY=$profile tools/pack.sh plain
app=target/pack/plain-mac/TrackGame.app zip=target/pack/plain-mac/TrackGame-mac.zip
xcrun stapler validate "$app"
spctl --assess --type execute --verbose "$app"
(cd "${zip%/*}" && shasum -a 256 "${zip##*/}" > "${zip##*/}.sha256")

step "Publishing $tag"
[[ -z $(git status --porcelain) && $(git rev-parse HEAD) == "$commit" ]] ||
  die "the project changed during the build, so nothing was published. The game is in ${zip%/*}"
macs="a Mac with Apple Silicon (M1 or newer)"
[[ $(lipo -archs "$app/Contents/MacOS/trackgame") != *x86_64* ]] || macs="a Mac with Apple Silicon or Intel"
notes=$(mktemp)
trap 'rm -f "$notes"' EXIT
cat > "$notes" <<END
Needs $macs and macOS 12 or later.

Download \`TrackGame-mac.zip\`, open it, and start TrackGame. The app is signed and notarized by Apple.
END
git rev-parse -q --verify "refs/tags/$tag" > /dev/null || git tag "$tag" "$commit"
git push origin "refs/tags/$tag"
gh release create "$tag" "$zip" "$zip.sha256" ${kind[@]+"${kind[@]}"} --verify-tag --title "$title" \
  --notes-file "$notes" --generate-notes
