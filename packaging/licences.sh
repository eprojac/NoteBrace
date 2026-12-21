#!/bin/bash
# Puts the licence texts that have to travel with a build into a folder.
#
#   packaging/licences.sh TARGET FOLDER
#
# TARGET is what the build is for, such as x86_64-pc-windows-gnu. It needs cargo, rustc, python3 and
# the sources of the packages, so it has to run where the programs are built.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "licences.sh: it takes a target and a folder" >&2
  exit 2
fi
case $2 in /*) to=$2 ;; *) to=$PWD/$2 ;; esac
cd "$(dirname "$0")/.."

mkdir -p "$to"
cp LICENSE-MIT LICENSE-APACHE NOTICE THIRD-PARTY.md assets/fonts/OFL-*.txt "$to/"
python3 packaging/licences.py "$1" >"$to/OTHERS.txt"

# Every program contains Rust's own library. The list of its licences comes with the compiler; the
# folder it is in has another name in each way to install Rust.
for list in "$(rustc --print sysroot)"/share/doc/rust*/COPYRIGHT-library.html; do
  if [ -f "$list" ]; then cp "$list" "$to/RUST-STANDARD-LIBRARY.html"; fi
done
# Homebrew's Rust has the list without the packages that the library is made with. RUST_LICENCES can name
# the file of the same Rust from rustup.rs instead.
if [ -n "${RUST_LICENCES:-}" ]; then cp "$RUST_LICENCES" "$to/RUST-STANDARD-LIBRARY.html"; fi
grep -qs hashbrown "$to/RUST-STANDARD-LIBRARY.html" ||
  echo "licences.sh: this Rust does not list the packages in its library; use the one from rustup.rs for a release" >&2

# A program made with MinGW-w64 contains its start-up code. Debian keeps the notices here.
case $1 in
  *-windows-gnu) cp /usr/share/doc/mingw-w64-x86-64-dev/copyright "$to/mingw-w64.txt" ;;
esac
