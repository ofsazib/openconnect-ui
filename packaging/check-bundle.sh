#!/usr/bin/env bash
# Checks an app bundle, reading each Info.plist key with plutil (never a text search).
#
# usage: bash packaging/check-bundle.sh <app> <bundle id> <version>
# Items (closed list; every one is checked and each failure is named):
#   Info.plist parses; CFBundleIdentifier = <bundle id>; CFBundleShortVersionString = <version>;
#   CFBundleVersion non-empty; LSUIElement is the boolean true; LSMinimumSystemVersion is the
#   string 13.0; NSLocationUsageDescription and NSLocationWhenInUseUsageDescription are each the string
#   "OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks." (task 023);
#   Contents/MacOS/<CFBundleExecutable> is an executable file; Contents/MacOS/helper and
#   Contents/MacOS/ocui (task 036) are executable files;
#   Contents/Resources/helper/{install.sh,uninstall.sh,helper-install.sh} (task 029) are each a
#   regular file (not a symlink), mode 0755, byte-equal to its source
#   (packaging/app-helper-install.sh, packaging/app-helper-uninstall.sh,
#   packaging/helper-install.sh beside this script); codesign --verify passes; and for
#   Contents/MacOS/agent, Contents/MacOS/helper, Contents/MacOS/ocui (each required) and every
#   other regular file in the bundle that `lipo -archs` reads (a
#   Mach-O), except the files under Contents/Helpers/openconnect/ (task 031: the bundled
#   openconnect is single-arch with Homebrew's minos; check-release.sh item 15 checks that tree):
#   its archs are exactly x86_64 and arm64, and for each slice `vtool -show-build` lists
#   exactly one LC_BUILD_VERSION, with platform MACOS and minos 13.0, and no LC_VERSION_MIN_*
#   command. Another file lipo can't read is not a Mach-O and is skipped (Contents/MacOS/agent,
#   helper and ocui fail instead); symlinks are not followed.
# Exit: 0 all pass; 1 any fails; 2 usage.
set -uo pipefail

