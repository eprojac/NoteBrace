#!/bin/bash
# Builds the packages for Debian and Ubuntu and for any other Linux into dist/linux.
#
#   packaging/linux/package.sh
#
# They are for the kind of processor it runs on, and for systems with the C library it is built with or
# a newer one. docker/build.sh runs it on the oldest system that should do. It needs dpkg-deb and what
# docs/building.md names. CARGO_TARGET_DIR is the build folder (target/ when not set), DIST the folder
# for the results (dist/linux when not set). RUSTFLAGS is not heeded.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
case ${DIST:-} in '' | /*) ;; *) DIST=$PWD/$DIST ;; esac
case ${CARGO_TARGET_DIR:-} in '' | /*) ;; *) CARGO_TARGET_DIR=$PWD/$CARGO_TARGET_DIR ;; esac
cd "$root"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
dist=${DIST:-$root/dist/linux}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# Before the long build: it needs the version dated in CHANGELOG.md.
metainfo=$(packaging/linux/metainfo.sh)
home=https://eprojac.github.io/NoteBrace/
repository=https://github.com/eprojac/NoteBrace
host=$(rustc -vV | sed -n 's/^host: //p')
machine=${host%%-*}
id=com.eprojac.notebrace

unset CARGO_BUILD_TARGET
# With these craft-proof would embed dictionaries whose notices NOTICE does not have.
unset CRAFT_I18N_DIR CRAFT_I18N_REQUIRED CRAFT_PROOF_EMBED
# The folders of whoever builds it, which often hold a name, stay out of the programs.
CARGO_ENCODED_RUSTFLAGS=$(printf -- '--remap-path-prefix=%s=%s\037--remap-path-prefix=%s=%s' \
  "${CARGO_HOME:-$HOME/.cargo}" /cargo "$root" /notebrace)
export CARGO_ENCODED_RUSTFLAGS

cargo build --locked --release -p notebrace -p notebrace-cli -p notebrace-kinds
made=$CARGO_TARGET_DIR/release

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# put FOLDER DOC    everything that goes into a system, below FOLDER, with the licences in DOC
put() {
  local share=$1/share
  install -Dm755 -t "$1/bin" "$made/notebrace-app" "$made/notebrace"
  mkdir -p "$share/applications" "$share/mime/packages"
  "$made/kinds" desktop >"$share/applications/$id.desktop"
  "$made/kinds" mime >"$share/mime/packages/$id.xml"
  mkdir -p "$share/metainfo"
  printf '%s\n' "$metainfo" >"$share/metainfo/$id.metainfo.xml"
  install -Dm644 assets/app-icon/icon-512.png "$share/icons/hicolor/512x512/apps/$id.png"
  install -Dm644 assets/app-icon/icon.svg "$share/icons/hicolor/scalable/apps/$id.svg"
  packaging/licences.sh "$host" "$2"
  chmod -R u=rwX,go=rX "$1"
}

# The .deb.
deb=$work/deb
doc=$deb/usr/share/doc/notebrace
put "$deb/usr" "$doc/licences"
{
  printf 'NoteBrace %s comes from %s, where this version has the tag v%s.\n\n' "$version" "$repository" "$version"
  cat NOTICE LICENSE-MIT
  printf '\nThe Apache License 2.0 is in /usr/share/common-licenses/Apache-2.0.\nThe licences of everything else in the programs are in /usr/share/doc/notebrace/licences.\n'
} >"$doc/copyright"
# The newest version of the C library that something in the programs asks for.
libc=$(cat "$made/notebrace-app" "$made/notebrace" | grep -aoE 'GLIBC_2\.[0-9]+' | sort -uV | tail -1 | cut -d_ -f2)
mkdir "$deb/DEBIAN"
# Most libraries are only looked for while the app runs, so no tool finds them in the program.
cat >"$deb/DEBIAN/control" <<END
Package: notebrace
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: The NoteBrace contributors
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Section: editors
Priority: optional
Depends: libc6 (>= $libc), libgcc-s1, libfontconfig1, libdbus-1-3, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libegl1, libvulkan1, shared-mime-info, desktop-file-utils, xdg-utils
Recommends: libgl1-mesa-dri, mesa-vulkan-drivers, xdg-desktop-portal, zenity
Suggests: git, fonts-noto-cjk
Homepage: $home
Description: fast native editor for code and text
 NoteBrace opens large files quickly, edits with many carets at once, finds
 files, places and commands by a few letters, colours more than fifty
 languages and shows builds and their errors beside the text.
END
find "$deb/usr" -type f -printf 'usr/%P\0' | sort -z | (cd "$deb" && xargs -0 md5sum) >"$deb/DEBIAN/md5sums"
chmod 644 "$deb/DEBIAN"/*

# The archive: the same files, and a script that puts them in place.
name=notebrace-$version-linux-$machine
put "$work/$name" "$work/$name/licences"
install -m755 packaging/linux/install.sh "$work/$name/install.sh"

mkdir -p "$dist"
# Not every dpkg reads the newer kind of compression that some make by default.
dpkg-deb --root-owner-group -Zxz --build "$deb" "$dist/notebrace_${version}_$(dpkg --print-architecture).deb" >/dev/null
tar -C "$work" --owner=0 --group=0 --sort=name -cf - "$name" | gzip -9n >"$dist/$name.tar.gz"
ls -l "$dist"
