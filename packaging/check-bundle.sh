#!/usr/bin/env bash
# Checks an app bundle, reading each Info.plist key with plutil (never a text search).
#
# usage: bash packaging/check-bundle.sh <app> <bundle id> <version>
# Items (closed list; every one is checked and each failure is named):
#   Info.plist parses; CFBundleIdentifier = <bundle id>; CFBundleShortVersionString = <version>;
#   CFBundleVersion non-empty; LSUIElement is the boolean true; Contents/MacOS/<CFBundleExecutable>
#   is an executable file; Contents/MacOS/helper is an executable file; codesign --verify passes.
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
	exe=$(key CFBundleExecutable)
	if [ -z "$exe" ] || [ ! -f "$APP/Contents/MacOS/$exe" ] || [ ! -x "$APP/Contents/MacOS/$exe" ]; then
		fail "CFBundleExecutable is not an executable in Contents/MacOS"
	fi
fi
if [ ! -f "$APP/Contents/MacOS/helper" ] || [ ! -x "$APP/Contents/MacOS/helper" ]; then
	fail "Contents/MacOS/helper is not an executable (the embedded Helper)"
fi
codesign --verify --strict "$APP" >/dev/null 2>&1 || fail "codesign --verify failed (unsigned or modified)"

if [ "$failed" -eq 0 ]; then echo "check-bundle: ok"; fi
exit "$failed"
