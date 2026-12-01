#!/usr/bin/env bash
# `make notarize` and the notarize steps of `make release`: submits an app or a DMG with
# xcrun notarytool, waits at most NOTARY_TIMEOUT (2 h), and staples the ticket only when Apple
# answers `Accepted`. Human or release job only.
#
# usage: bash packaging/notarize.sh [<path>]     (default: target/release/bundle/OpenConnect UI.app)
#   <path> is a directory named *.app (zipped with ditto next to it; the zip is removed on exit) or
#   a regular file named *.dmg (submitted as is); anything else exits 1 before xcrun.
# Needs NOTARY_PROFILE (a keychain profile made with `xcrun notarytool store-credentials`); without
# it, prints what it needs and exits 1 before calling xcrun. No password is read from the Makefile
# or the environment.
# The answer (`--output-format json`) is read with plutil: the submission passes only when
# notarytool exits 0 and `status` is `Accepted`. Otherwise (Invalid, Rejected, a timeout, any
# other status, unreadable output) it exits 1 and prints `xcrun notarytool log <id> …` when the id
# is UUID-shaped, else `xcrun notarytool history …`. A failed staple exits 1.
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
NOTARY_TIMEOUT=2h

[ $# -le 1 ] || { echo "usage: bash packaging/notarize.sh [<app or dmg>]" >&2; exit 2; }
path=${1:-"$ROOT/target/release/bundle/OpenConnect UI.app"}
path=${path%/}
if [ -z "${NOTARY_PROFILE:-}" ]; then
	echo 'notarize needs NOTARY_PROFILE=<keychain profile from xcrun notarytool store-credentials>, e.g. make notarize NOTARY_PROFILE=ocui-notary' >&2
	exit 1
fi
name=${path##*/}
zip=""
cleanup() { [ -z "$zip" ] || rm -f -- "$zip"; }
trap cleanup EXIT
if [ -d "$path" ] && [ ! -L "$path" ] && [[ $name == *.app ]]; then
	zip="${path%.app}.zip"
	ditto -c -k --keepParent "$path" "$zip"
	submit=$zip
elif [ -f "$path" ] && [ ! -L "$path" ] && [[ $name == *.dmg ]]; then
	submit=$path
else
	echo "notarize: $path is not an .app directory or a .dmg file" >&2
	exit 1
fi

status=0
out=$(xcrun notarytool submit "$submit" --keychain-profile "$NOTARY_PROFILE" --wait --timeout "$NOTARY_TIMEOUT" --output-format json) || status=$?
state=$(printf '%s' "$out" | plutil -extract status raw -o - - 2>/dev/null) || state=""
id=$(printf '%s' "$out" | plutil -extract id raw -o - - 2>/dev/null) || id=""
if [ "$status" -ne 0 ] || [ "$state" != Accepted ]; then
	case $state in
	"" | *[!A-Za-z\ ]*) shown="unreadable" ;;
	*) shown=$state ;;
	esac
	echo "notarize: $name was not accepted (status: $shown; notarytool exit $status)" >&2
	profile=$(printf '%q' "$NOTARY_PROFILE")
	if [ ${#id} -eq 36 ] && [[ $id != *[!0-9A-Fa-f-]* ]]; then
		echo "notarize: see why with: xcrun notarytool log $id --keychain-profile $profile" >&2
	else
		echo "notarize: find the submission with: xcrun notarytool history --keychain-profile $profile" >&2
	fi
	exit 1
fi
if ! xcrun stapler staple "$path" >/dev/null; then
	echo "notarize: stapling $name failed" >&2
	exit 1
fi
echo "notarize: $name accepted and stapled"
