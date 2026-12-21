#!/bin/bash
# Builds a NoteBrace.app that other Macs open without blocking it, and puts it into a disk image,
# dist/NoteBrace-<version>.dmg.
#
#   packaging/macos/disk-image.sh               builds and signs the app first
#   packaging/macos/disk-image.sh --as-is       packs the signed NoteBrace.app that is in dist/ already
#   packaging/macos/disk-image.sh --unsigned    without a certificate: dist/NoteBrace-<version>-unsigned.dmg,
#                                               which other Macs block at first
#
# SIGN_IDENTITY   the "Developer ID Application: ..." certificate, as
#                 "security find-identity -v -p codesigning" names it. It has to be set unless
#                 --unsigned is there.
# NOTARY_PROFILE  the login for Apple saved with "xcrun notarytool store-credentials". With it the app
#                 and the image are uploaded to Apple, which checks them and gives each a ticket to
#                 carry. Without it nothing is uploaded, and other Macs block the app at first.
#
# DIST, CARGO_TARGET_DIR and CARGO_FLAGS mean what they mean for package.sh.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
case ${DIST:-} in '' | /*) ;; *) DIST=$PWD/$DIST ;; esac
case ${CARGO_TARGET_DIR:-} in '' | /*) ;; *) export CARGO_TARGET_DIR=$PWD/$CARGO_TARGET_DIR ;; esac
cd "$root"
export DIST=${DIST:-$root/dist}
app=$DIST/NoteBrace.app

fail() {
  echo "disk-image.sh: $1" >&2
  exit "${2:-1}"
}

as_is='' unsigned=''
for arg in "$@"; do
  case "$arg" in
    --as-is) as_is=yes ;;
    --unsigned) unsigned=yes ;;
    *) fail "there is no option $arg" 2 ;;
  esac
done
case "$unsigned:${SIGN_IDENTITY:-}" in
  yes:*) unset SIGN_IDENTITY NOTARY_PROFILE ;;
  ":Developer ID Application: "*) export SIGN_IDENTITY ;;
  *) fail 'SIGN_IDENTITY has to name a "Developer ID Application: ..." certificate' 2 ;;
esac
# Better now than after the build.
if [ -n "${NOTARY_PROFILE:-}" ]; then
  xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" >/dev/null || fail "Apple refused the login $NOTARY_PROFILE for the reason above"
fi

[ -n "$as_is" ] || packaging/macos/package.sh

# Others get the licences of everything in the app, also of what Rust's own library is made with.
[ -n "$unsigned" ] || grep -qs hashbrown "$app/Contents/Resources/Licences/RUST-STANDARD-LIBRARY.html" ||
  fail "the app was built with a Rust that does not list the packages in its library; docs/building.md says more under Licence texts"

# What Apple asks of every program in it: this certificate, a time, the hardened runtime.
for program in "$app" "$app/Contents/Resources/bin/notebrace"; do
  codesign --verify --strict --deep "$program"
  [ -z "$unsigned" ] || continue
  signature=$(codesign --display --verbose=2 "$program" 2>&1)
  for part in "Authority=$SIGN_IDENTITY" Timestamp= '(runtime)'; do
    case $signature in *"$part"*) ;; *) fail "$program is not signed for other Macs: $part is missing" ;; esac
  done
done

work=$(mktemp -d)
mounted=
clean() {
  [ -z "$mounted" ] || hdiutil detach -quiet "$work/disk" || hdiutil detach -quiet -force "$work/disk" || true
  rm -rf "$work"
}
trap clean EXIT

# Uploads a file and waits for the answer. The number of the upload is shown before the waiting:
# "xcrun notarytool info" finds the answer with it if this is interrupted.
notarise() {
  local answer=$work/answer.json id status
  xcrun notarytool submit "$1" --keychain-profile "$NOTARY_PROFILE" --no-wait --output-format json >"$answer"
  id=$(plutil -extract id raw "$answer")
  echo "$(basename "$1") is with Apple: $id" >&2
  xcrun notarytool wait "$id" --keychain-profile "$NOTARY_PROFILE" --timeout 1h --output-format json >"$answer" || true
  status=$(plutil -extract status raw "$answer" 2>/dev/null || echo "no answer yet")
  [ "$status" = Accepted ] && return
  xcrun notarytool log "$id" --keychain-profile "$NOTARY_PROFILE" >&2 || true
  fail "Apple on $(basename "$1"): $status"
}

# The app carries a ticket of its own, so that it also opens on a Mac that is offline.
if [ -n "${NOTARY_PROFILE:-}" ] && ! xcrun stapler validate -q "$app" >/dev/null 2>&1; then
  ditto -c -k --norsrc --noextattr --keepParent "$app" "$work/NoteBrace.app.zip"
  notarise "$work/NoteBrace.app.zip"
  xcrun stapler staple -q "$app"
fi

# DS_Store holds the size of the window and the places of the two icons (see disk-image/layout.py).
mkdir "$work/root" "$work/disk"
ditto --norsrc --noextattr --noacl "$app" "$work/root/NoteBrace.app"
ln -s /Applications "$work/root/Applications"
cp packaging/macos/disk-image/DS_Store "$work/root/.DS_Store"

version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
image=$work/NoteBrace-$version${unsigned:+-unsigned}.dmg
hdiutil create -quiet -volname NoteBrace -srcfolder "$work/root" -fs HFS+ -format UDZO -imagekey zlib-level=9 "$image"
[ -n "$unsigned" ] || codesign --sign "$SIGN_IDENTITY" --timestamp --identifier com.eprojac.notebrace.dmg "$image"
if [ -n "${NOTARY_PROFILE:-}" ]; then
  notarise "$image"
  xcrun stapler staple -q "$image"
fi

# What comes out of the image is what went in, and macOS lets both open.
[ -n "$unsigned" ] || codesign --verify --strict "$image"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$work/disk" "$image"
mounted=yes
diff -r "$app" "$work/disk/NoteBrace.app"
codesign --verify --strict --deep "$work/disk/NoteBrace.app"
if [ -n "${NOTARY_PROFILE:-}" ]; then
  spctl --assess --type execute "$work/disk/NoteBrace.app"
  spctl --assess --type open --context context:primary-signature "$image"
fi
hdiutil detach -quiet "$work/disk" && mounted=

mv -f "$image" "$DIST/"
echo "$DIST/$(basename "$image")"