[ $# -eq 3 ] || { echo "usage: bash packaging/check-bundle.sh <app> <bundle id> <version>" >&2; exit 2; }
APP=$1 WANT_ID=$2 WANT_VERSION=$3
PLIST="$APP/Contents/Info.plist"
failed=0

fail() {
	echo "check-bundle: $1" >&2
	failed=1
}

key() { plutil -extract "$1" raw -o - "$PLIST" 2>/dev/null; }
key_type() { plutil -type "$1" "$PLIST" 2>/dev/null; }

if ! plutil -lint -s "$PLIST" >/dev/null 2>&1; then
	fail "Info.plist is missing or does not parse"
else
	[ "$(key CFBundleIdentifier)" = "$WANT_ID" ] || fail "CFBundleIdentifier is not $WANT_ID"
	[ "$(key CFBundleShortVersionString)" = "$WANT_VERSION" ] || fail "CFBundleShortVersionString is not $WANT_VERSION"
	[ -n "$(key CFBundleVersion)" ] || fail "CFBundleVersion is missing"
	if [ "$(key_type LSUIElement)" != bool ] || [ "$(key LSUIElement)" != true ]; then
		fail "LSUIElement is not the boolean true"
	fi
	if [ "$(key_type LSMinimumSystemVersion)" != string ] || [ "$(key LSMinimumSystemVersion)" != 13.0 ]; then
		fail "LSMinimumSystemVersion is not 13.0"
	fi
	LOCATION_TEXT="OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks."
	for k in NSLocationUsageDescription NSLocationWhenInUseUsageDescription; do
		if [ "$(key_type "$k")" != string ] || [ "$(key "$k")" != "$LOCATION_TEXT" ]; then
			fail "$k is not the Location text"
		fi
	done
	exe=$(key CFBundleExecutable)
	if [ -z "$exe" ] || [ ! -f "$APP/Contents/MacOS/$exe" ] || [ ! -x "$APP/Contents/MacOS/$exe" ]; then
		fail "CFBundleExecutable is not an executable in Contents/MacOS"
	fi
fi
if [ ! -f "$APP/Contents/MacOS/helper" ] || [ ! -x "$APP/Contents/MacOS/helper" ]; then
	fail "Contents/MacOS/helper is not an executable (the embedded Helper)"
fi
if [ ! -f "$APP/Contents/MacOS/ocui" ] || [ ! -x "$APP/Contents/MacOS/ocui" ]; then
	fail "Contents/MacOS/ocui is not an executable (the command-line tool)"
fi

# The Helper's install scripts (task 029): name in the app, source beside this script.
SRC_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
for pair in install.sh:app-helper-install.sh uninstall.sh:app-helper-uninstall.sh helper-install.sh:helper-install.sh; do
	name=${pair%%:*} src=$SRC_DIR/${pair#*:}
	f="$APP/Contents/Resources/helper/$name"
	if [ -L "$f" ] || [ ! -f "$f" ]; then
		fail "Contents/Resources/helper/$name is missing or not a regular file"
	elif [ "$(stat -f %Lp "$f")" != 755 ]; then
		fail "Contents/Resources/helper/$name is not mode 0755"
	elif ! cmp -s "$f" "$src"; then
		fail "Contents/Resources/helper/$name differs from packaging/${pair#*:}"
	fi
done

# One line per load command of one slice: `<cmd>|<platform>|<minos>` (empty when the command has
# no such key), read from vtool's `key value` lines, a block per `Load command N`.
build_commands() {
	vtool -arch "$2" -show-build "$1" 2>/dev/null | awk '
		/^Load command / { if (n) print cmd "|" platform "|" minos; n = 1; cmd = ""; platform = ""; minos = ""; next }
		n && $1 == "cmd" { cmd = $2 }
		n && $1 == "platform" { platform = $2 }
		n && $1 == "minos" { minos = $2 }
		END { if (n) print cmd "|" platform "|" minos }'
}

# Checks one Mach-O: archs exactly {x86_64, arm64}; per slice exactly one load command of the
# LC_BUILD_VERSION / LC_VERSION_MIN_* kind, an LC_BUILD_VERSION with platform MACOS and minos 13.0.
# A file lipo can't read is skipped, unless `required` (agent, helper) is 1: then it fails.
check_macho() {
	local file=$1 name=$2 required=$3 archs sorted arch builds versions cmd platform minos
	if ! archs=$(lipo -archs "$file" 2>/dev/null); then
		[ "$required" -eq 1 ] && fail "$name is not a Mach-O"
		return 0
	fi
	sorted=$(printf '%s\n' $archs | LC_ALL=C sort | tr '\n' ' ')
	if [ "$sorted" != "arm64 x86_64 " ]; then
		fail "$name: archs are '$archs', not x86_64 arm64"
	fi
	for arch in $archs; do
		builds=0 versions=0 platform="" minos=""
		while IFS='|' read -r cmd p m; do
			case $cmd in
			LC_BUILD_VERSION) builds=$((builds + 1)) platform=$p minos=$m ;;
			LC_VERSION_MIN_*) versions=$((versions + 1)) ;;
			esac
		done < <(build_commands "$file" "$arch")
		if [ "$builds" -eq 0 ]; then
			fail "$name ($arch): no LC_BUILD_VERSION"
		elif [ $((builds + versions)) -ne 1 ]; then
			fail "$name ($arch): more than one build-version command"
		elif [ "$platform" != MACOS ]; then
			fail "$name ($arch): platform is '$platform', not MACOS"
		elif [ "$minos" != 13.0 ]; then
			fail "$name ($arch): minos is '$minos', not 13.0"
		fi
	done
}

if [ -d "$APP" ]; then
	while IFS= read -r -d '' file; do
		rel=${file#"$APP"/}
		case $rel in
		Contents/Helpers/openconnect/*) continue ;;
		Contents/MacOS/agent | Contents/MacOS/helper | Contents/MacOS/ocui) required=1 ;;
		*) required=0 ;;
		esac
		check_macho "$file" "$rel" "$required"
	done < <(find "$APP" -type f -print0)
fi
codesign --verify --strict "$APP" >/dev/null 2>&1 || fail "codesign --verify failed (unsigned or modified)"

if [ "$failed" -eq 0 ]; then echo "check-bundle: ok"; fi
exit "$failed"
