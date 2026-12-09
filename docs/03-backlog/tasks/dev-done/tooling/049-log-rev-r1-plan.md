# 049 — review, round 1, plan

verdict: FAIL
mode: plan
pass_sha: 2b4f923742bd694995e9f09493348223e134bfeb

Plan review per `.claude/reviewer-rare.md` → _Plan review_: no build, tests, probes or make targets (run: quick).
Read: task doc, `049-log-plan.md`, `general.md` → _Claims and guards_, `app.md` → _Packaging and release_ / _Layout_,
and the workflow, Makefile, tools.versions, brew-cache.mjs, tag-check.mjs, tap-push.sh lines needed to check rulings.
The R7 `gh api` runtime table was not re-checked (read-only git only).

## Checklist

| #   | Item                          | Result                                                                                                                                                                                                                                             |
| --- | ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Threat model / refusal shapes | pass: G1–G5 each have invariant, threat line, closed list, refusing default with exact message; parsed YAML, no regex over source                                                                                                                  |
| 2   | Kinds                         | pass: trigger classes (4), IF_EVENTS (5), PINS (8), ci-tools jobs (2) / line kinds (3), tag-check events (3); unlisted → refused. brew-cache class is by ref, so `schedule` on main → `trusted` (no change needed; checked brew-cache.mjs:147-152) |
| 3   | Locks                         | N/A — no lock; `release-${ref}` group has cancel-in-progress false (note N2)                                                                                                                                                                       |
| 4   | AC → test rows                | pass with note N1 (AC 1 warm is post-merge only)                                                                                                                                                                                                   |
| 5   | Known limits                  | FAIL: F1 (cold > 60 min unmeasurable), F2 (tap checkout v7 unexercised), F6 (dev → main PR always cold)                                                                                                                                            |
| 6   | Siblings                      | FAIL: F2 — the one token-persisting checkout (tap, TAP_TOKEN, `git -C tap push`) is not a sibling row                                                                                                                                              |
| 7   | Doc fixes                     | FAIL (wording): F3, F4, F5; self-review item 7 marked pass but missed app.md:42, app.md:45, tools.versions:1-2                                                                                                                                     |
| 8   | Outbound order                | N/A — no external write added; publish/tap stay tag-only (G2)                                                                                                                                                                                      |
| 9   | Stale text                    | pass                                                                                                                                                                                                                                               |

## Rulings

| R                                             | Sound vs task doc?                                                                                                                                                                                                                                                                                                                                         | Human decision?                                                                              |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| R1 push-main runs dry-cask + dry-install-test | Sound: §2.6 lets the implementer keep step 2 optional; the dry jobs are event-independent (no `github.*` use beyond `if`), contents: read, no token; "builds and install-tests both architectures before a tag publishes" holds procedurally (as today). Changes 034.05's "push-main builds only" design; a failure now shows only after the merge to main | No; orchestrator confirm. Human sees it in the security_sensitive PR                         |
| R2 schedule Mon+Thu on release.yml            | Sound: schedule runs on main, `trusted` class, same keg/Rust keys as push-main; G2/G5 refuse reach and non-main. Deviates from §2.5 "weekly" → task-doc wording (F3). Cost: two full two-arch builds a week (free only if Actions minutes are not billed)                                                                                                  | No, unless the repo's macOS minutes are billed                                               |
| R3 ci-tools.mjs from tools.versions           | Sound, by construction; task doc wording (F3)                                                                                                                                                                                                                                                                                                              | No                                                                                           |
| R4 host-tools-ci split                        | Sound; `make check` needs no bacon (Makefile:111 only `dev`); llvm-tools via rust-toolchain.toml                                                                                                                                                                                                                                                           | No                                                                                           |
| R5 APP deep-equal constant                    | Sound; mirrors task 047's COVERAGE                                                                                                                                                                                                                                                                                                                         | No                                                                                           |
| R6 timeout 60, re-derive from measured cold   | Not sound as written: F1                                                                                                                                                                                                                                                                                                                                   | Yes if cold > 46 min (target missed; §3 says sharding follow-up)                             |
| R7 checkout v7.0.1                            | Runtime table plausible (not re-checked); tap-job credential path unverified: F2                                                                                                                                                                                                                                                                           | No                                                                                           |
| R8 PINS                                       | Sound, closes "any 40-hex" gap                                                                                                                                                                                                                                                                                                                             | No                                                                                           |
| R9 evidence                                   | Adequate for cold `app`/`coverage` and Node 20 in check + dispatched dry run. Gaps: AC 1 warm only post-merge (N1); push-main DRY_IF path, the schedule path and the tap job are first exercised on main / a tag (F2, F6); (a) is redundant with the PR's own check run, which is also cold (dev holds no app/coverage cache)                              | Human for the outward dispatches (orchestrator); acceptance of post-merge AC 1 warm evidence |

