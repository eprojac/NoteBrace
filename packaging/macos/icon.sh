#!/bin/bash
# Makes assets/app-icon/icon.icns, icon-512.png and icon-small.png from icon.svg and icon-small.svg. Run it after
# changing either picture, then packaging/windows/icon.py.
set -euo pipefail

cd "$(dirname "$0")/../.."
svg=assets/app-icon/icon.svg
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

sips -s format png -z 512 512 "$svg" --out assets/app-icon/icon-512.png >/dev/null
# At 16 pixels the braces break up, so there the N alone stands on the disk. packaging/windows/icon.py takes it too.
sips -s format png -z 64 64 assets/app-icon/icon-small.svg --out assets/app-icon/icon-small.png >/dev/null

# On a Mac the tile keeps a margin: 824 of 1024 points, as in Apple's icon grid.
for picture in icon icon-small; do
  perl -pe 's{viewBox="0 0 (\d+) \1"}{sprintf q{viewBox="%.3f %.3f %.3f %.3f"}, -($1 * 1024 / 824 - $1) / 2, -($1 * 1024 / 824 - $1) / 2, ($1 * 1024 / 824) x 2}e' \
    "assets/app-icon/$picture.svg" >"$work/$picture.svg"
  grep -q 'viewBox="-' "$work/$picture.svg" || { echo "$picture.svg: no square viewBox from 0 0" >&2; exit 1; }
done
set=$work/NoteBrace.iconset
mkdir "$set"
# pixels NAME: one picture of the set, from the small picture at 16 pixels
draw() {
  local from=icon
  [ "$1" -le 16 ] && from=icon-small
  sips -s format png -z "$1" "$1" "$work/$from.svg" --out "$set/$2.png" >/dev/null
}
for size in 16 32 128 256 512; do
  draw $size "icon_${size}x${size}"
  draw $((size * 2)) "icon_${size}x${size}@2x"
done
iconutil -c icns "$set" -o assets/app-icon/icon.icns
