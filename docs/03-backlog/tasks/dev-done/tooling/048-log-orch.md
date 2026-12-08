# 048 — orchestration log

task: 048 · branch: task/048-homebrew-cask-installs-the-helper-on-install-and-upgrade · security_sensitive: true · risk: high · started: 2026-12-08 09:34 · pr:

## Timeline

| When             | Step | Agent (model, mode)                     | Result                                         | Duration | Log                     | Commit   | Note                                                                                                                                                                                   |
| ---------------- | ---- | --------------------------------------- | ---------------------------------------------- | -------- | ----------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-12-08 09:34 | 0    | orchestrator                            | pre-flight OK                                  | —        | —                       | —        | fresh start; no PR; depends_on none                                                                                                                                                    |
| 2026-12-08 09:34 | 1    | orchestrator                            | status In Progress                             | —        | —                       | —        | worktree task-048                                                                                                                                                                      |
| 2026-12-08 09:44 | 2    | task-implementer (Opus, build, fresh)   | plan                                           | 9m       | 048-log-plan.md         | 4ac18029 | 8 clarifications C1–C8 requested                                                                                                                                                       |
| 2026-12-08 09:48 | 2    | task-reviewer (Opus, plan)              | plan review: FAIL                              | —        | 048-log-rev-r1-plan.md  | 4ac18029 | F1 normal (G1 scope), F2/F3 wording; C1+C2, C5, C6 need human                                                                                                                          |
| 2026-12-08 11:06 | 2    | human                                   | rulings: approve all three                     | —        | 048-log-rev-r1-plan.md  | —        | C1+C2 approved, C5 accepted, C6 accepted                                                                                                                                               |
| 2026-12-08 11:06 | 2    | orchestrator                            | plan review wording applied                    | —        | 048-log-rev-r1-plan.md  | —        | F2, F3 + rulings in task doc §8c, spec A7                                                                                                                                              |
| 2026-12-08 11:10 | 2    | task-implementer (Opus, build, fresh)   | plan                                           | 3m       | 048-log-plan.md         | 99a95157 | plan fix F1 (whole-cask sudo check), N1, N2; previous implementer gone                                                                                                                 |
| 2026-12-08 11:13 | 2    | task-reviewer (Opus, plan)              | plan review: FAIL (fixes stated, build)        | —        | 048-log-rev-r1-plan2.md | c19d78f6 | F4 normal: whole-cask check misses sudo-less root directives (delete/kext/pkgutil/launchctl/rmdir/trash) and variations.* artifacts; F1–F3, N1, N2, rulings OK; workflow edit in scope |
| 2026-12-08 11:29 | 2    | task-implementer (Opus, build, resumed) | green                                          | 16m      | 048-log-imp-r1.md       | 5b0196ba | plan fix F4 (7f2eb4fb) then build                                                                                                                                                      |
| 2026-12-08 11:29 | 4    | orchestrator                            | stale check: continue                          | —        | —                       | 5b0196ba | origin/dev not moved                                                                                                                                                                   |
| 2026-12-08 11:42 | 4    | task-reviewer (Opus, normal)            | FAIL                                           | 12m      | 048-log-rev-r1.md       | f2e93dd0 | F4 verified fixed; F5 G1 misses root actions absent from brew JSON (caveats system_command sudo, top-level Ruby, depends_on cask)                                                      |
| 2026-12-08 11:42 | 4    | task-reviewer (Opus, security)          | FAIL                                           | 6m       | 048-log-rev-r1-sec.md   | f2e93dd0 | F1 zap script executable/args unpinned; depends_on never read (guard bypass)                                                                                                           |
| 2026-12-08 11:42 | 5    | orchestrator                            | status Changes Requested                       | —        | —                       | —        | round 2: full, approach: change                                                                                                                                                        |
| 2026-12-08 11:47 | 2    | orchestrator                            | merge origin/dev (pre-review merge-dev)        | —        | —                       | 094025ee | conflicts: README.md (dev moved Install/Upgrade to docs/user-guide.md, task 047) → took dev's; release-workflow.test.mjs → kept both (376 pass)                                        |
| 2026-12-08 11:47 | 2    | orchestrator                            | status In Progress                             | —        | —                       | —        | round 2                                                                                                                                                                                |
| 2026-12-08 12:09 | 2    | task-implementer (Opus, fix, fresh)     | green                                          | 22m      | 048-log-imp-r2.md       | 321828f4 | approach change: closed list over Ruby source (cask-source-check.rb, Prism) + tightened JSON pins, stated limits K10–K12                                                               |
| 2026-12-08 12:44 | 4    | task-reviewer (Opus, normal)            | PASS (wording applied)                         | 34m      | 048-log-rev-r2.md       | 83cbb267 | r1 F5 and r1-sec F1 fixed; F1 [wording] release.md:88, threat-model.md:100 applied                                                                                                     |
| 2026-12-08 12:44 | 6    | orchestrator                            | status In Review, archived to dev-done/tooling | —        | —                       | —        | lessons: guard-over-derived-form added                                                                                                                                                 |

