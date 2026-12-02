#!/usr/bin/env bash
# The release workflow's publish step (task 034 AC 2, §8; plan F2). Needs GH_TOKEN (contents:
# write) for `gh`; the repository is gh's default (the checkout's, or GH_REPO).
#
# usage: bash scripts/release/publish.sh v<X.Y.Z> <dir>
# <dir> holds OpenConnect-UI-X.Y.Z-arm64.zip, OpenConnect-UI-X.Y.Z-x86_64.zip and SHA256SUMS (each
# must exist before any gh call). The release's state decides the one write (closed list):
#   no release for the tag   → `gh release create <tag> <3 files> --title <tag> --notes-file <f>`
#   0–2 of the 3 asset names → `gh release upload <tag> <3 files> --clobber` (an earlier run
#                              stopped mid-upload; no cask can point at it: the tap job runs only
#                              after the 3 assets pass verify)
#   all 3 asset names        → exit 1 `release <tag> already published; delete it to rebuild`,
#                              nothing written (a live cask may pin those hashes)
# `gh release view` failing other than with "release not found" → exit 1, nothing written.
# Prints `publish: created <tag>` or `publish: completed <tag>`.
# Exit: 0 written; 1 refused or a gh call failed; 2 usage.
set -uo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)

usage() {
	echo "usage: bash scripts/release/publish.sh v<X.Y.Z> <dir>" >&2
	exit 2
}
[ $# -eq 2 ] || usage
tag=$1 dir=${2%/}
case $tag in v*) ;; *) usage ;; esac
version=${tag#v}
node -e 'import(require("node:url").pathToFileURL(process.argv[1]).href).then((m) => process.exit(m.parseVersion(process.argv[2]) ? 0 : 1))' \
	"$ROOT/scripts/lib/semver.mjs" "$version" || usage

names=("OpenConnect-UI-$version-arm64.zip" "OpenConnect-UI-$version-x86_64.zip" SHA256SUMS)
files=()
for n in "${names[@]}"; do
	f="$dir/$n"
	[ -f "$f" ] && [ ! -L "$f" ] || { echo "publish: $f is missing" >&2; exit 1; }
	files+=("$f")
done

err=$(mktemp "${TMPDIR:-/tmp}/ocui-publish.XXXXXX")
notes=$(mktemp "${TMPDIR:-/tmp}/ocui-notes.XXXXXX")
trap 'rm -f -- "$err" "$notes"' EXIT

if view=$(gh release view "$tag" --json assets 2>"$err"); then
	present=$(printf '%s' "$view" | node -e '
		const want = process.argv.slice(1);
		const j = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
		const names = new Set((j.assets || []).map((a) => a.name));
		console.log(want.filter((n) => names.has(n)).length);' "${names[@]}") || {
		echo "publish: gh release view printed no asset list" >&2
		exit 1
	}
	if [ "$present" -eq 3 ]; then
		echo "publish: release $tag already published; delete it to rebuild" >&2
		exit 1
	fi
	gh release upload "$tag" "${files[@]}" --clobber || { echo "publish: gh release upload failed" >&2; exit 1; }
	echo "publish: completed $tag"
elif grep -q 'release not found' "$err"; then
	cat >"$notes" <<NOTES
OpenConnect UI $version, one ad-hoc signed app per architecture.

Install: \`brew install --cask ofsazib/tap/openconnect-ui\` (the cask states the minimum macOS for
each architecture). By hand: download the zip for your Mac, check it against SHA256SUMS, unzip,
move the app to /Applications and open it with Open Anyway (System Settings → Privacy & Security).
Changes: CHANGELOG.md.
NOTES
	gh release create "$tag" "${files[@]}" --title "$tag" --notes-file "$notes" ||
		{ echo "publish: gh release create failed" >&2; exit 1; }
	echo "publish: created $tag"
else
	echo "publish: gh release view failed: $(cat "$err")" >&2
	exit 1
fi
