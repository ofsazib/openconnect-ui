#!/usr/bin/env bash
# `make notarize`: submits the signed bundle with xcrun notarytool, waits, then staples the ticket.
# Human or release job only. Needs NOTARY_PROFILE (a keychain profile made with
# `xcrun notarytool store-credentials`); without it, prints what it needs and exits 1 before
# calling xcrun. No password is read from the Makefile or the environment.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

APP="target/release/bundle/OpenConnect UI.app"
ZIP="target/release/bundle/OpenConnect UI.zip"
if [ -z "${NOTARY_PROFILE:-}" ]; then
	echo 'notarize needs NOTARY_PROFILE=<keychain profile from xcrun notarytool store-credentials>, e.g. make notarize NOTARY_PROFILE=ocui-notary' >&2
	exit 1
fi
[ -d "$APP" ] || { echo "notarize: $APP is missing: run make bundle and make sign first" >&2; exit 1; }

ditto -c -k --keepParent "$APP" "$ZIP"
xcrun notarytool submit "$ZIP" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$APP"
