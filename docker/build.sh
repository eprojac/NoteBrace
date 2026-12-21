#!/bin/bash
# Tests NoteBrace and makes its packages in containers. It needs nothing but Docker with buildx.
#
#   docker/build.sh linux [BASE]     .deb and .tar.gz into dist/linux, built on BASE (ubuntu:22.04)
#   docker/build.sh windows          installer and .zip into dist/windows
#   docker/build.sh all [BASE]       both
#   docker/build.sh try [DISTRIBUTION]...
#                                    installs the packages of dist/linux on fresh distributions, uses the
#                                    app there and removes it: ubuntu:22.04 ubuntu:24.04 debian:12 debian:13
#
#   --no-tests    before any of them: makes the packages without running the tests first
#   --only-tests  the other way round
#
# CPUS limits how many processors it uses, such as CPUS=8. Everything stays inside Docker but the
# packages; "docker builder prune" frees the space.
set -euo pipefail
cd "$(dirname "$0")/.."

tests=yes packages=yes
while :; do
  case ${1:-} in
    --no-tests) tests=no ;;
    --only-tests) packages=no ;;
    *) break ;;
  esac
  shift
done

# stage SYSTEM STAGE [OPTION]...    builds one stage of docker/SYSTEM.Dockerfile
stage() {
  local system=$1 stage=$2
  shift 2
  local limits=()
  if [ -n "${CPUS:-}" ]; then limits=(--build-arg "JOBS=$CPUS"); fi
  docker buildx build --progress=plain --file "docker/$system.Dockerfile" --target "$stage" ${limits[@]+"${limits[@]}"} "$@" .
}

# Files of an earlier version would be taken for new ones.
fresh() {
  rm -rf "dist/$1"
  mkdir -p "dist/$1"
}

linux() {
  local base=(--build-arg "BASE=${1:-ubuntu:22.04}")
  if [ $tests = yes ]; then stage linux test "${base[@]}" --output type=cacheonly; fi
  if [ $packages = no ]; then return; fi
  fresh linux
  stage linux packages "${base[@]}" --output type=local,dest=dist/linux
  try "${1:-ubuntu:22.04}"
}

windows() {
  if [ $tests = yes ]; then stage windows test --output type=cacheonly; fi
  if [ $packages = no ]; then return; fi
  fresh windows
  stage windows packages --output type=local,dest=dist/windows
  stage windows try --build-context dist=dist/windows --output type=cacheonly
}

try() {
  local distribution
  for distribution in "$@"; do
    stage linux try --build-context dist=dist/linux --build-arg "TRY=$distribution" --output type=cacheonly
    echo "The packages work on $distribution"
  done
}

what=${1:-}
[ $# -eq 0 ] || shift
case $what in
  linux) linux "${1:-}" ;;
  windows) windows ;;
  all)
    # Not joined by &&, which would let a step that fails in the first one pass.
    linux "${1:-}"
    windows
    ;;
  try)
    if [ $# -eq 0 ]; then set -- ubuntu:22.04 ubuntu:24.04 debian:12 debian:13; fi
    try "$@"
    ;;
  *)
    sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
