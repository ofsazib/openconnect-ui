# 020 — orchestration log

task: 020 · branch: task/020-single-sign-on-through-the-default-browser-anyconnect · security_sensitive: true · started: 2026-11-27 01:18 · pr: https://github.com/ofsazib/openconnect-ui/pull/32

## Timeline

| When             | Step | Agent (model, mode) | Result                         | Duration | Log | Commit | Note                                           |
| ---------------- | ---- | ------------------- | ------------------------------ | -------- | --- | ------ | ---------------------------------------------- |
| 2026-11-27 01:18 | 0    | orchestrator        | pre-flight OK                  |          |     |        | deps 012, 013 Merged to dev; no open PR/branch |
| 2026-11-27 01:18 | 1    | orchestrator        | branch cut, status In Progress |          |     |        | from origin/dev 3b2f30d; linked worktree       |
| 2026-11-27 01:18 | 2 | orchestrator | pre-review: continue | | | | warning: stale branch (19 commits behind origin/dev); no paths that matter |
| 2026-11-27 01:29 | 2 | task-implementer (Opus, build, fresh) | plan | 10m | 020-log-plan.md | b7581e5 | plan review: yes |
| 2026-11-27 01:33 | 2 | task-reviewer (Opus, plan) | plan review: FAIL | 4m | 020-log-rev-r1-plan.md | | normal F1 (Quit during sign-in), F2 (T27 no-launch assert), F5 (Sso fallback routing); wording F3, F4, F6, F7 |
| 2026-11-27 01:34 | 2 | orchestrator | plan review wording applied | | 020-log-plan.md | | F3, F4, F6, F7 |
| 2026-11-27 01:37 | 2 | task-implementer (Opus, build, resumed) | plan | 3m | 020-log-plan.md | 6819df9 | plan review fix: F1, F2, F5 |
| 2026-11-27 01:39 | 2 | task-reviewer (Opus, plan, resumed) | plan review: PASS | 2m | 020-log-rev-r1-plan2.md | | findings 1–7 closed |
| 2026-11-27 01:39 | 2 | orchestrator | pre-review: continue | | | | warning: stale branch (19 commits behind) |
| 2026-11-27 02:13 | 3 | task-implementer (Opus, build, resumed) | partial (origin/dev moved) | 33m | 020-log-imp-r1.md | 1f07ba3 | 019 merged on dev; D14 out of date; make security exit 2 (gitleaks flags a commit on another task's branch) |
| 2026-11-27 02:15 | 3 | orchestrator | merge origin/dev: 16 conflicted files, aborted | | | | conflicts are 019 TOTP vs 020 SSO code; resolution needs code → implementer |
| 2026-11-27 04:23 | 2 | orchestrator | pre-review: merge-dev | | | | merge delegated to the fresh implementer (conflicts need code) |
| 2026-11-27 09:18 | 3 | task-implementer (Opus, build, fresh) | partial → green (known KF-004) | 4h54m | 020-log-imp-r1.md | eb1536d | merge 2b7f4c1; 019 TOTP for SSO (D14 revised, D15); only red check is make security gitleaks (commits) = KF-004 |
| 2026-11-27 09:18 | 4 | orchestrator | pre-review: continue | | | | origin/dev not moved |
| 2026-11-27 09:53 | 4 | task-reviewer (Opus, normal) | FAIL | 35m | 020-log-rev-r1.md | | F1 no-pin trust-then-sign-in untested (test-only); F2 [process] plan test names |
| 2026-11-27 09:55 | 4 | task-reviewer (Opus, security) | FAIL | 36m | 020-log-rev-r1-sec.md | | F1 threat model not updated: gateway-chosen URL via /usr/bin/open; 127.0.0.1:29786 listener |
| 2026-11-27 09:58 | 5 | orchestrator | process fix applied; status Changes Requested | | 020-log-proc-r1.md | | round 2: small |
| 2026-11-27 09:59 | 2 | orchestrator | round 2 status In Progress; pre-review: continue | | | | |
| 2026-11-27 10:01 | 3 | task-implementer (Opus, fix small, resumed) | partial → green (known KF-004) | 3m | 020-log-imp-r2.md | 6ec9500 | T35b added; threat-model accepted risks; pre-review: continue |
| 2026-11-27 10:03 | 4 | task-reviewer (Opus, scoped, resumed) | FAIL (process only) | 2m | 020-log-rev-r2.md | | F1 [process] two wrong rows in 020-log-proc-r1.md; 50 Agent SSO tests run, pass |
| 2026-11-27 10:05 | 5 | orchestrator | PASS with edits (process) | | 020-log-proc-r2.md | | pass_sha c7c233e; task-doc fixes applied |
| 2026-11-27 10:06 | 6 | orchestrator | status In Review; archived to dev-done | | | | |
| 2026-11-27 10:08 | 6 | orchestrator | PR opened | | | | https://github.com/ofsazib/openconnect-ui/pull/32 |
| 2026-11-27 10:08 | 6b | orchestrator | pre-mr: merge-as-is; status Merged to dev; auto-merged | | | | register FR-AUTH-002 Implemented (NFR-PLAT-002 waits on 031) |

## Decisions

- 2026-11-27 01:18 — run level: quick — the launch message did not say `full`.
- 2026-11-27 01:18 — plan review: triggered — `estimate` = 5 (≥ 3).
- 2026-11-27 01:18 — round-1 security pass: yes — the task stores/handles a secret (Session cookie) and changes the Profile schema; `security_sensitive: true`.
- 2026-11-27 01:34 — plan review notes accepted (reviewer: accept): `profile::Auth` name clash (use full paths or rename); Helper cookie Connect user agent differs from the `--authenticate` run's (QA to watch); external-browser listener unverified (QA to test).
- 2026-11-27 01:39 — plan re-check note (Quit window between spawn and KillCell register; a wait/guard): not accepted silently — the build brief asks the implementer to close it by passing the KillCell into `launch` (register under its lock, refuse to spawn once closed); if left open, it goes in the task doc's Known limits and the PR human-review section.
- 2026-11-27 01:39 — plan re-check note (refused route reuses `Failed` / `Helper not running` text): accept — unreachable from a parsed Profile.
- 2026-11-27 01:39 — plan re-check note (022 connect-on-launch must route SSO Profiles so no browser opens without a click): defer to 022 — no 022 doc exists yet: needs a task (hand-off).
- 2026-11-27 01:39 — build implementer: resumed (plan review passed), though its context is ~237k — the plan-review rule resumes the same implementer.
- 2026-11-27 02:15 — origin/dev merge handed to a fresh Opus implementer (build, round 1): the conflicts need production-code resolution and 019's TOTP rows/secret must now be handled for SSO (§2, AC8; plan D14 stale); fresh because the build implementer's context is ~532k (> 150k).
- 2026-11-27 02:15 — `make security` exit 2: `gitleaks git .` scans every ref (`--all`), and flags `tests/it/ocserv/it-user.env` in a4466e6, which is only on `task/016-…`, not in this branch. Not this task's defect; for the human (hand-off).
- 2026-11-27 02:14 — usage hold until 2026-11-27 03:52 (plan usage limit; gate blocked the merge implementer spawn); waiting with wait-for-reset.mjs, then continue at step 3 (fresh implementer: merge origin/dev + 019 TOTP for SSO).
- 2026-11-27 09:18 — build treated as green: its only red check is `make security` → gitleaks (commits) on a4466e6 (task/016 only), listed as KF-004 in known-failures.md on dev; AGENT-RULES → _Known failures_ records it as `known (KF-004)`. Gitleaks over this branch's history is clean.
- 2026-11-27 09:58 — round 2 size: small — 2 blocking non-process findings (normal F1 is test-only: the code path exists, only the permanent test is missing; security F1 is docs: threat model + Known limits); no route/table/contract change, nothing on concurrency, locks or a guard. Resume the same implementer; scoped re-review.
- 2026-11-27 09:58 — security F1 (needs control-or-accept): orchestrator picks **accept, documented** — the SSO sign-in runs only after the Server fingerprint pin (013) is set, so only a gateway the user already trusts chooses the URL `open` gets; the 29786 listener's squatting blocks sign-in but cannot take the token. A pinned https-only `--external-browser` wrapper is a new privileged-path binary (more than V1 needs). Both go in threat-model.md (_Entry points_ + _Accepted risks_), the task doc §8 Known limits and the PR's human-review section; the human may overturn it in the post-merge security review.
- 2026-11-27 09:58 — normal F2 [process] closed by the orchestrator in 020-log-proc-r1.md (item 5: missing Build notes rows).
- 2026-11-27 09:58 — note (KillCell lock held across fork/exec; a lock): accept — bounded by one spawn; reason goes in the task doc's Known limits and the PR human-review section.
- 2026-11-27 09:58 — note (`ConnectBuilt` posted before the post-cookie cancel check): accept — trust model doesn't use it for flow state.
- 2026-11-27 09:58 — note (redundant `register` after `spawn_with`): accept — harmless; the fix round may drop it.
- 2026-11-27 09:58 — note (022 connect-at-launch must not start a browser without a click): defer to 022 — needs a task (no doc yet).
- 2026-11-27 09:58 — sec notes (`* ? ! { } ~ #` pass the cookie rule; `check_pinned_path` parent from path text): accept — cookie never reaches a shell (D6); production path is fixed, absolute, no `..`. Both go in the task doc's Known limits (a guard).
- 2026-11-27 09:58 — the security reviewer's Agent test runs were refused by the permission system; the round-2 scoped review is asked to run the Agent SSO tests.
- 2026-11-27 10:05 — round 2: PASS with edits — the only blocking finding is `process` (item 5); closed in 020-log-proc-r2.md; no command run beyond read-only checks and the claims list (cleared). Treated as the scoped PASS that closes the small round; pass_sha c7c233e.
- 2026-11-27 10:05 — round 2 notes: wording (Known limit 17 "may end") applied in the task doc; accept, flagged — "cannot take the token" with the port held on all addresses is unverified: written as unverified in Known limit 17 and the PR human-review section, QA §11.
- 2026-11-27 10:05 — task-doc fixes applied (orchestrator-owned doc): plan _Doc fixes_ rows for §2, §6 AC1/AC5, §8b Guard 2, §9b (019 merged), §8 Forget path, Known limits 4–19 (17 with the threat model's wording; 18–19 from the accepted lock/guard notes).

## Related logs

- [020-log-plan.md](020-log-plan.md)
- [020-log-rev-r1-plan.md](020-log-rev-r1-plan.md)
- [020-log-rev-r1-plan2.md](020-log-rev-r1-plan2.md)
- [020-log-imp-r1.md](020-log-imp-r1.md)
- [020-log-rev-r1.md](020-log-rev-r1.md)
- [020-log-rev-r1-sec.md](020-log-rev-r1-sec.md)
- [020-log-proc-r1.md](020-log-proc-r1.md)
- [020-log-imp-r2.md](020-log-imp-r2.md)
- [020-log-rev-r2.md](020-log-rev-r2.md)
- [020-log-proc-r2.md](020-log-proc-r2.md)
- [020-log-usage.md](020-log-usage.md)
