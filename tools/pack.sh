#!/bin/zsh
# Makes the game as players get it, on a Mac:
#
#   tools/pack.sh plain    without any store, and a zip of it, in target/pack/plain-mac
#   tools/pack.sh windows  the same for Windows, without any store, in target/pack/plain-windows
#   tools/pack.sh linux    the same for Linux, in target/pack/plain-linux
#   tools/pack.sh          for Steam, in target/pack/mac
#   tools/pack.sh demo     the demo for Steam, in target/pack/demo-mac
#
# To sign it with your own certificate, which other Macs ask for, give its name:
#
#   SIGN="Developer ID Application: ..." tools/pack.sh
#
# and to have Apple check it too, the name of a profile that you made once with
# `xcrun notarytool store-credentials`:
#
#   SIGN="..." NOTARY=profile tools/pack.sh
set -e
[[ -z $1 || $1 == plain || $1 == windows || $1 == linux || $1 == demo ]] || { echo "There is no \"$1\", only plain, windows, linux and demo."; exit 1; }
cd ${0:A:h}/..

# Needs `brew install mingw-w64` and `rustup target add x86_64-pc-windows-gnu`.
if [[ $1 == windows ]]; then
  t=x86_64-pc-windows-gnu; to=target/pack/plain-windows
  # So that players need nothing besides the game.
  RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked -p trackgame --features packed --target $t --target-dir target/windows
  rm -rf $to; mkdir -p $to
  cp target/windows/$t/release/trackgame.exe $to/TrackGame.exe
  x86_64-w64-mingw32-strip $to/TrackGame.exe
  own=$(x86_64-w64-mingw32-objdump -p $to/TrackGame.exe | grep -iE 'DLL Name: (lib|vcruntime|msvcp)' || true)
  [[ -z $own ]] || { echo "Windows does not have these: $own"; exit 1; }
  (cd $to && zip -q -X TrackGame-windows.zip TrackGame.exe)
  echo "$to/TrackGame.exe, for x86_64"
  exit
fi

# Needs Docker, which has the Linux to build in: tools/linux/Dockerfile.
if [[ $1 == linux ]]; then
  t=x86_64-unknown-linux-gnu; to=target/pack/plain-linux; rust=${$(rustc --version)[(w)2]}
  docker build -q -t trackgame-linux --build-arg RUST=$rust tools/linux
  mkdir -p target/linux
  docker run --rm --cpus ${CPUS:-8} --user $(id -u):$(id -g) -v $PWD:/game:ro -v $PWD/target/linux:/out -w /game \
    -e RUSTUP_TOOLCHAIN=$rust -e CARGO_HOME=/out/cargo -e CARGO_TARGET_DIR=/out trackgame-linux \
    sh -c "cargo build --release --locked -p trackgame --features packed --target $t && x86_64-linux-gnu-strip -o /out/trackgame /out/$t/release/trackgame"
  rm -rf $to; mkdir -p $to/TrackGame
  cp target/linux/trackgame tools/icon.png $to/TrackGame/
  COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata --uid 0 --gid 0 --uname root --gname root -czf $to/TrackGame-linux.tar.gz -C $to TrackGame
  echo "$to/TrackGame/trackgame, for x86_64"
  exit
fi

features=steam; name=TrackGame; id=dev.eklab.trackgame; to=target/pack/mac
if [[ $1 == demo ]]; then features=steam,demo; name="TrackGame Demo"; id=$id.demo; to=target/pack/demo-mac; fi
if [[ $1 == plain ]]; then features=packed; to=target/pack/plain-mac; fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=12.0

# One program for both kinds of Mac, if Rust is set up for both.
programs=(); library=
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  if ! rustup target list --installed | grep -q $t; then echo "Without $t: rustup target add $t"; continue; fi
  cargo build --release --locked -p trackgame --features $features --target $t --target-dir target/steam
  programs+=target/steam/$t/release/trackgame
  # Where Cargo puts it depends on its version.
  [[ $1 == plain ]] || library=$(find target/steam/$t/release/build -name libsteam_api.dylib | head -1)
done

app="$to/$name.app"
rm -rf $to
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create $programs -output "$app/Contents/MacOS/trackgame"
strip -x "$app/Contents/MacOS/trackgame"
[[ -n $library ]] && cp $library "$app/Contents/MacOS/"
icons=$(mktemp -d)/icon.iconset; mkdir -p $icons
for s in 16 32 128 256 512; do
  sips -z $s $s tools/icon.png --out $icons/icon_${s}x$s.png > /dev/null
  sips -z $((s * 2)) $((s * 2)) tools/icon.png --out $icons/icon_${s}x$s@2x.png > /dev/null
done
iconutil -c icns $icons -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleIdentifier</key><string>$id</string>
<key>CFBundleExecutable</key><string>trackgame</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.simulation-games</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
END

# Without a name, only this Mac trusts it. Steam's overlay needs the rights in
# the file.
sign=(codesign --force --options runtime --sign ${SIGN:--})
[[ -n $SIGN ]] && sign+=--timestamp
if [[ -n $library ]]; then
  $sign "$app/Contents/MacOS/libsteam_api.dylib"
  sign+=(--entitlements tools/steam/rights.plist)
fi
$sign "$app"
codesign --verify --deep --strict "$app"
if [[ -n $NOTARY ]]; then
  ditto -c -k --keepParent "$app" $to/check.zip
  xcrun notarytool submit $to/check.zip --keychain-profile $NOTARY --wait
  xcrun stapler staple "$app"
  rm $to/check.zip
fi
[[ $1 == plain ]] && ditto -c -k --keepParent "$app" $to/TrackGame-mac.zip
echo "$app, for $(lipo -archs "$app/Contents/MacOS/trackgame")"
