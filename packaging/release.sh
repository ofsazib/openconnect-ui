#!/usr/bin/env bash
# The chain of `make release` and `make release-adhoc` after `make bundle`.
#
# usage: bash packaging/release.sh check-credentials
#        bash packaging/release.sh release <app>
#        bash packaging/release.sh adhoc <app>
# check-credentials: SIGN_IDENTITY must be set, non-empty and not `-` (the ad-hoc identity), and
#   NOTARY_PROFILE set and non-empty; else each failing one is named and it exits 1. `release`
#   runs it first, before any tool.
# release: meta → sign (sign.sh) → precheck (check-release.sh --app: the local checks, before any
#   upload) → notarize-app (notarize.sh: submit, staple) → dmg (dmg.sh) → sign-dmg → notarize-dmg →
#   verify (check-release.sh on the DMG).
# adhoc: meta → sign (sign.sh --adhoc) → precheck → dmg → sign-dmg (ad-hoc) → verify; no
#   notarization.
# meta: bundle id and version from packaging/app-meta.sh; the build is BUILD_NUMBER (default 1).
# Each step's failure prints `release: step <name> failed` and exits 1. Prints `release: <dmg>`.
set -euo pipefail
PACKAGING_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

usage() {
	echo "usage: bash packaging/release.sh check-credentials | release <app> | adhoc <app>" >&2
	exit 2
}

check_credentials() {
	local bad=0
	if [ -z "${SIGN_IDENTITY:-}" ]; then
		echo 'release needs SIGN_IDENTITY="Developer ID Application: <name> (<team id>)" (a certificate in your keychain)' >&2
		bad=1
	elif [ "$SIGN_IDENTITY" = - ]; then
		echo 'release: "-" is the ad-hoc identity; for an ad-hoc build use make release-adhoc' >&2
		bad=1
	fi
	if [ -z "${NOTARY_PROFILE:-}" ]; then
		echo 'release needs NOTARY_PROFILE=<keychain profile from xcrun notarytool store-credentials>' >&2
		bad=1
	fi
	[ "$bad" -eq 0 ] || exit 1
}

step() {
	local name=$1
	shift
	"$@" || {
		echo "release: step $name failed" >&2
		exit 1
	}
}

meta() {
	local line
	line=$(bash "$PACKAGING_DIR/app-meta.sh") || return 1
	read -r ID VERSION <<<"$line"
	[ -n "${ID:-}" ] && [ -n "${VERSION:-}" ]
}

make_dmg() {
	local out
	out=$(bash "$PACKAGING_DIR/dmg.sh" "$APP") || return 1
	out=$(printf '%s\n' "$out" | tail -n 1)
	case $out in "dmg: "*) DMG=${out#dmg: } ;; *) return 1 ;; esac
	[ -f "$DMG" ]
}

sign_dmg() {
	codesign --force "$@" "$DMG" && codesign --verify --strict "$DMG"
}

case ${1:-} in
check-credentials)
	[ $# -eq 1 ] || usage
	check_credentials
	exit 0
	;;
release | adhoc) [ $# -eq 2 ] || usage ;;
*) usage ;;
esac
MODE=$1 APP=${2%/}
[ "$MODE" = adhoc ] || check_credentials
[ -d "$APP" ] || { echo "release: $APP is missing: run make bundle first" >&2; exit 1; }
BUILD=${BUILD_NUMBER:-1}
ID="" VERSION="" DMG=""

step meta meta
if [ "$MODE" = release ]; then
	step sign bash "$PACKAGING_DIR/sign.sh" "$APP"
	step precheck bash "$PACKAGING_DIR/check-release.sh" release --app "$APP" "$ID" "$VERSION" "$BUILD"
	step notarize-app bash "$PACKAGING_DIR/notarize.sh" "$APP"
	step dmg make_dmg
	step sign-dmg sign_dmg --sign "$SIGN_IDENTITY" --timestamp
	step notarize-dmg bash "$PACKAGING_DIR/notarize.sh" "$DMG"
	step verify bash "$PACKAGING_DIR/check-release.sh" release "$DMG" "$ID" "$VERSION" "$BUILD"
else
	step sign bash "$PACKAGING_DIR/sign.sh" --adhoc "$APP"
	step precheck bash "$PACKAGING_DIR/check-release.sh" adhoc --app "$APP" "$ID" "$VERSION" "$BUILD"
	step dmg make_dmg
	step sign-dmg sign_dmg --sign - --timestamp=none
	step verify bash "$PACKAGING_DIR/check-release.sh" adhoc "$DMG" "$ID" "$VERSION" "$BUILD"
fi
echo "release: $DMG"
