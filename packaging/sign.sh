#!/usr/bin/env bash
# `make sign`: signs the bundle with the Developer ID identity, hardened runtime and the
# entitlements here, inside-out (the Helper, then the app). Human or release job only.
# Needs SIGN_IDENTITY (the certificate's name in your keychain); without it, prints what it needs
# and exits 1 before calling codesign.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

APP="target/release/bundle/OpenConnect UI.app"
if [ -z "${SIGN_IDENTITY:-}" ]; then
	echo 'sign needs SIGN_IDENTITY="Developer ID Application: <name> (<team id>)" (a certificate in your keychain), e.g. make sign SIGN_IDENTITY="…"' >&2
	exit 1
fi
[ -d "$APP" ] || { echo "sign: $APP is missing: run make bundle first" >&2; exit 1; }

codesign --force --options runtime --timestamp --entitlements packaging/helper.entitlements \
	--sign "$SIGN_IDENTITY" "$APP/Contents/MacOS/helper"
codesign --force --options runtime --timestamp --entitlements packaging/agent.entitlements \
	--sign "$SIGN_IDENTITY" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"
