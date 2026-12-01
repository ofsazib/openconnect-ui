#!/usr/bin/env bash
# The release workflow's per-architecture zip check (task 034 AC 1).
#
# usage: bash packaging/check-zip.sh <zip> <arm64|x86_64> <version>
# Items (closed list; each failure is named on stderr as `check-zip: <item>`):
#   the zip is named OpenConnect-UI-<version>-<arch>.zip; it extracts (`ditto -x -k`, into a
#   fresh temp dir removed on exit); its top level holds exactly one entry, the directory
#   `OpenConnect UI.app`; `codesign --verify --strict --deep` passes on that app; its
#   CFBundleShortVersionString is <version>; every regular file in the app that `lipo -archs`
#   reads (a Mach-O; symlinks are not followed) has exactly the archs `<arch>`.
# Exit: 0 all pass (prints `check-zip: ok`); 1 any fails; 2 usage (an arch outside the list).
set -uo pipefail

usage() {
	echo "usage: bash packaging/check-zip.sh <zip> <arm64|x86_64> <version>" >&2
	exit 2
}
[ $# -eq 3 ] || usage
zip=$1 arch=$2 version=$3
case $arch in arm64 | x86_64) ;; *) usage ;; esac
[ -n "$version" ] || usage

failed=0
fail() {
	echo "check-zip: $1" >&2
	failed=1
}
finish() {
	if [ "$failed" -eq 0 ]; then echo "check-zip: ok"; fi
	exit "$failed"
}

[ "${zip##*/}" = "OpenConnect-UI-$version-$arch.zip" ] || fail "the zip is not named OpenConnect-UI-$version-$arch.zip"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/ocui-check-zip.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
if ! ditto -x -k "$zip" "$tmp" 2>/dev/null; then
	fail "the zip does not extract"
	finish
fi
entries=()
while IFS= read -r -d '' e; do entries+=("${e##*/}"); done < <(find "$tmp" -mindepth 1 -maxdepth 1 -print0)
app="$tmp/OpenConnect UI.app"
if [ "${#entries[@]}" -ne 1 ] || [ ! -d "$app" ] || [ -L "$app" ]; then
	fail "the zip's top level is not exactly the directory 'OpenConnect UI.app' (it holds: ${entries[*]-})"
	finish
fi
codesign --verify --strict --deep "$app" >/dev/null 2>&1 || fail "codesign --verify --strict --deep failed on the app"
got=$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist" 2>/dev/null) || got=""
[ "$got" = "$version" ] || fail "CFBundleShortVersionString is '$got', not $version"
while IFS= read -r -d '' f; do
	archs=$(lipo -archs "$f" 2>/dev/null) || continue
	[ "$archs" = "$arch" ] || fail "${f#"$app"/}: archs are '$archs', not $arch"
done < <(find "$app" -type f -print0)
finish
