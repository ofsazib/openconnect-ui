#!/usr/bin/env bash
# Checks a release DMG (or, before any upload, the signed app). Every item that applies runs (items 5–10 and 13–15 need the mounted DMG and are skipped when it does not mount); each failure is
# named on stderr as `check-release: <item>`.
#
# usage: bash packaging/check-release.sh <adhoc|release> <dmg> <bundle id> <version> <build>
#        bash packaging/check-release.sh <adhoc|release> --app <app> <bundle id> <version> <build>
# Items (closed list; the --app form runs 1, 6–9 and 13–15 on <app>, with no mount and no network):
#   1  usage (exit 2)
#   2  the DMG is named OpenConnect-UI-<version>-adhoc.dmg (adhoc) / OpenConnect-UI-<version>.dmg
#   3  `codesign --verify --strict` of the DMG; release: its signature is not ad-hoc and its first
#      Authority is "Developer ID Application: …"
#   4  the DMG mounts read-only (hdiutil attach at a temp dir, detached on exit)
#   5  its top level holds exactly `OpenConnect UI.app` (a directory) and `Applications` (a link to
#      /Applications)
#   6  packaging/check-bundle.sh on the app (Info.plist, archs, minos, codesign --verify)
#   7  CFBundleVersion is <build>
#   8  `codesign --verify --strict --deep` of the app
#   9  packaging/lib.sh walk_bundle refuses nothing, and each Mach-O, #! script and data file under
#      Contents/Helpers/ (task 031.02) verifies alone,
#      carries the hardened runtime flag (0x10000) and, in a release, is not ad-hoc and has a
#      Developer ID Application authority and a timestamp
#   10 release: `spctl --assess --type execute` accepts the app
#   11 release: `spctl --assess --type open --context context:primary-signature` accepts the DMG
#   12 release: `xcrun stapler validate` passes for the app and for the DMG
#   13 signing identifiers: the app is `<id>`, `Contents/MacOS/ocui` (when present) is `<id>.cli`,
#      no other code file is `<id>` or `<id>.cli`
#   14 Helper team id: `Contents/MacOS/helper --version` is exactly `helper <version> (team-id <T>)`;
#      release: `T` is 10 of A-Z0-9 and equals the app's TeamIdentifier; adhoc: `T` is `none`
#   15 bundled openconnect (task 031, packaging/lib.sh check_bundled_openconnect):
#      Contents/Helpers/openconnect has bin/openconnect, etc/vpnc-script, etc/vpnc-wrapper,
#      etc/gnutls-config (task 031.02); its load
#      graph stays inside it; its loader / exec imports are in packaging/bundled-imports.txt;
#      every run holding a `/` in any scanned section of a bundled Mach-O (not the listed code sections, task 034.01; split at bytes outside
#      0x20-0x7e) is a `keep` row of packaging/bundled-paths.txt, plain (lib.sh PLAIN_AWK, task
#      034.02) or, as a whole, /System/ocui-none or a lib.sh system_path (under /usr/lib/ or
#      /System/Library/Frameworks/); anything else
#      fails, a `patch` row's string left in place included;
#      bin/openconnect's entitlements are exactly disable-library-validation and no other file
#      there has any; Contents/Resources/THIRD-PARTY.md has the written offer and a row per file.
#      A bundled file's minos above LSMinimumSystemVersion fails (task 034). Warning, not failure:
#      archs differ from the Agent's (a universal bundle; with RELEASE_ARCH set check-bundle.sh
#      fails it).
# Exit: 0 all pass (prints `check-release: ok`); 1 any fails; 2 usage.
set -uo pipefail
PACKAGING_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=packaging/lib.sh
. "$PACKAGING_DIR/lib.sh"

usage() {
	echo "usage: bash packaging/check-release.sh <adhoc|release> [--app <app> | <dmg>] <bundle id> <version> <build>" >&2
	exit 2
}

