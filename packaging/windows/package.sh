#!/bin/bash
# Builds the installer for Windows and a .zip with the same programs into dist/windows.
#
#   packaging/windows/package.sh
#
# It runs on Linux with MinGW-w64, NSIS and zip; docker/build.sh has them all. CARGO_TARGET_DIR is the
# build folder (target/ when not set), DIST the folder for the results (dist/windows when not set).
# RUSTFLAGS is not heeded.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
case ${DIST:-} in '' | /*) ;; *) DIST=$PWD/$DIST ;; esac
case ${CARGO_TARGET_DIR:-} in '' | /*) ;; *) CARGO_TARGET_DIR=$PWD/$CARGO_TARGET_DIR ;; esac
cd "$root"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
dist=${DIST:-$root/dist/windows}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
target=x86_64-pc-windows-gnu

# With these craft-proof would embed dictionaries whose notices NOTICE does not have.
unset CRAFT_I18N_DIR CRAFT_I18N_REQUIRED CRAFT_PROOF_EMBED
# The folders of whoever builds it, which often hold a name, stay out of the programs.
CARGO_ENCODED_RUSTFLAGS=$(printf -- '--remap-path-prefix=%s=%s\037--remap-path-prefix=%s=%s' \
  "${CARGO_HOME:-$HOME/.cargo}" /cargo "$root" /notebrace)
export CARGO_ENCODED_RUSTFLAGS

cargo build --locked --release --target $target -p notebrace -p notebrace-cli
made=$CARGO_TARGET_DIR/$target/release

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
files=$work/NoteBrace-$version
mkdir -p "$files" "$dist"
cp "$made/notebrace-app.exe" "$made/notebrace.exe" "$files/"
for program in "$files"/*.exe; do
  # A library of the compiler that is not part of Windows would be missing on other computers.
  if x86_64-w64-mingw32-objdump -p "$program" | grep -iE 'DLL Name: lib'; then
    echo "package.sh: $(basename "$program") needs a library that Windows does not have" >&2
    exit 1
  fi
done
packaging/licences.sh $target "$files/Licences"
cp /usr/share/doc/mingw-w64-common/copyright "$files/Licences/mingw-w64.txt"

rm -f "$dist/NoteBrace-$version-windows-x64.zip"
(cd "$work" && zip -qrX9 "$dist/NoteBrace-$version-windows-x64.zip" "NoteBrace-$version")
makensis -V2 -INPUTCHARSET UTF8 "-DVERSION=$version" "-DFILES=$files" "-DICON=$root/assets/app-icon/icon.ico" \
  "-DOUT=$dist/NoteBrace-$version-windows-x64-setup.exe" packaging/windows/installer.nsi
ls -l "$dist"
