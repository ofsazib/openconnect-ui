#!/usr/bin/env bash
# The release workflow's tap step (task 034 §8, §13 concurrency): commits the rendered cask to a
# checkout of ofsazib/homebrew-tap and pushes it. The job's `actions/checkout` of the tap holds
# TAP_TOKEN; this script never reads it.
#
# usage: bash scripts/release/tap-push.sh <tap checkout> <cask file> <X.Y.Z>
# Copies <cask file> to <tap checkout>/Casks/openconnect-ui.rb (creating Casks/ on the first
# release). No change → prints `tap-push: unchanged openconnect-ui X.Y.Z`, exit 0, nothing pushed.
# Else one commit `openconnect-ui X.Y.Z` (author github-actions[bot]) pushed to the checkout's
# branch on origin. A refused push → `git pull --rebase` once and one more push; a rebase conflict
# → `git rebase --abort`, exit 1; a second refusal → exit 1. Prints `tap-push: pushed openconnect-ui X.Y.Z`.
# Exit: 0 pushed or unchanged; 1 refused twice, a rebase conflict or a git failure; 2 usage.
set -uo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)

usage() {
	echo "usage: bash scripts/release/tap-push.sh <tap checkout> <cask file> <X.Y.Z>" >&2
	exit 2
}
[ $# -eq 3 ] || usage
tap=$1 cask=$2 version=$3
[ -d "$tap/.git" ] || { echo "tap-push: $tap is not a git checkout" >&2; usage; }
[ -f "$cask" ] && [ ! -L "$cask" ] || { echo "tap-push: $cask is not a file" >&2; usage; }
node -e 'import(require("node:url").pathToFileURL(process.argv[1]).href).then((m) => process.exit(m.parseVersion(process.argv[2]) ? 0 : 1))' \
	"$ROOT/scripts/lib/semver.mjs" "$version" || usage

g() { git -C "$tap" "$@"; }
branch=$(g symbolic-ref --short HEAD) || { echo "tap-push: the tap checkout is not on a branch" >&2; exit 1; }
mkdir -p "$tap/Casks" && cp "$cask" "$tap/Casks/openconnect-ui.rb" || exit 1
g add Casks/openconnect-ui.rb || exit 1
if g diff --cached --quiet; then
	echo "tap-push: unchanged openconnect-ui $version"
	exit 0
fi
g -c user.name="github-actions[bot]" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
	commit -q -m "openconnect-ui $version" || exit 1
if ! g push -q origin "HEAD:$branch"; then
	echo "tap-push: push rejected; rebasing once" >&2
	if ! g -c user.name="github-actions[bot]" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
		pull -q --rebase origin "$branch"; then
		g rebase --abort 2>/dev/null
		echo "tap-push: rebase failed; aborted" >&2
		exit 1
	fi
	g push -q origin "HEAD:$branch" || { echo "tap-push: push failed after one rebase" >&2; exit 1; }
fi
echo "tap-push: pushed openconnect-ui $version"
