#!/usr/bin/env bash
# The release workflow's zip step (task 034): packs one architecture's app for the GitHub release.
#
# usage: RELEASE_ARCH=<arm64|x86_64> bash packaging/release-zip.sh <app> <out dir>
# <app> must be named `OpenConnect UI.app` (the name the cask's `app` stanza installs) and signed
# (`codesign --verify --strict`); RELEASE_ARCH must be `arm64` or `x86_64` (closed list) and equal
# to `lipo -archs` of <app>/Contents/MacOS/agent; the version is the app's
# CFBundleShortVersionString, of scripts/lib/semver.mjs's X.Y.Z form.
# Writes <out dir>/OpenConnect-UI-<version>-<arch>.zip (`ditto -c -k --keepParent`, so the zip's
# one top-level entry is the app) and <zip>.sha256 (one `shasum -a 256` line: `<hash>  <zip name>`),
# replacing files already there. Prints `release-zip: <zip>`.
# Exit: 0 written; 1 refused (unsigned app, arch or version mismatch) or a tool failed; 2 usage.
set -euo pipefail

usage() {
	echo "usage: RELEASE_ARCH=<arm64|x86_64> bash packaging/release-zip.sh <app> <out dir>" >&2
	exit 2
}
[ $# -eq 2 ] || usage
app=${1%/} out=$2
case ${RELEASE_ARCH:-} in
arm64 | x86_64) arch=$RELEASE_ARCH ;;
*)
	echo "release-zip: RELEASE_ARCH=${RELEASE_ARCH:-} is not arm64 or x86_64" >&2
	exit 2
	;;
esac
[ "${app##*/}" = "OpenConnect UI.app" ] || { echo "release-zip: the app must be named 'OpenConnect UI.app'" >&2; exit 2; }
[ -d "$app" ] && [ ! -L "$app" ] || { echo "release-zip: $app is not a directory" >&2; exit 1; }
codesign --verify --strict "$app" >/dev/null 2>&1 || { echo "release-zip: $app is not signed or its signature is not valid" >&2; exit 1; }
got=$(lipo -archs "$app/Contents/MacOS/agent" 2>/dev/null) || got=""
[ "$got" = "$arch" ] || { echo "release-zip: Contents/MacOS/agent is '$got', not $arch" >&2; exit 1; }
version=$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist" 2>/dev/null) || version=""
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
node -e 'import(require("node:url").pathToFileURL(process.argv[1]).href).then((m) => process.exit(m.parseVersion(process.argv[2]) ? 0 : 1))' \
	"$ROOT/scripts/lib/semver.mjs" "$version" || { echo "release-zip: version '$version' is not X.Y.Z" >&2; exit 1; }
mkdir -p "$out"
name="OpenConnect-UI-$version-$arch.zip"
rm -f -- "$out/$name" "$out/$name.sha256"
ditto -c -k --keepParent "$app" "$out/$name"
(cd "$out" && shasum -a 256 "$name" >"$name.sha256")
echo "release-zip: $out/$name"
