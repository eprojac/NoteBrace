#!/bin/bash
# Uses the Windows packages under Wine the way a person would: installs NoteBrace, opens a file, changes
# it, saves it, quits, and removes NoteBrace again. Run by docker/build.sh on a virtual screen.
set -euo pipefail

wait_for() { # SECONDS COMMAND...
  for _ in $(seq $(($1 * 10))); do
    if "${@:2}"; then return 0; fi
    sleep 0.1
  done
  echo "smoke-windows.sh: waited for nothing: ${*:2}" >&2
  return 1
}
value() { wine reg query "$@" 2>/dev/null | tr -d '\r'; }
in_path() { value 'HKCU\Environment' /v Path | grep -qi 'Programs\\NoteBrace'; }
gone() { [ ! -e "$1" ]; }

wineboot --init
home=$(winepath -u "$(wine cmd /c 'echo %LOCALAPPDATA%' 2>/dev/null | tr -d '\r')")
place=$home/Programs/NoteBrace
wine reg add 'HKCU\Environment' /v Path /t REG_EXPAND_SZ /d '%SystemRoot%\mine' /f >/dev/null

wine /packages/NoteBrace-*-setup.exe /S
[ -f "$place/notebrace-app.exe" ] && [ -f "$place/Licences/OTHERS.txt" ]
in_path
value 'HKCU\Environment' /v Path | grep -q 'REG_EXPAND_SZ.*%SystemRoot%\\mine'
value 'HKCU\Software\Classes\.rs\OpenWithProgids' | grep -qi notebrace
wine "$place/notebrace.exe" --version

file=$(mktemp -d)/words.txt
echo "some words" >"$file"
wine "$place/notebrace.exe" "$(winepath -w "$file")"
for command in select.all text.upper file.save; do wine "$place/notebrace.exe" --command $command; done
wait_for 10 grep -q "SOME WORDS" "$file"

# An installer must not replace a program that runs.
if wine /packages/NoteBrace-*-setup.exe /S; then
  echo "smoke-windows.sh: it was installed over the app that runs" >&2
  exit 1
fi
wine "$place/notebrace.exe" --command app.quit || true
wait_for 10 wine /packages/NoteBrace-*-setup.exe /S

# In another folder it takes the place of the first one. What was in that folder before stays.
other=$(winepath -u 'C:\Tools')
mkdir -p "$other/Licences"
echo mine | tee "$other/notes.txt" >"$other/Licences/mine.txt"
wine /packages/NoteBrace-*-setup.exe /S '/D=C:\Tools'
[ -f "$other/notebrace-app.exe" ]
wait_for 20 gone "$place"
value 'HKCU\Environment' /v Path | grep -q 'C:\\Tools'

wine "$other/uninstall.exe" /S
wait_for 20 gone "$other/uninstall.exe"
left=$(cd "$other" && find . -type f | sort | xargs)
if [ "$left" != "./Licences/mine.txt ./notes.txt" ] || in_path || value 'HKCU\Environment' /v Path | grep -q 'C:\\Tools' ||
  value 'HKCU\Software\Classes\.rs\OpenWithProgids' | grep -qi notebrace; then
  echo "smoke-windows.sh: something was left behind, or taken: $left" >&2
  exit 1
fi
value 'HKCU\Environment' /v Path | grep -q '%SystemRoot%\\mine'

# The .zip runs without being installed.
cd "$(mktemp -d)" && python3 -m zipfile -e /packages/NoteBrace-*-x64.zip .
wine NoteBrace-*/notebrace.exe --version
echo "NoteBrace works here"
