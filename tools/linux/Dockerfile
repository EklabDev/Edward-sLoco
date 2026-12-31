# Where `tools/pack.sh linux` builds the game: for PCs, also on a Mac with Apple Silicon.
# An old Debian, because the game then starts on every Linux that is not older.
FROM debian:bullseye-slim@sha256:e5b6442dd2e9684cf5e87d8338b5968f3b348636fc0be6d7850a381e3731a2bd
# From Debian's archive, as it was on the day that the image names: the usual servers drop old versions.
RUN sed -i -e '/^deb /d' -e 's/^# deb /deb /' /etc/apt/sources.list && echo 'Acquire::Check-Valid-Until "false"; Acquire::Retries "5";' > /etc/apt/apt.conf.d/99archive
RUN dpkg --add-architecture amd64 && apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl pkg-config libc6-dev gcc g++ gcc-x86-64-linux-gnu g++-x86-64-linux-gnu \
    libasound2-dev:amd64 libudev-dev:amd64 libwayland-dev:amd64 libxkbcommon-dev:amd64 && rm -rf /var/lib/apt/lists/*
ARG RUST
ENV RUSTUP_HOME=/rust CARGO_HOME=/rust PATH=/rust/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain $RUST --target x86_64-unknown-linux-gnu && chmod -R a+rwX /rust
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc CXX_x86_64_unknown_linux_gnu=x86_64-linux-gnu-g++ \
    PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR=/usr/lib/x86_64-linux-gnu/pkgconfig:/usr/share/pkgconfig
