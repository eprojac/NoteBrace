#!/bin/bash
# Builds NoteBrace.app and its installer, dist/NoteBrace-<version>.pkg.
#
#   packaging/macos/installer.sh            builds the app first
#   packaging/macos/installer.sh --as-is    packs the NoteBrace.app that is in dist/ already
#
# DIST, CARGO_TARGET_DIR and CARGO_FLAGS mean what they mean for package.sh. The installer is not
# signed: it opens on the Mac that built it; on another one macOS wants a word first (see docs/building.md).
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
case ${DIST:-} in '' | /*) ;; *) DIST=$PWD/$DIST ;; esac
case ${CARGO_TARGET_DIR:-} in '' | /*) ;; *) export CARGO_TARGET_DIR=$PWD/$CARGO_TARGET_DIR ;; esac
cd "$root"
export DIST=${DIST:-$root/dist}
app=$DIST/NoteBrace.app
parts=packaging/macos/installer

if [ $# -gt 1 ]; then
  echo "installer.sh: one option at most" >&2
  exit 2
fi
case "${1:-}" in
  '') packaging/macos/package.sh ;;
  --as-is) codesign --verify --strict --deep "$app" ;;
  *)
    echo "installer.sh: there is no option $1" >&2
    exit 2
    ;;
esac

info() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Contents/Info.plist"; }
version=$(info CFBundleShortVersionString)
system=$(info LSMinimumSystemVersion)
archs=$(lipo -archs "$app/Contents/MacOS/NoteBrace" | xargs | tr ' ' ',')

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/root" "$work/resources" "$work/packages"

# Without what Finder keeps on files. The system's own mark, com.apple.provenance, cannot be taken off:
# it is in the package as files named ._, and installing puts it back on the files it belongs to.
ditto --norsrc --noextattr --noacl "$app" "$work/root/NoteBrace.app"

# Into the Applications folder, always: an installer that may look for the app elsewhere would
# overwrite the copy in dist/. Also over the same or a newer version.
pkgbuild --quiet --analyze --root "$work/root" "$work/parts.plist"
/usr/libexec/PlistBuddy -c 'Set :0:BundleIsRelocatable false' -c 'Set :0:BundleIsVersionChecked false' "$work/parts.plist"
pkgbuild --quiet --root "$work/root" --component-plist "$work/parts.plist" --scripts "$parts/scripts" \
  --identifier com.eprojac.notebrace.pkg --version "$version" --min-os-version "$system" \
  --install-location /Applications "$work/packages/NoteBrace.pkg"

cp "$parts"/resources/*.html "$work/resources/"
# The logo, 150 points wide, at two pixels a point.
sips -s format png -z 300 300 assets/app-icon/icon.svg --out "$work/resources/background.png" >/dev/null
sips -s dpiWidth 144 -s dpiHeight 144 "$work/resources/background.png" >/dev/null
sed -e "s/@VERSION@/$version/g" -e "s/@SYSTEM@/$system/g" -e "s/@ARCHS@/$archs/g" "$parts/distribution.xml.in" >"$work/distribution.xml"
xmllint --noout "$work/distribution.xml"

pkg=$DIST/NoteBrace-$version.pkg
productbuild --quiet --distribution "$work/distribution.xml" --resources "$work/resources" --package-path "$work/packages" "$work/NoteBrace.pkg"
mv -f "$work/NoteBrace.pkg" "$pkg"
echo "$pkg"