## Decisions

- 2026-12-08 09:34 — run level: quick — default; human did not say full.
- 2026-12-08 09:34 — risk: high — task doc front matter.
- 2026-12-08 09:34 — plan review: yes (risk high, always) — also estimate 3 ≥ 3.
- 2026-12-08 09:34 — targeted security pass in round 1 — risk high.
- 2026-12-08 09:48 — plan review FAIL: clarifications C1+C2 (lift §3 for install.sh: SUDO_UID uid source + bash -p/env -i hardening), C5 (non-admin accounts lose brew install), C6 (AC 4 narrowed to install) change scope/spec of a security_sensitive task — escalated to human before the fix round. C3, C4, C7, C8 orchestrator-applicable. Notes N1, N2, N3 accepted (go into the plan fix).
- 2026-12-08 11:06 — human rulings on the plan-review escalation: "approve all three". C1+C2: §3 lifted for install.sh (uid from SUDO_UID, 0 refused; bash -p + env -i as uninstall.sh). C5: users without sudo rights can't brew install the cask (zip still works); spec A7 row gains "; the cask needs sudo rights to install". C6: AC 4 narrowed to brew install; no-TTY brew upgrade fails at the old cask's uninstall step and is rolled back (known limit). Recorded in task doc §8c.
- 2026-12-08 11:06 — applied F2 and F3 replacement texts (task doc §2, §4c, §8, AC 4, AC 5, §13; plan K5), D1, D3, D4 and the task-doc parts of D8; follow-on wording for C1/C6 at §2 "install/upgrade still succeeds", §8b allow-list, §13 refusals.
- 2026-12-08 11:06 — plan fix: resume implementer with plan review: fix 048-log-rev-r1-plan.md (normal: F1); notes N1, N2 accepted (go into the plan), N3 accepted (K3 already states it).
- 2026-12-08 11:10 — applied plan D11 to task doc §13 Desktop lines 1 and 3 (wording, follows C1/C7 rulings). Plan fix adds a workflow edit (release.yml AC 3 step) — left for the plan re-check to judge scope.
- 2026-12-08 11:13 — second plan-review FAIL: F4 has a stated fix (exact uninstall/zap directive allow-lists, walk variations.*.artifacts, exact uninstall.sh path, T16 red rows, G1/K9/Siblings text) and needs no decision (no spec, Section 7 or other-task change) → no escalation, no third plan review; implementer resumed with plan review: fix 048-log-rev-r1-plan2.md, then build; round-1 code review checks F4 by id.
- 2026-12-08 11:13 — notes N4 (spec table reformat only), N5 (marker written by unprivileged parent), N6 (§8b allow-list narrower than G1, not false): accept — informational, nothing false.
- 2026-12-08 11:42 — round 2 size full: the findings are guard bypasses (cask-sudo-check G1, security check k), not small.
- 2026-12-08 11:42 — approach: change — first bypass of the G1 guard at code review and the same class as plan-review F1/F4 (allow-list over Homebrew's derived JSON that drops root-capable inputs). The implementer picks safe-by-construction or a closed list plus stated limits; for this security guard a closed list also writes the remaining risk into the task doc and the PR's human-review section.
- 2026-12-08 11:42 — fresh implementer (Opus, fix): same class as earlier findings, and the previous implementer's context passed 150k tokens (235,793).
- 2026-12-08 11:42 — note N7 (one sudo ticket on upgrade, H2 confirms): accept — hand check covers it.
- 2026-12-08 11:42 — note N8 (make security-db fails on crates/it/Cargo.lock with --locked, a dev problem): defer — needs a task (reported at hand-off).
- 2026-12-08 11:42 — note N9 (prettier re-padded spec tables): accept — formatting only.
- 2026-12-08 11:42 — note N10 (valid_uid accepts 4294967294): accept — helper-install.sh unchanged by this task.
- 2026-12-08 11:42 — security notes (same-user swap of install.sh before the sudo step; HOMEBREW_SUDO_THROUGH_SUDO_USER uid): accept — same trust as the app's admin-prompt path / read in source; written to task doc §8 Known limits and go in the PR's human-review section.
- 2026-12-08 11:42 — side effect: the round-1 normal reviewer's `brew uninstall --cask` of its scratch cask auto-removed unrelated formulae on the host (onnx, onnxruntime, protobuf, re2, possibly more); reported to the human. Fix prompts tell agents to set HOMEBREW_NO_AUTOREMOVE=1 for any brew uninstall.
- 2026-12-08 11:47 — README conflict resolved by taking dev's README: 047 moved the Install/Upgrade/Helper text to docs/user-guide.md; the round-2 implementer re-applies 048's D7/D10 text there (task doc §2 Docs line already names user-guide.md if 047 merged first).
- 2026-12-08 12:09 — approach pick (round 2): closed list plus stated limits — G1a cask-source-check.rb (Prism over the rendered cask's Ruby, closed CALLS/HASH_KEYS/INTERPOLATED tables, default branch refuses) before brew loads the cask; G1b cask-sudo-check.mjs pins postflight/uninstall/zap, caveats null, depends_on only macos, all variations. Remaining risk (K10–K12) written to task doc §8 Known limits and goes in the PR's human-review section.
- 2026-12-08 12:09 — applied the implementer's proposed task-doc text: §8 Known limits (two layers + not covered), §8b allow-list, §13 Desktop 1. architecture.md:5 left unchanged (still true for the app path; no architecture change in this task).
- 2026-12-08 12:44 — round 2 PASS with edits: the only blocking finding F1 is [wording]; applied the reviewer's exact replacement text to docs/release.md:88 and threat-model.md:100; claims lines on it are the stated limits the reviewer's probe showed (cleared by 048-log-rev-r2.md probe). pass_sha 83cbb267.
- 2026-12-08 12:44 — note N1 (empty variations passes cask-sudo-check; on a guard): accept — Homebrew always emits OS variations and the source check refuses artifacts in on_*; reason written to task doc §8 Known limits and the PR human-review section.
- 2026-12-08 12:44 — note N2 (install-test T13–T15, AC 2/3/CI half of AC 4 run only in the workflow_dispatch dry run; hand checks H1–H4): accept — CI-only and human checks; listed in the PR for the developer before dev → main.
- 2026-12-08 12:44 — note N3 (#{version()} also passes the interpolation check): accept — same reader call, harmless.

## Related logs

- 048-log-usage.md
- 048-log-plan.md
- 048-log-rev-r1-plan.md
- 048-log-rev-r1-plan2.md
- 048-log-imp-r1.md
- 048-log-rev-r1.md
- 048-log-rev-r1-sec.md
- 048-log-imp-r2.md
- 048-log-rev-r2.md
