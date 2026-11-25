#!/usr/bin/env bash
# `make bundle`: assembles target/release/bundle/OpenConnect UI.app from the release build and
# ad-hoc signs it so it launches locally, then runs check-bundle.sh on it.
#   Contents/MacOS/agent    the menu-bar app (CFBundleExecutable)
#   Contents/MacOS/helper   the Helper, embedded (not installed)
#   Contents/Resources/AppIcon.icns   from packaging/icon-1024.png (sips + iconutil)
#   Contents/Info.plist     written key by key with plutil; the bundle id comes from
#                           [workspace.metadata.app] bundle-id and the version from the workspace
#                           (cargo metadata); CFBundleVersion is BUILD_NUMBER (default 1)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

read -r BUNDLE_ID VERSION < <(cargo metadata --format-version 1 --no-deps --locked |
	node -e 'const m = JSON.parse(require("fs").readFileSync(0, "utf8"));
const agent = m.packages.find((p) => p.name === "agent");
const id = m.metadata && m.metadata.app && m.metadata.app["bundle-id"];
if (!agent || !id) { console.error("bundle: no agent package or bundle-id in cargo metadata"); process.exit(1); }
console.log(id, agent.version);')
BUILD=${BUILD_NUMBER:-1}
REL=target/release
APP="$REL/bundle/OpenConnect UI.app"

for bin in agent helper; do
	[ -x "$REL/$bin" ] || { echo "bundle: $REL/$bin is missing: run make build first" >&2; exit 1; }
done

rm -rf -- "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$REL/agent" "$REL/helper" "$APP/Contents/MacOS/"

ICONSET="$REL/bundle/AppIcon.iconset"
rm -rf -- "$ICONSET"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
	sips -z "$size" "$size" packaging/icon-1024.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
	double=$((size * 2))
	sips -z "$double" "$double" packaging/icon-1024.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns -o "$APP/Contents/Resources/AppIcon.icns" "$ICONSET"

PLIST="$APP/Contents/Info.plist"
plutil -create xml1 "$PLIST"
plutil -insert CFBundleIdentifier -string "$BUNDLE_ID" "$PLIST"
plutil -insert CFBundleName -string "OpenConnect UI" "$PLIST"
plutil -insert CFBundleDisplayName -string "OpenConnect UI" "$PLIST"
plutil -insert CFBundleExecutable -string agent "$PLIST"
plutil -insert CFBundlePackageType -string APPL "$PLIST"
plutil -insert CFBundleShortVersionString -string "$VERSION" "$PLIST"
plutil -insert CFBundleVersion -string "$BUILD" "$PLIST"
plutil -insert CFBundleIconFile -string AppIcon "$PLIST"
plutil -insert CFBundleInfoDictionaryVersion -string 6.0 "$PLIST"
plutil -insert LSMinimumSystemVersion -string 13.0 "$PLIST"
plutil -insert LSUIElement -bool true "$PLIST"
plutil -insert NSHighResolutionCapable -bool true "$PLIST"

# Ad-hoc signature, inside-out: the embedded Helper first, then the app.
codesign --force --sign - --timestamp=none "$APP/Contents/MacOS/helper"
codesign --force --sign - --timestamp=none "$APP"

bash packaging/check-bundle.sh "$APP" "$BUNDLE_ID" "$VERSION"
echo "bundle: $APP"
