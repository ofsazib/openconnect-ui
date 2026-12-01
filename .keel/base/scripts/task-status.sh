#!/usr/bin/env bash
# One line per task worktree, so the coordinator session reports status without
# reading logs:  <id> · <branch> · <status> · r<round> · <last timeline row of <id>-log-orch.md>
#
# Read-only: it reads git's worktree list and each worktree's own files, and changes nothing.
# Lists the worktrees git lists under <main checkout>/.claude/worktrees/task-<id>; any other
# worktree is skipped. Run it from anywhere in the repository: bash scripts/task-status.sh
set -euo pipefail
if [ -n "${ZSH_VERSION:-}" ]; then
	setopt nonomatch
fi

main=$(dirname "$(cd "$(git rev-parse --git-common-dir)" && pwd -P)")
found=0

while IFS= read -r line; do
	case "$line" in
	"worktree "*) wt=${line#worktree } ;;
	*) continue ;;
	esac
	case "$wt" in
	"$main/.claude/worktrees/task-"*) ;;
	*) continue ;;
	esac
	id=${wt##*/task-}
	found=1
	if [ ! -d "$wt" ]; then
		echo "$id · folder gone (git still lists it)"
		continue
	fi
	branch=$(git -C "$wt" branch --show-current 2>/dev/null || true)
	branch=${branch:-detached}
	doc=
	for f in "$wt"/docs/03-backlog/tasks/*/"$id"-*.md "$wt"/docs/03-backlog/tasks/dev-done/*/"$id"-*.md; do
		[ -f "$f" ] || continue
		case "${f##*/}" in "$id"-log-*) continue ;; esac
		doc=$f
		break
	done
	task_status=$( [ -n "$doc" ] && sed -n -E 's/^status: *([^#]*[^#[:space:]])?[[:space:]]*(#.*)?$/\1/p' "$doc" | head -n 1 || true)
	round=0
	orch=
	for f in "$wt"/docs/03-backlog/tasks/*/"$id"-log-* "$wt"/docs/03-backlog/tasks/dev-done/*/"$id"-log-*; do
		[ -f "$f" ] || continue
		name=${f##*/}
		case "$name" in "$id"-log-orch.md) orch=$f ;; esac
		n=$(printf '%s\n' "${name#"$id"-log-}" | sed -n -E 's/^(imp|rev)-r([0-9]+).*/\2/p')
		if [ -n "$n" ] && [ "$n" -gt "$round" ]; then round=$n; fi
	done
	last=
	if [ -n "$orch" ]; then
		last=$(grep '^| 20' "$orch" | tail -n 1 | cut -c1-160 || true)
	fi
	echo "$id · $branch · ${task_status:-no doc} · r$round · ${last:-no orch log yet}"
done < <(git worktree list --porcelain)

[ "$found" = 1 ] || echo "no task worktrees"
