#!/usr/bin/env bash
# `make dmg` and the dmg step of `make release` / `release-adhoc`: packs the app and an
# `Applications` link (to /Applications) into a UDZO disk image (HFS+: APFS images refuse
# concurrent attaches with EAGAIN, and HFS+ opens on every supported macOS) next to the app.
#
# usage: bash packaging/dmg.sh <app>
# Name: OpenConnect-UI-<version>.dmg, or OpenConnect-UI-<version>-adhoc.dmg when the app's own
# signature is ad-hoc (its CodeDirectory flags carry 0x2); <version> is the app's
# CFBundleShortVersionString, which must be non-empty, of [0-9A-Za-z.-] only and not start with
# `.`. An app that fails `codesign --verify --strict` (unsigned, or changed after signing), or
# whose signature has no flags, is refused. hdiutil runs through lib.sh hdiutil_run. A file already at the
# DMG's path is replaced. Prints `dmg: <path>`.
# Exit: 0 made; 1 refused or a tool failed; 2 usage.
set -euo pipefail
PACKAGING_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=packaging/lib.sh
. "$PACKAGING_DIR/lib.sh"

[ $# -eq 1 ] || { echo "usage: bash packaging/dmg.sh <app>" >&2; exit 2; }
app=${1%/}
[ -d "$app" ] || { echo "dmg: $app is missing: run make bundle first" >&2; exit 1; }
version=$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist" 2>/dev/null) || version=""
case $version in
"" | .* | *[!0-9A-Za-z.-]*)
	echo "dmg: version '$version' is not a plain version" >&2
	exit 1
	;;
esac
if ! codesign --verify --strict "$app" >/dev/null 2>&1 || ! flags=$(codesign -d --verbose=2 "$app" 2>&1 | flags_of); then
	echo "dmg: $app is not signed or its signature is not valid (run make sign, or make release-adhoc)" >&2
	exit 1
fi
label=""
if (((flags & 0x2) != 0)); then label=-adhoc; fi

dir=$(cd "$(dirname "$app")" && pwd)
out="$dir/OpenConnect-UI-$version$label.dmg"
stage="$dir/dmg-staging"
trap 'rm -rf -- "$stage"' EXIT
rm -rf -- "$stage"
mkdir "$stage"
ditto "$app" "$stage/OpenConnect UI.app"
ln -s /Applications "$stage/Applications"
rm -f -- "$out"
hdiutil_run create -quiet -volname "OpenConnect UI" -srcfolder "$stage" -fs HFS+ -format UDZO -ov -o "$out"
echo "dmg: $out"