failed=0
fail() {
	echo "check-release: $1" >&2
	failed=1
}

[ $# -ge 1 ] || usage
mode=$1
shift
case $mode in adhoc | release) ;; *) usage ;; esac
form=dmg
case ${1:-} in
--app)
	form=app
	shift
	;;
-*) usage ;;
esac
[ $# -eq 4 ] || usage
target=${1%/} id=$2 version=$3 build=$4
[ -n "$target" ] && [ -n "$id" ] && [ -n "$version" ] && [ -n "$build" ] || usage

finish() {
	if [ "$failed" -eq 0 ]; then echo "check-release: ok"; fi
	exit "$failed"
}

if [ "$form" = app ]; then
	if [ -d "$target" ]; then
		check_app "$mode" "$target" "$id" "$version" "$build"
	else
		fail "the app $target is missing"
	fi
	finish
fi

dmg=$target
want="OpenConnect-UI-$version.dmg"
[ "$mode" = release ] || want="OpenConnect-UI-$version-adhoc.dmg"
[ "${dmg##*/}" = "$want" ] || fail "DMG name is not $want"

if codesign --verify --strict "$dmg" >/dev/null 2>&1; then
	if [ "$mode" = release ]; then
		info=$(codesign -d --verbose=2 "$dmg" 2>&1)
		if ! flags=$(printf '%s\n' "$info" | flags_of) || (((flags & 0x2) != 0)) ||
			! developer_id_authority "$info"; then
			fail "DMG: not signed with a Developer ID"
		fi
	fi
else
	fail "DMG: codesign --verify failed"
fi

mnt=$(mktemp -d "${TMPDIR:-/tmp}/ocui-check-release.XXXXXX")
mounted=0
cleanup() {
	if [ "$mounted" -eq 1 ]; then
		hdiutil_run detach -quiet "$mnt" 2>/dev/null || hdiutil detach -quiet -force "$mnt" 2>/dev/null
	fi
	rmdir "$mnt" 2>/dev/null
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

attach_error=""
if [ -f "$dmg" ] && attach_error=$(hdiutil_run attach -readonly -nobrowse -noautoopen -noverify -mountpoint "$mnt" "$dmg" 2>&1); then
	mounted=1
	app="$mnt/OpenConnect UI.app"
	seen_app=0 seen_link=0
	while IFS= read -r -d '' entry; do
		name=${entry##*/}
		case $name in
		"OpenConnect UI.app")
			if [ -d "$entry" ] && [ ! -L "$entry" ]; then seen_app=1; else fail "OpenConnect UI.app is not a directory"; fi
			;;
		Applications)
			seen_link=1
			if [ ! -L "$entry" ] || [ "$(readlink "$entry")" != /Applications ]; then
				fail "Applications is not a link to /Applications"
			fi
			;;
		*) fail "DMG holds an extra entry: $name" ;;
		esac
	done < <(find "$mnt" -mindepth 1 -maxdepth 1 -print0)
	[ "$seen_link" -eq 1 ] || fail "Applications is missing"
	if [ "$seen_app" -eq 1 ]; then
		check_app "$mode" "$app" "$id" "$version" "$build"
		if [ "$mode" = release ]; then
			spctl --assess --type execute "$app" >/dev/null 2>&1 || fail "spctl rejected the app"
			xcrun stapler validate "$app" >/dev/null 2>&1 || fail "app: no stapled ticket"
		fi
	else
		fail "OpenConnect UI.app is missing from the DMG"
	fi
else
	fail "DMG does not mount${attach_error:+: $attach_error}"
fi
if [ "$mode" = release ]; then
	spctl --assess --type open --context context:primary-signature "$dmg" >/dev/null 2>&1 || fail "spctl rejected the DMG"
	xcrun stapler validate "$dmg" >/dev/null 2>&1 || fail "DMG: no stapled ticket"
fi
finish