## Findings

### F1 — R6 cannot measure a cold run longer than the 60-min timeout (plan R6, Step 9, Test table "§8 timeout headroom")

- The measuring run itself has `timeout-minutes: 60` (held by APP / COVERAGE deep-equal). If cold > 60 the job is cancelled, no cold time exists, and "⌈cold × 1.3⌉" can't be computed; if 46 < cold ≤ 60 the rule needs a second run at the new timeout that the plan doesn't list.
- Fixed: R6 states the branch: a job cancelled at 60 → raise the timeout (workflow + APP/COVERAGE + the G3 "timeout" row) to a stated measuring value (e.g. 120), re-dispatch, measure, then set ⌈1.3 × cold⌉; cold > 46 → the 60-min target is missed, reported to the orchestrator for the §3 sharding follow-up (human).
- Class: evidence step with no outcome for one of its results.

| shape                                   | result                          |
| --------------------------------------- | ------------------------------- |
| cold ≤ 46                               | covered                         |
| 46 < cold ≤ 60                          | raise listed, re-run not listed |
| cold > 60 (cancelled)                   | no outcome                      |
| app cold, coverage cancelled            | no outcome                      |
| run cancelled by concurrency (new push) | not listed                      |

### F2 — checkout v4.4.0 → v7.0.1 in the `tap` job is unverified and first runs on the v0.1.5 tag (R7, Siblings, Known limits)

