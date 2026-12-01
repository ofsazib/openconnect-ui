#!/usr/bin/env bash
# `make sign` (Developer ID) and the sign step of `make release` / `release-adhoc`: signs the code
# inside the app alone, then the app, all with the hardened runtime.
#
# usage: bash packaging/sign.sh [--adhoc] [<app>]     (default app: target/release/bundle/OpenConnect UI.app)
#   release mode (default): needs SIGN_IDENTITY (the certificate's name in your keychain); without
#     it, or with `-` (the ad-hoc identity), prints what it needs and exits 1 before calling
#     codesign. Signs with `--sign "$SIGN_IDENTITY" --timestamp`.
#   --adhoc: `--sign - --timestamp=none` (no secure timestamp exists for ad-hoc signatures).
# Steps: classify every entry under the app (packaging/lib.sh walk_bundle: plain directories,
# symlinks, Mach-O files, #! scripts and data files without an execute bit pass; a nested bundle,
# an executable of unknown kind, a special file or an entry outside Contents is refused, exit 1,
# before anything is signed); sign each Mach-O and script, and each data file under
# Contents/Helpers/ (codesign refuses an unsigned file there; task 031.02), except the main
# executable with
# `--force --options runtime` (Contents/MacOS/helper with packaging/helper.entitlements,
# Contents/Helpers/openconnect/bin/openconnect with packaging/openconnect.entitlements (task 031,
# ADR 0015), the others with none); Contents/MacOS/helper with `--identifier <bundle id>.helper` and Contents/MacOS/ocui
# with `--identifier <bundle id>.cli` (a closed map, task 030; other code keeps codesign's default); refuse (exit 1, naming it) one that `codesign --verify --strict` then finds unsigned;
# sign the app with packaging/agent.entitlements; `codesign --verify --strict --deep` it.
# Exit: 0 signed; 1 refused or a codesign failure; 2 usage.
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
PACKAGING_DIR="$ROOT/packaging"
# shellcheck source=packaging/lib.sh
. "$PACKAGING_DIR/lib.sh"

usage() {
	echo "usage: bash packaging/sign.sh [--adhoc] [<app>]" >&2
	exit 2
}

adhoc=0 app=""
while [ $# -gt 0 ]; do
	case $1 in
	--adhoc) adhoc=1 ;;
	-*) usage ;;
	*)
		[ -z "$app" ] || usage
		app=$1
		;;
	esac
	shift
done
[ -n "$app" ] || app="$ROOT/target/release/bundle/OpenConnect UI.app"
app=${app%/}

if [ "$adhoc" -eq 1 ]; then
	identity=(--sign - --timestamp=none)
else
	if [ -z "${SIGN_IDENTITY:-}" ]; then
		echo 'sign needs SIGN_IDENTITY="Developer ID Application: <name> (<team id>)" (a certificate in your keychain), e.g. make sign SIGN_IDENTITY="…"' >&2
		exit 1
	fi
	if [ "$SIGN_IDENTITY" = - ]; then
		echo 'sign: SIGN_IDENTITY "-" is the ad-hoc identity; a release needs a Developer ID (for an ad-hoc build: make release-adhoc)' >&2
		exit 1
	fi
	identity=(--sign "$SIGN_IDENTITY" --timestamp)
fi
[ -d "$app" ] || { echo "sign: $app is missing: run make bundle first" >&2; exit 1; }
exe=$(plutil -extract CFBundleExecutable raw -o - "$app/Contents/Info.plist" 2>/dev/null) || exe=""
if [ -z "$exe" ] || [ "$exe" != "${exe##*/}" ]; then
	echo "sign: $app/Contents/Info.plist has no CFBundleExecutable" >&2
	exit 1
fi
bundle_id=$(plutil -extract CFBundleIdentifier raw -o - "$app/Contents/Info.plist" 2>/dev/null) || bundle_id=""
if [ -z "$bundle_id" ]; then
	echo "sign: $app/Contents/Info.plist has no CFBundleIdentifier" >&2
	exit 1
fi

walk_bundle "$app"
if [ ${#REFUSED[@]} -gt 0 ]; then
	for message in "${REFUSED[@]}"; do
		echo "sign: $message" >&2
	done
	exit 1
fi

# The app's old seal goes: the app signature below writes a new one.
rm -rf -- "$app/Contents/_CodeSignature"
nested=()
for rel in ${CODE_FILES[@]+"${CODE_FILES[@]}"}; do
	[ "$rel" != "Contents/MacOS/$exe" ] || continue
	entitlements=()
	identifier=()
	case $rel in
	Contents/MacOS/helper)
		entitlements=(--entitlements "$PACKAGING_DIR/helper.entitlements")
		identifier=(--identifier "$bundle_id.helper")
		;;
	Contents/MacOS/ocui) identifier=(--identifier "$bundle_id.cli") ;;
	Contents/Helpers/openconnect/bin/openconnect)
		entitlements=(--entitlements "$PACKAGING_DIR/openconnect.entitlements")
		;;
	esac
	codesign --force --options runtime ${entitlements[@]+"${entitlements[@]}"} ${identifier[@]+"${identifier[@]}"} "${identity[@]}" "$app/$rel"
	nested+=("$rel")
done
for rel in ${nested[@]+"${nested[@]}"}; do
	if ! codesign --verify --strict "$app/$rel" >/dev/null 2>&1; then
		echo "sign: $rel is not signed (left unsigned)" >&2
		exit 1
	fi
done
codesign --force --options runtime --entitlements "$PACKAGING_DIR/agent.entitlements" "${identity[@]}" "$app"
codesign --verify --strict --deep --verbose=2 "$app"
