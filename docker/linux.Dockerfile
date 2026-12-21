# syntax=docker/dockerfile:1
#
# Tests NoteBrace on Linux and makes its packages. docker/build.sh runs it; docs/building.md explains it.
#
#   tools     a distribution with Rust and what the build and the tests need
#   test      formatting, lints and every test, on a virtual screen with a software graphics driver
#   build     the release programs and the packages
#   packages  nothing but the packages, for `docker build --output`
#   try       a fresh distribution without any build tools: the packages are installed, used and removed
#
# Build the packages on the oldest distribution that should run them: a program needs the C library
# it was built with or a newer one.
ARG BASE=ubuntu:22.04
ARG RUST=1.100
# The distribution that the packages are tried on.
ARG TRY=ubuntu:24.04

FROM rust:${RUST}-slim-bookworm AS rust

FROM ${BASE} AS tools
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates file gcc git libc6-dev libfontconfig-dev pkg-config python3 \
      dbus desktop-file-utils libegl1 libgl1-mesa-dri libvulkan1 libx11-xcb1 libxcursor1 libxi6 \
      libxkbcommon-x11-0 mesa-vulkan-drivers shared-mime-info xauth xdg-utils xvfb \
    && rm -rf /var/lib/apt/lists/*
COPY --from=rust /usr/local/cargo /usr/local/cargo
COPY --from=rust /usr/local/rustup /usr/local/rustup
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN rustup component add clippy rustfmt
# Tests about missing permissions mean nothing for root, so an ordinary user builds and tests.
RUN useradd --uid 4242 --create-home builder && mkdir -p /src /out && chown builder /src /out \
    && chown -R builder /usr/local/cargo
USER builder
WORKDIR /src

FROM tools AS source
# How many files are compiled at once; "default" is one for each processor.
ARG JOBS=default
ENV CARGO_BUILD_JOBS=$JOBS
# Two builds at once do not disturb each other: the second waits for the folder.
ENV CARGO_TARGET_DIR=/target CARGO_INCREMENTAL=0
COPY --chown=builder . .

FROM source AS test
ARG BASE
ENV NOTEBRACE_NEED_SCREEN=1
RUN --mount=type=cache,target=/usr/local/cargo/registry,uid=4242,gid=4242 \
    --mount=type=cache,target=/usr/local/cargo/git,uid=4242,gid=4242 \
    --mount=type=cache,id=notebrace-$BASE,target=/target,uid=4242,gid=4242,sharing=locked \
    cargo fmt --all --check \
    && cargo clippy --workspace --all-targets --locked -- -D warnings \
    && xvfb-run -a -s -noreset cargo test --workspace --locked

FROM source AS build
ARG BASE
RUN --mount=type=cache,target=/usr/local/cargo/registry,uid=4242,gid=4242 \
    --mount=type=cache,target=/usr/local/cargo/git,uid=4242,gid=4242 \
    --mount=type=cache,id=notebrace-$BASE,target=/target,uid=4242,gid=4242,sharing=locked \
    DIST=/out packaging/linux/package.sh

FROM scratch AS packages
COPY --from=build /out /

# build.sh names the folder with the packages as the context "dist".
FROM ${TRY} AS try
ENV DEBIAN_FRONTEND=noninteractive
COPY --from=dist / /packages/
COPY docker/smoke.sh /
RUN apt-get update && apt-get install -y /packages/notebrace_*.deb procps xauth xvfb \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --create-home somebody
USER somebody
ENV HOME=/home/somebody
RUN xvfb-run -a -s -noreset /smoke.sh
USER root
# Nothing stays behind, and the archive works as well.
RUN apt-get purge -y notebrace && test -z "$(find /usr -iname '*notebrace*')"
USER somebody
RUN cd /tmp && tar xzf /packages/notebrace-*.tar.gz && notebrace-*/install.sh \
    && test "$($HOME/.local/bin/notebrace --version)" \
    && notebrace-*/install.sh --remove && test -z "$(find $HOME/.local -iname '*notebrace*')"
