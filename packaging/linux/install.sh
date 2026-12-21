#!/bin/sh
# Puts NoteBrace in place for you alone, without being root.
#
#   ./install.sh             into ~/.local
#   ./install.sh FOLDER      into another folder, such as /usr/local (with sudo)
#   ./install.sh --remove [FOLDER]
#
# On Debian and Ubuntu the .deb does this better. Your settings in ~/.config/notebrace always stay.
set -eu

remove=no
if [ "${1:-}" = --remove ]; then
  remove=yes
  shift
fi
case $#${1:-} in
  0 | 1[!-]*) ;;
  *)
    sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
here=$(cd "$(dirname "$0")" && pwd)
if [ ! -f "$here/bin/notebrace-app" ] || [ ! -d "$here/share" ]; then
  echo "install.sh: it needs the files it came with; run it in the unpacked folder" >&2
  exit 1
fi
to=${1:-$HOME/.local}
case $to in /*) ;; *) to=$PWD/$to ;; esac
entry=$to/share/applications/com.eprojac.notebrace.desktop

(cd "$here" && find bin share -type f) | while read -r file; do
  if [ $remove = yes ]; then
    rm -f "$to/$file"
  else
    mkdir -p "$(dirname "$to/$file")"
    # Not written into a program that runs: the new one takes its name.
    cp "$here/$file" "$to/$file.new"
    mv "$to/$file.new" "$to/$file"
  fi
done
if [ $remove = no ]; then
  # The desktop may not look for programs in this folder.
  program=$(printf %s "$to/bin/notebrace-app" | sed 's/[&|\\]/\\&/g')
  sed "s|^Exec=notebrace-app|Exec=\"$program\"|" "$entry" >"$entry.new"
  mv "$entry.new" "$entry"
fi

# So that the desktop knows at once. Without these programs it finds out later.
for update in update-desktop-database:applications update-mime-database:mime; do
  if command -v "${update%:*}" >/dev/null 2>&1; then
    "${update%:*}" "$to/share/${update#*:}" || true
  fi
done

if [ $remove = yes ]; then
  echo "NoteBrace is gone from $to"
  exit 0
fi
echo "NoteBrace is in $to"
case :$PATH: in
  *":$to/bin:"*) ;;
  *) echo "The commands notebrace and notebrace-app work in a terminal once $to/bin is in PATH" ;;
esac
