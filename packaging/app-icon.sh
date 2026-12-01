#!/usr/bin/env bash
# packaging/app-icon.sh <out.icns>: builds the app icon (task 043) from the C1 logo
# packaging/logo/app-icon-1024.png: sips scales it to the ten iconset sizes (16, 32, 128, 256, 512
# and their @2x) in a temporary directory, iconutil joins them into <out.icns>. The temporary
# directory is removed on exit. bundle.sh calls it for Contents/Resources/AppIcon.icns.
set -euo pipefail
[ $# -eq 1 ] || { echo "usage: app-icon.sh <out.icns>" >&2; exit 2; }
OUT=$1
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/logo/app-icon-1024.png"
[ -f "$SRC" ] || { echo "app-icon: $SRC is missing" >&2; exit 1; }
WORK=$(mktemp -d)
trap 'rm -rf -- "$WORK"' EXIT
ICONSET="$WORK/AppIcon.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
	sips -z "$size" "$size" "$SRC" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
	double=$((size * 2))
	sips -z "$double" "$double" "$SRC" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns -o "$OUT" "$ICONSET"
