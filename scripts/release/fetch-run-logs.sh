#!/usr/bin/env bash
# The release workflow's scan job input (task 034 AC 6): downloads, for the current run
# (GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT, GH_REPO), the log of every completed job into
# <dir>/logs/<job id>.txt and every artifact into <dir>/artifacts/ (`gh run download`). The
# running job's own log is not available yet (task 034 Known limit 11). Needs GH_TOKEN with
# `actions: read`. CI only; any gh failure exits 1 (a scan that can't fetch is not a pass).
#
# usage: bash scripts/release/fetch-run-logs.sh <dir>
set -euo pipefail
[ $# -eq 1 ] || { echo "usage: bash scripts/release/fetch-run-logs.sh <dir>" >&2; exit 2; }
: "${GH_REPO:?GH_REPO is not set}" "${GITHUB_RUN_ID:?GITHUB_RUN_ID is not set}"
dir=$1
mkdir -p "$dir/logs" "$dir/artifacts"
attempt=${GITHUB_RUN_ATTEMPT:-1}
ids=$(gh api --paginate "repos/$GH_REPO/actions/runs/$GITHUB_RUN_ID/attempts/$attempt/jobs" \
	--jq '.jobs[] | select(.status == "completed") | .id')
for id in $ids; do
	case $id in *[!0-9]* | "") echo "fetch-run-logs: odd job id '$id'" >&2; exit 1 ;; esac
	gh api "repos/$GH_REPO/actions/jobs/$id/logs" >"$dir/logs/$id.txt"
done
if [ -n "$(gh api "repos/$GH_REPO/actions/runs/$GITHUB_RUN_ID/artifacts" --jq '.artifacts[].name')" ]; then
	gh run download "$GITHUB_RUN_ID" --dir "$dir/artifacts"
fi
echo "fetch-run-logs: $(echo $ids | wc -w | tr -d ' ') job logs"