- release.yml:266-270 checks out `ofsazib/homebrew-tap` with `token: ${{ secrets.TAP_TOKEN }}` and default persist-credentials; `scripts/release/tap-push.sh:27` pushes with `git -C "$tap" …`. It is the only checkout whose persisted credential is used. R7 only reasons about v7's changes; v5 (node24) and v6 (persisted credentials moved out of `.git/config`) are not reviewed. No dry run reaches `tap`, so a break shows up as a half-published release (GitHub release out, cask not updated) on the very release this task unblocks.
- Fixed: a Siblings row for the tap checkout, R7 extended with the v5/v6/v7 release notes read and why `git -C tap push` still authenticates, and a Known limit: "the tap job's checkout v7.0.1 + `tap-push.sh` push is first exercised on the next `v*` tag; no dry run reaches it" (plus the same line in the PR's human-review notes).
- Class: a changed pin on a step that no pre-merge run exercises.

| shape                                        | result                            |
| -------------------------------------------- | --------------------------------- |
| tap: checkout of homebrew-tap with TAP_TOKEN | not listed                        |
| tap: own-repo checkout, persist false        | equivalent exercised by dry-*     |
| publish / install-test / cask checkouts      | equivalent exercised by dry-*     |
| push-main DRY_IF `if`                        | lint-only until main (F6)         |
| verify `--event schedule`                    | TG tests; first live on main (F6) |

### F3 — [wording] task doc names the Makefile as the pin source and asks for a "weekly" run

`docs/03-backlog/tasks/tooling/049-faster-ci-checks-and-release-pipeline.md` (orchestrator edits; implementer may not):

- §2.1: `at the exact versions the Makefile pins` → `at the exact versions \`tools.versions\` pins (included by the Makefile)`
- §2.1: `the versions have one source (the Makefile), checked by a test.` → `the versions have one source (\`tools.versions\`, which the Makefile includes), checked by a test.`
- §6 AC 2: `the tool versions it installs equal the Makefile pins` → `the tool versions it installs equal the \`tools.versions\` pins`
- §2.5: `a weekly scheduled run that restores them` → `a scheduled run (at least weekly; task 049: Monday and Thursday, so no cache goes 7 days unused) that restores them`
- §13: `Test: check.yml tool versions == Makefile pins.` → `Test: check.yml tool versions == \`tools.versions\` pins.`
- Plan Doc fixes row "task doc §2.1 … not edited" → point to these rows.

### F4 — [wording] Doc fixes miss three sites that list the readers of tools.versions / the scripts

- `docs/01-technical-specs/07-coding-standards/app.md:42`: `check-tools.sh, check-workers.sh,` → `check-tools.sh, ci-tools.mjs (the CI tool list from tools.versions, task 049), check-workers.sh,`
- `app.md:45`: `pinned host-tool versions, read by the Makefile and scripts/check-tools.sh` → `pinned host-tool versions, read by the Makefile, scripts/check-tools.sh and scripts/ci-tools.mjs (task 049)`
- `tools.versions:1-2`: `Read by the Makefile (\`include\`) and by`/`scripts/check-tools.sh (\`source\`): KEY=VALUE lines, valid in both make and bash.`→`Read by the Makefile (\`include\`), by`/`scripts/check-tools.sh (\`source\`) and by scripts/ci-tools.mjs (task 049): KEY=VALUE lines, valid in make and bash; ci-tools.mjs refuses any other line.`

### F5 — [wording] Doc-fix texts claim the schedule prevents eviction (open claim, broken by Known limits 2–4)

- Plan row docs/release.md:8-9 new text: `so those caches are not evicted between releases.` → `so they don't go 7 days unused between releases (they can still be evicted above GitHub's 10 GB total, and a new runner image is a keg miss: Known limits).`
- Plan row app.md:196 new text: `a Monday/Thursday schedule keeps them from eviction (task 049)` → `a Monday/Thursday schedule restores them so they don't go 7 days unused (task 049; the 10 GB limit and a new runner image still miss, docs/release.md)`
- Plan row docs/release.md:157-158 new text: `so 7 days unused does not happen between releases.` → `so they don't go 7 days unused while the schedule is active (GitHub disables it after 60 days without repository activity).`

### F6 — [wording] Known limits omit the always-cold dev → main PR and the main-only paths

Add to the plan's _Known limits_ (and R9):

- `9. A PR restores only its base branch's and main's scope; check.yml never runs on main, so the dev → main release PR's \`app\` and \`coverage\` always run cold (as the 60-min limit, R6, assumes). Warm runs are PRs into dev.`
- `10. The push-main reach (DRY_IF), the schedule trigger and \`verify --event schedule\` run live only after this change reaches main (lint and TG tests before); the first main run and the first scheduled run (\`gh run list --workflow release.yml --event schedule\`) are checked by the developer then.`

## Non-blocking notes

- N1 accept (orchestrator/human): AC 1 warm is post-merge only (save-if dev; no pre-merge warm source exists); record as a PR comment after the first PR into dev, as R9 says.
- N2 accept: `release-${ref}` concurrency, cancel-in-progress false: a scheduled run that queues behind a running main run replaces an older pending main run (GitHub keeps one pending); rare, and step 4 waits for a green main run.
- N3 accept: R9 (a) dispatch duplicates the PR's own (cold) check run; the PR run alone suffices for the cold times and Node 20 annotations of check.yml, one outward action fewer.

## Commands run

| command                                                                      | exit |
| ---------------------------------------------------------------------------- | ---- |
| git fetch origin; git rev-parse HEAD                                         | 0    |
| git diff --stat origin/dev...HEAD                                            | 0    |
| git grep (docs sites: host-tools, check.yml, weekly, tools.versions readers) | 0    |
