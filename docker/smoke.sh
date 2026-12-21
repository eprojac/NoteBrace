#!/bin/bash
# Uses an installed NoteBrace the way a person would, on a system without anything to build with:
# opens a file, changes it, saves it and quits. Run by docker/build.sh on a virtual screen.
set -euo pipefail

export HOME=${HOME:-/tmp/home}
folder=$(mktemp -d)
file=$folder/words.txt
echo "some words" >"$file"

notebrace --version
desktop-file-validate /usr/share/applications/com.eprojac.notebrace.desktop

start=$(date +%s%N)
notebrace "$file"
echo "the window answered after $((($(date +%s%N) - start) / 1000000)) ms"
notebrace --command select.all
notebrace --command text.upper
notebrace --command file.save
for _ in $(seq 50); do
  if grep -q "SOME WORDS" "$file"; then break; fi
  sleep 0.1
done
grep -qx "SOME WORDS" "$file"
notebrace --command app.quit || true
for _ in $(seq 50); do
  if ! pgrep -x notebrace-app >/dev/null; then
    echo "NoteBrace works here"
    exit 0
  fi
  sleep 0.1
done
echo "smoke.sh: the app is still running" >&2
exit 1
