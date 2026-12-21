# syntax=docker/dockerfile:1
#
# Builds NoteBrace for 64-bit Windows on Linux, tests it under Wine, and makes a .zip and an installer.
# docker/build.sh runs it; docs/building.md explains it.
#
#   tools     Debian with Rust, the MinGW-w64 compiler, Wine and NSIS
#   test      every test under Wine, on a virtual screen with a software graphics driver
#   build     the release programs, the .zip and the installer
#   packages  nothing but the packages, for `docker build --output`
#   try       the installer is run under Wine, the app is used, and it is removed again
#
# It is an amd64 image on every computer: Wine runs the programs it builds.
ARG RUST=1.100

FROM --platform=linux/amd64 rust:${RUST}-slim-trixie AS rust

FROM --platform=linux/amd64 debian:13 AS tools
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates gcc git libc6-dev python3 zip \
      binutils-mingw-w64-x86-64 gcc-mingw-w64-x86-64 nsis \
      libgl1-mesa-dri libvulkan1 mesa-vulkan-drivers wine wine64 xauth xvfb \
    && rm -rf /var/lib/apt/lists/*
COPY --from=rust /usr/local/cargo /usr/local/cargo
COPY --from=rust /usr/local/rustup /usr/local/rustup
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN rustup component add clippy rustfmt && rustup target add x86_64-pc-windows-gnu
ENV CARGO_BUILD_TARGET=x86_64-pc-windows-gnu \
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine \
    WINEDEBUG=-all WINEPREFIX=/home/builder/.wine
RUN useradd --uid 4242 --create-home builder && mkdir -p /src /out && chown builder /src /out \
    && chown -R builder /usr/local/cargo
USER builder
WORKDIR /src

FROM tools AS source
# How many files are compiled at once; "default" is one for each processor.
ARG JOBS=default
ENV CARGO_BUILD_JOBS=$JOBS
ENV CARGO_TARGET_DIR=/target CARGO_INCREMENTAL=0
COPY --chown=builder . .

FROM source AS test
ENV WGPU_BACKEND=vulkan NOTEBRACE_NEED_SCREEN=1
RUN --mount=type=cache,target=/usr/local/cargo/registry,uid=4242,gid=4242 \
    --mount=type=cache,target=/usr/local/cargo/git,uid=4242,gid=4242 \
    --mount=type=cache,id=notebrace-windows,target=/target,uid=4242,gid=4242,sharing=locked \
    cargo clippy --workspace --all-targets --locked -- -D warnings \
    && xvfb-run -a -s -noreset cargo test --workspace --locked

FROM source AS build
RUN --mount=type=cache,target=/usr/local/cargo/registry,uid=4242,gid=4242 \
    --mount=type=cache,target=/usr/local/cargo/git,uid=4242,gid=4242 \
    --mount=type=cache,id=notebrace-windows,target=/target,uid=4242,gid=4242,sharing=locked \
    DIST=/out packaging/windows/package.sh

FROM scratch AS packages
COPY --from=build /out /

# The installer is run, the app is used, and it is taken away again. build.sh names the folder with the
# packages as the context "dist".
FROM tools AS try
COPY --from=dist / /packages/
COPY docker/smoke-windows.sh /
RUN xvfb-run -a -s -noreset env WGPU_BACKEND=vulkan /smoke-windows.sh
