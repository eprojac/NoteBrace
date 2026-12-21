#!/bin/sh
# Builds NoteBrace for web pages: apps/notebrace-web as WebAssembly, and the JavaScript that loads it, into
# $1 (default: packaging/web/npm/dist), which is what the npm package and the manual's live demo serve.
# Needs the Rust target wasm32-unknown-unknown and wasm-bindgen-cli of the same version as the wasm-bindgen
# package in Cargo.lock. See docs/web.md.
#
#   PROFILE=release   a quicker build, larger and slower to download (default: the profile "web")
#   KEEP_NAMES=1      keep the names of functions, for crash reports in the browser's console (+7 MB)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=${1:-$here/npm/dist}
profile=${PROFILE:-web}
target=${CARGO_TARGET_DIR:-$root/target}
want=$(sed -n '/^name = "wasm-bindgen"$/{n;s/version = "\(.*\)"/\1/p;}' "$root/Cargo.lock")
have=$(wasm-bindgen --version | cut -d' ' -f2)
if [ "$want" != "$have" ]; then
    echo "wasm-bindgen $have is installed, Cargo.lock has $want: cargo install wasm-bindgen-cli --version $want --locked" >&2
    exit 1
fi
cd "$root"
crate=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
npm=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$here/npm/package.json")
if [ "$crate" != "$npm" ]; then
    echo "packaging/web/npm/package.json has version $npm, Cargo.toml $crate: make them the same" >&2
    exit 1
fi
cargo build -p notebrace-web --target wasm32-unknown-unknown --profile "$profile"
names=--remove-name-section
if [ "${KEEP_NAMES:-}" = 1 ]; then names=; fi
rm -rf "$out"/notebrace_web* "$out/snippets" "$out/licences"
mkdir -p "$out"
wasm-bindgen --target web $names --out-dir "$out" --out-name notebrace_web "$target/wasm32-unknown-unknown/$profile/notebrace_web.wasm"
# What travels with the code of others in it.
"$root/packaging/licences.sh" wasm32-unknown-unknown "$out/licences" >/dev/null
echo "$(du -k "$out/notebrace_web_bg.wasm" | cut -f1) KB of WebAssembly in $out"
