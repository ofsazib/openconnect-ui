#!/usr/bin/env bash
# `make bundle`: assembles target/release/bundle/OpenConnect UI.app from the release builds in
# target/<triple>/release for the triples of lib.sh release_triples (make bundle builds those: both,
# or only RELEASE_ARCH's, task 034.04; MACOSX_DEPLOYMENT_TARGET 13.0 comes from .cargo/config.toml), joins each binary's two
# slices with `lipo -create` (RELEASE_ARCH unset or empty) or copies the one slice RELEASE_ARCH
# names (`arm64` → aarch64-apple-darwin, `x86_64` → x86_64-apple-darwin; task 034: one app per
# architecture; any other value exits 2, packaging/lib.sh release_archs), ad-hoc signs the bundle
# so it launches locally, then runs check-bundle.sh on it.
#   Contents/MacOS/agent    the menu-bar app (CFBundleExecutable), universal (x86_64 arm64) or RELEASE_ARCH
#   Contents/MacOS/helper   the Helper, embedded (not installed), universal or RELEASE_ARCH
#   Contents/MacOS/ocui     the command-line tool (task 036), universal or RELEASE_ARCH, signed
#                           `--identifier <bundle id>.cli`
#   Contents/Resources/AppIcon.icns   from packaging/logo/app-icon-1024.png (packaging/app-icon.sh: sips + iconutil)
#   Contents/Helpers/openconnect/     the bundled openconnect tree (task 031): a copy (ditto) of
#                           target/release/openconnect-bundle, which make bundle-openconnect writes
#                           just before; each file in it is ad-hoc signed again here. When that
#                           step was skipped (no Homebrew openconnect) there is no such tree and
#                           the app has none (check-release.sh item 15 fails on such an app).
#   Contents/Resources/helper/        the Helper's install scripts (task 029), each 0755:
#                           install.sh (packaging/app-helper-install.sh), uninstall.sh
#                           (packaging/app-helper-uninstall.sh) and helper-install.sh (a copy of
#                           packaging/helper-install.sh, which both exec)
#   Contents/Resources/THIRD-PARTY.md the notices make bundle-openconnect writes, with the tree
#                           (codesign refuses a data file under Contents/Helpers)
#   Contents/Info.plist     written key by key with plutil; the bundle id comes from
#                           [workspace.metadata.app] bundle-id and the version from the workspace
#                           (cargo metadata, read by packaging/app-meta.sh); CFBundleVersion is
#                           BUILD_NUMBER (default 1); NSLocationUsageDescription and
#                           NSLocationWhenInUseUsageDescription carry the Location text (task 023);
#                           LSMinimumSystemVersion is lib.sh required_min_macos of the assembled
#                           app: the highest of 13.0 and every minos of the bundled openconnect
#                           (task 034)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
PACKAGING_DIR=$(pwd -P)/packaging
# shellcheck source=packaging/lib.sh
. packaging/lib.sh
ARCHS=$(release_archs) || exit 2
case ${RELEASE_ARCH:-} in
"") ONE_TRIPLE="" ;;
arm64) ONE_TRIPLE=aarch64-apple-darwin ;;
x86_64) ONE_TRIPLE=x86_64-apple-darwin ;;
*) exit 2 ;;
esac

read -r BUNDLE_ID VERSION < <(bash packaging/app-meta.sh)
[ -n "${VERSION:-}" ] || { echo "bundle: packaging/app-meta.sh printed no bundle id and version" >&2; exit 1; }
BUILD=${BUILD_NUMBER:-1}
REL=target/release
APP="$REL/bundle/OpenConnect UI.app"
read -r -a TRIPLES < <(release_triples)

for bin in agent helper ocui; do
	for triple in "${TRIPLES[@]}"; do
		slice="target/$triple/release/$bin"
		[ -x "$slice" ] || { echo "bundle: $slice is missing: run make bundle" >&2; exit 1; }
	done
done

rm -rf -- "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
for bin in agent helper ocui; do
	if [ -n "$ONE_TRIPLE" ]; then
		cp "target/$ONE_TRIPLE/release/$bin" "$APP/Contents/MacOS/$bin"
	else
		lipo -create -output "$APP/Contents/MacOS/$bin" \
			"target/x86_64-apple-darwin/release/$bin" "target/aarch64-apple-darwin/release/$bin"
	fi
done

bash packaging/app-icon.sh "$APP/Contents/Resources/AppIcon.icns"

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
plutil -insert LSUIElement -bool true "$PLIST"
plutil -insert NSHighResolutionCapable -bool true "$PLIST"
# Trusted networks (task 023): the Location prompt's text (macOS 14+ shows Wi-Fi names only to
# apps with Location access). requestWhenInUseAuthorization reads the WhenInUse key.
LOCATION_TEXT="OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks."
plutil -insert NSLocationUsageDescription -string "$LOCATION_TEXT" "$PLIST"
plutil -insert NSLocationWhenInUseUsageDescription -string "$LOCATION_TEXT" "$PLIST"

OC_TREE="$REL/openconnect-bundle"
if [ -d "$OC_TREE" ]; then
	[ -f "$REL/THIRD-PARTY.md" ] || { echo "bundle: $OC_TREE has no $REL/THIRD-PARTY.md: run make bundle-openconnect" >&2; exit 1; }
	mkdir -p "$APP/Contents/Helpers"
	ditto "$OC_TREE" "$APP/Contents/Helpers/openconnect"
	cp "$REL/THIRD-PARTY.md" "$APP/Contents/Resources/THIRD-PARTY.md"
else
	echo "bundle: no $OC_TREE (make bundle-openconnect skipped): the app carries no openconnect" >&2
fi

# The minimum macOS (task 034): the bundled openconnect's highest minos, at least 13.0.
MIN_MACOS=$(required_min_macos "$APP")
plutil -insert LSMinimumSystemVersion -string "$MIN_MACOS" "$PLIST"
echo "bundle: LSMinimumSystemVersion $MIN_MACOS (archs: $ARCHS)"

# The Helper's install scripts (task 029).
HELPER_RES="$APP/Contents/Resources/helper"
mkdir -p "$HELPER_RES"
cp packaging/app-helper-install.sh "$HELPER_RES/install.sh"
cp packaging/app-helper-uninstall.sh "$HELPER_RES/uninstall.sh"
cp packaging/helper-install.sh "$HELPER_RES/helper-install.sh"
chmod 0755 "$HELPER_RES/install.sh" "$HELPER_RES/uninstall.sh" "$HELPER_RES/helper-install.sh"

# Ad-hoc signature, inside-out: the bundled openconnect files, the embedded Helper and ocui (as
# <bundle id>.cli, task 036) first, then the app.
if [ -d "$APP/Contents/Helpers/openconnect" ]; then
	while IFS= read -r -d '' f; do
		codesign --force --sign - --timestamp=none "$f"
	done < <(find "$APP/Contents/Helpers/openconnect" -type f -print0)
fi
codesign --force --sign - --timestamp=none "$APP/Contents/MacOS/helper"
codesign --force --sign - --timestamp=none --identifier "$BUNDLE_ID.cli" "$APP/Contents/MacOS/ocui"
codesign --force --sign - --timestamp=none "$APP"

bash packaging/check-bundle.sh "$APP" "$BUNDLE_ID" "$VERSION"
echo "bundle: $APP"
