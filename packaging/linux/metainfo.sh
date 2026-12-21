#!/bin/bash
# Prints what software centres show about NoteBrace: com.eprojac.notebrace.metainfo.xml with the version of
# Cargo.toml and the day it came out, from its heading in CHANGELOG.md, such as "## 0.1.0, 2026-12-21".
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
released=$(sed -n "s/^## ${version//./\\.}, \([0-9]\{4\}-[0-9]\{2\}-[0-9]\{2\}\)\$/\1/p" CHANGELOG.md)
if [ -z "$released" ]; then
  echo "metainfo.sh: CHANGELOG.md has no heading \"## $version, YYYY-MM-DD\"" >&2
  exit 1
fi
sed "s/@VERSION@/$version/; s/@DATE@/$released/" packaging/linux/com.eprojac.notebrace.metainfo.xml
