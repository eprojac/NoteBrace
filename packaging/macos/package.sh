#!/bin/bash
# Builds NoteBrace.app into dist/.
#
#   packaging/macos/package.sh            for use
#   packaging/macos/package.sh --debug    the same app from a debug build, for testing
#
# CARGO_TARGET_DIR is the build folder (target/ when not set), DIST the folder for the result
# (dist/ when not set), CARGO_FLAGS what cargo gets on top. It builds for the kind of Mac it runs on.
# SIGN_IDENTITY is the certificate to sign with, as "security find-identity -v -p codesigning" names
# it. Without one the signature is ad hoc: the app runs on the Mac that built it, and others block it
# at first. disk-image.sh makes one for other Macs. RUSTFLAGS is not heeded.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
case ${DIST:-} in '' | /*) ;; *) DIST=$PWD/$DIST ;; esac
case ${CARGO_TARGET_DIR:-} in '' | /*) ;; *) CARGO_TARGET_DIR=$PWD/$CARGO_TARGET_DIR ;; esac
cd "$root"

profile=release
build=(--release)
for arg in "$@"; do
  case "$arg" in
    --debug) profile=debug build=() ;;
    *)
      echo "package.sh: there is no option $arg" >&2
      exit 2
      ;;
  esac
done

# Both would put the programs where the next steps do not look for them.
case " ${CARGO_FLAGS:-} " in
  *" --target"* | *" --profile"*)
    echo "package.sh: CARGO_FLAGS cannot have --target or --profile" >&2
    exit 2
    ;;
esac
unset CARGO_BUILD_TARGET
# With these craft-proof would embed dictionaries whose notices NOTICE does not have.
unset CRAFT_I18N_DIR CRAFT_I18N_REQUIRED CRAFT_PROOF_EMBED

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
export MACOSX_DEPLOYMENT_TARGET=11.0
dist=${DIST:-$root/dist}
host=$(rustc -vV | sed -n 's/^host: //p')
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)

# The folders of whoever builds it, which often hold a name, stay out of the app.
CARGO_ENCODED_RUSTFLAGS=$(printf -- '--remap-path-prefix=%s=%s\037--remap-path-prefix=%s=%s' \
  "${CARGO_HOME:-$HOME/.cargo}" /cargo "$root" /notebrace)
export CARGO_ENCODED_RUSTFLAGS

# shellcheck disable=SC2086
cargo build --locked ${build[@]+"${build[@]}"} ${CARGO_FLAGS:-} -p notebrace -p notebrace-cli -p notebrace-kinds

# The app that is in dist/ stays until the new one is complete.
mkdir -p "$dist"
work=$(mktemp -d "$dist/.new.XXXXXX")
trap 'rm -rf "$work"' EXIT
app=$work/NoteBrace.app
contents=$app/Contents
mkdir -p "$contents/MacOS" "$contents/Resources/bin"
cp "$CARGO_TARGET_DIR/$profile/notebrace-app" "$contents/MacOS/NoteBrace"
cp "$CARGO_TARGET_DIR/$profile/notebrace" "$contents/Resources/bin/notebrace"
cp assets/app-icon/icon.icns "$contents/Resources/NoteBrace.icns"
packaging/licences.sh "$host" "$contents/Resources/Licences"
"$CARGO_TARGET_DIR/$profile/kinds" plist >"$work/kinds.plist"
sed -e "s/@VERSION@/$version/g" -e "s/@SYSTEM@/$MACOSX_DEPLOYMENT_TARGET/g" -e "/@FILE_KINDS@/{" -e "r $work/kinds.plist" -e d -e "}" \
  packaging/macos/Info.plist.in >"$contents/Info.plist"
plutil -lint -s "$contents/Info.plist"
printf 'APPL????' >"$contents/PkgInfo"

# What Finder keeps on files would make the signature invalid.
xattr -cr "$app"
sign=(--force --options runtime --sign "${SIGN_IDENTITY:--}")
if [ -n "${SIGN_IDENTITY:-}" ]; then sign+=(--timestamp); else sign+=(--timestamp=none); fi
codesign "${sign[@]}" "$contents/Resources/bin/notebrace"
codesign "${sign[@]}" "$app"
codesign --verify --strict --deep "$app"

rm -rf "$dist/NoteBrace.app"
mv "$app" "$dist/NoteBrace.app"
echo "$dist/NoteBrace.app"
