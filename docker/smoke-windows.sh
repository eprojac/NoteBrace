#!/bin/bash
# Uses the Windows packages under Wine the way a person would: installs NoteBrace, opens a file, changes
# it, quits, relaunches and saves it, and removes NoteBrace again. Run by docker/build.sh on a virtual screen.
set -euo pipefail

wait_for() { # SECONDS COMMAND...
  local deadline=$((SECONDS + $1))
  while ((SECONDS < deadline)); do
    if "${@:2}"; then return 0; fi
    sleep 0.1
  done
  echo "smoke-windows.sh: waited for nothing: ${*:2}" >&2
  return 1
}
value() { wine reg query "$@" 2>/dev/null | tr -d '\r'; }
in_path() { value 'HKCU\Environment' /v Path | grep -qi 'Programs\\NoteBrace'; }
gone() { [ ! -e "$1" ]; }
exited() { ! kill -0 "$1" 2>/dev/null; }

# A compiler or CLI succeeding is not evidence that the packaged window can be
# painted. Use the same locally authenticated screenshot request as the app's
# integration tests. Both this profile and the picture belong only to this smoke.
painted() {
  local profile=$1 picture=$2 target=$3
  python3 - "$profile" "$picture" "$target" <<'PY'
import json
from pathlib import Path
import socket
import struct
import sys

profile, picture, target = sys.argv[1:]
try:
    key, = Path(profile).glob("control-key.local-*")
    port = int(key.name.rsplit("-", 1)[1])
    with socket.create_connection(("127.0.0.1", port), timeout=2) as conn, conn.makefile("rwb") as stream:
        def request(ident, method, params):
            stream.write(json.dumps({"id": ident, "method": method, "params": params}).encode() + b"\n")
            stream.flush()
            reply = json.loads(stream.readline(1 << 20))
            if reply.get("id") != ident or reply.get("ok") is not True:
                raise ValueError("NoteBrace did not answer the paint check")
            return reply.get("result")

        request(1, "auth", {"token": key.read_text().strip()})
        request(2, "screenshot", {"path": target})
    with Path(picture).open("rb") as png:
        header = png.read(24)
    if header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR" or min(struct.unpack(">II", header[16:24])) < 100:
        raise ValueError("NoteBrace did not paint its window")
except (OSError, ValueError, struct.error):
    sys.exit(1)
PY
}

# Exercise the exact executable a shortcut or a portable folder opens. Never
# use the usual profile or remove its lock: clean quit has to relinquish it.
relaunch() (
  set -e
  local folder=$1 label=$2 work profile note pid turn
  # Use a private fresh directory under the disposable Wine user profile. Outside
  # it the app correctly requires Windows ACL tools that Wine does not implement.
  work=$(mktemp -d "$home/NoteBrace-smoke.XXXXXX")
  trap 'rm -rf -- "$work"' EXIT
  profile=$work/profile
  note=$work/relaunch.txt
  printf 'kept across windows relaunch\r\n' >"$note"
  export NOTEBRACE_HOME NOTEBRACE_APP
  NOTEBRACE_HOME=$(winepath -w "$profile")
  # Otherwise a CLI command could start a new app after a rendering crash.
  NOTEBRACE_APP=$(winepath -w "$work/must-not-spawn.exe")

  for turn in first second third; do
    if [[ $turn == first ]]; then
      wine "$folder/notebrace-app.exe" "$(winepath -w "$note")" &
    else
      wine "$folder/notebrace-app.exe" &
    fi
    pid=$!
    wait_for 30 painted "$profile" "$work/$turn.png" "$(winepath -w "$work/$turn.png")"
    kill -0 "$pid"

    if [[ $turn == first ]]; then
      timeout 30 wine "$folder/notebrace.exe" --command select.all
      timeout 30 wine "$folder/notebrace.exe" --command text.upper
      grep -q '^kept across windows relaunch' "$note" # must still be unsaved
    elif [[ $turn == second ]]; then
      timeout 30 wine "$folder/notebrace.exe" --command file.save
      grep -q '^KEPT ACROSS WINDOWS RELAUNCH' "$note"
    fi
    timeout 30 wine "$folder/notebrace.exe" --command app.quit
    wait_for 15 exited "$pid"
    wait "$pid"
    if compgen -G "$profile/control-key.local-*" >/dev/null; then
      echo "smoke-windows.sh: $label left a control file after $turn quit" >&2
      exit 1
    fi
  done
  echo "smoke-windows.sh: $label painted after two relaunches and restored the unsaved edit"
)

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
relaunch "$place" "setup"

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

# The .zip runs without being installed, and restores its own test profile.
portable=$(mktemp -d)
python3 -m zipfile -e /packages/NoteBrace-*-x64.zip "$portable"
relaunch "$portable"/NoteBrace-* "portable"
echo "NoteBrace works here"
