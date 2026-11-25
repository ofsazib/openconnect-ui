# Orchestration — rare cases

Read a section here only when its case happens. The main loop is in `ORCHESTRATION.md`.

## Usage hold (plan limit)

The loop pauses by itself when the 5-hour plan usage reaches 97% (`USAGE_HOLD_PERCENT`), and
carries on after the window resets. It never stops the loop and needs no human.

- **Detect.** The project status line (`.claude/hooks/usage-status.mjs`, set in `.claude/settings.json`)
  gets `rate_limits.five_hour.{used_percentage, resets_at}` from Claude Code (claude.ai Pro/Max
  only) and saves them to `.claude/state/usage.json` (git-ignored). It refreshes every 60 s.
- **Gate.** A `PreToolUse` hook on `Agent` and `SendMessage` (`.claude/hooks/usage-gate.mjs`) blocks
  every spawn or resume of an agent while usage is at or over the threshold and `resets_at` is in
  the future. It tells the orchestrator when the hold ends.
- **Wait.** When the gate blocks, the orchestrator runs
  `node .claude/hooks/wait-for-reset.mjs` with `run_in_background: true` (no model tokens used
  while it waits), adds one _Decisions_ row to the task's orch log ("usage hold until <time>"),
  and continues from the same step when it exits. The hold lasts until `resets_at` + 2 min.
  Agents that are already running are not stopped; the gate only stops the next step.
- **Manual hold.** A human (or the orchestrator, for a time the human gives) can write an ISO time
  or epoch seconds into `.claude/state/hold-until.txt`. The gate honors it the same way. Delete the
  file to clear it.
- **Limits.** The status line only runs while Claude Code is drawing it. If the data is missing
  (no `rate_limits`, for example an API-key login, or an editor that does not run the status
  line) the gate cannot see the usage, so a human gives the reset time via `hold-until.txt`.
  A stale `usage.json` is safe: usage only drops at `resets_at`. Time spent on hold is not
  counted in the task's working time.
- **Opus rate limits** (`ORCHESTRATION.md` → _Roles_) still apply: an agent stopped by a limit is resumed after the wait,
  not downgraded.

## After the PR (human-driven, orchestrator assists)

- **Merged (auto):** step 6b already set `Merged to dev` on the task branch. Nothing more to do.
- **Merged (by a human, when auto-merge was skipped):** when the human says the PR merged,
  `git checkout dev && git pull --ff-only`, set `status: Merged to dev` in the task doc, commit,
  and tell the human: `git push origin dev`.
- **Promotion `dev` → `main`:** first check _Post-merge reviews_ (below): a filed security
  `Bug` that is still open, and not accepted in writing in its review file, stops the promotion;
  say which. Otherwise, on request, list every task doc on `dev` with
  `status: Merged to dev` as the PR description ("Tasks included: 004, 005, 005.01 …"). After the
  human merges that PR, set those tasks to `In QA`, commit, human pushes.
- **QA result:** passed → `Done` (commit, human pushes). Failed → QA runs `create-task` for a
  `Bug` `PPP.SS` with `parent: PPP`; the original task stays `In QA` until its bugs are `Done`.
  All these edits happen at the archived path under `dev-done/<phase>/`.

## Post-merge reviews

Every review a human (or a session they ask) makes of a merged PR is saved, so its findings are
filed rather than lost in chat:

- **File.** `docs/03-backlog/reviews/<PR number>.md`, copied from
  `docs/03-backlog/reviews/TEMPLATE.md`: PR link, task id, reviewer, date, then one row per finding
  with its outcome — a `Bug` task id (filed through `create-task`, `parent:` the task) or
  `accepted: <reason>`. A finding with neither is not done. Commit it on the next task branch (only
  humans push `dev`) or on the Bug's own branch.
- **Promotion gate.** `dev` → `main` waits while a `Bug` filed from a review's _security_
  finding is open (not `Merged to dev` or later), unless that review file accepts the risk in
  writing (`accepted: <reason>` on that row, with who accepted it).
- Deferred security items not yet decided by a human are not in any review file until they are
  filed.

## Fixes found after the PR is open

When a review of an open PR finds problems and the human wants them fixed in the same PR:

- Write a follow-up task `PPP.SS` (`parent: PPP`, `depends_on: []`) with `create-task`. Its doc
  goes on the parent's branch (not a branch of its own), so it ships with the fix.
- Merge `origin/dev` into the parent's branch when `node scripts/merge-recheck.mjs --pre-review` says
  `merge-dev` (ORCHESTRATION.md step 2), then run the normal loop
  (steps 2–5) for `PPP.SS` on that branch, with its own `PPP.SS-log-orch.md`. When the human asks
  to keep work uncommitted for review, the agents work on the uncommitted tree and nothing is
  committed until the human approves.
- When it passes, archive `PPP.SS`'s doc and logs to `dev-done/<phase>/` next to the parent's, link its
  orch log from the parent's _Related logs_, and add its id to the roadmap and to the _Tasks_ cell
  of its `fr_refs` rows.

## Platform contract (Windows, macOS, Linux)

Developers may work on Windows, macOS or Linux; the deploy target is Linux. The gate is designed so
that this does not matter:

- **Every gate runs the same way on every host.** Scripts are invoked as `sh ./scripts/...`, so a
  lost exec bit on a Windows checkout changes nothing.
- **A gate step that behaves differently per host is a defect in that step**, not a local quirk.
- **Fix it in the same task** when the fix is small and inside the component being worked on, limited to
  making the step behave the same on every host. Anything larger is a STOP and an escalation.
- **A round may never PASS on a workaround.** The gate must pass as written. A substitution, a
  different shell, a hand-run container or a "known issue" note means the round is not green.
- **No catalogue of host quirks lives in this file.** A fact about a quirk belongs as a comment
  next to the code that handles it (for example a guard at the top of the script it affects).
- **Diagnose from what you observe, not from what a document claims.** Reproduce and isolate a
  gate failure before writing any explanation down; later rounds believe what a log says.

## Deferred (with triggers)

- **Protected branches on GitHub** (`dev`, `main`: no force-push, merge via PR only) —
  until then the Claude Code hook is the only guard, and it covers agents, not people. _Trigger:_
  a second developer joins, or any non-fast-forward push to a shared branch.
- **GitHub Actions** running `make check` per component on every PR, then as a merge blocker.
  _Trigger:_ same as above. **Critical:** the reviewer runs no full clean-copy gate (only
  `test-related`, scoped to the diff), so there is **no automated full-suite check anywhere in the
  loop** — only a developer's manual `/run-full-gate` stands between a merged task and an
  undetected regression in code outside the diff's own reach.
