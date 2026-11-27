# 025 — orchestration log

task: 025 · branch: task/025-per-profile-split-tunnel-and-extra-routes-through-the-apps-own-vpnc-script-wrapper · security_sensitive: true · started: 2026-11-27 10:06 · pr: https://github.com/ofsazib/openconnect-ui/pull/33

## Timeline

| When             | Step | Agent (model, mode)                   | Result                         | Duration | Log             | Commit  | Note                                     |
| ---------------- | ---- | ------------------------------------- | ------------------------------ | -------- | --------------- | ------- | ---------------------------------------- |
| 2026-11-27 10:06 | 0    | orchestrator                          | pre-flight OK                  |          |                 |         | dep 020 Merged to dev; no open PR/branch |
| 2026-11-27 10:06 | 1    | orchestrator                          | branch cut, status In Progress |          |                 |         | from origin/dev bfa19df; linked worktree |
| 2026-11-27 10:06 | 2    | orchestrator                          | pre-review: continue           |          |                 |         | origin/dev not moved                     |
| 2026-11-27 10:18 | 2    | task-implementer (Opus, build, fresh) | plan                           | 11m      | 025-log-plan.md | 659515f | plan review: yes                         |

| 2026-11-27 10:22 | 2 | task-reviewer (Opus, plan) | plan review: FAIL | 4m | 025-log-rev-r1-plan.md | | normal F1 (D9 printenv under set -e), F2 (only-mode IPv6 leak), F3 (hidden include rows in server mode); wording F4, F5 |
| 2026-11-27 10:23 | 2 | orchestrator | plan review wording applied | | 025-log-plan.md, task doc | | F4, F5 + implementer's accepted task-doc fixes (child env, reserved list, Known limits 4–14) |
| 2026-11-27 10:24 | 2 | task-implementer (Opus, build, resumed) | plan | 1m | 025-log-plan.md | c7a4e9f | plan review fix: F1, F2, F3 |
| 2026-11-27 10:26 | 2 | task-reviewer (Opus, plan, resumed) | plan review: PASS (with edits) | 1m | 025-log-rev-r1-plan2.md | | F1–F5 closed; wording F6 (T30a order) applied by orchestrator |
| 2026-11-27 12:19 | 3 | task-implementer (Opus, build, resumed) | green (known KF-003, KF-004; perf flake rerun green) | 1h 53m | 025-log-imp-r1.md | c7381b2 | |
| 2026-11-27 12:19 | 4 | orchestrator | pre-review: continue | | | | origin/dev not moved; security pass triggered (root script, guard changes) |
| 2026-11-27 12:29 | 4 | task-reviewer (Opus, normal) | PASS | 10m | 025-log-rev-r1.md | | D9 else branch confirmed by probe |
| 2026-11-27 12:29 | 4 | task-reviewer (Opus, security) | FAIL (wording only) | 8m | 025-log-rev-r1-sec.md | | F1 [wording] wrapper header overstates OCUI_* unset |
| 2026-11-27 12:31 | 5 | orchestrator | PASS with edits | | packaging/vpnc-wrapper.sh | | sec F1 replacement applied; claims-scan flags no line of it; sh -n ok |
| 2026-11-27 12:31 | 6 | orchestrator | status In Review, archived, PR opened | | | 6fd105b | https://github.com/ofsazib/openconnect-ui/pull/33 |
| 2026-11-27 12:30 | 6b | orchestrator | pre-mr: merge-as-is | | | | origin/dev not moved |
| 2026-11-27 12:30 | 6b | orchestrator | status Merged to dev, register FR-NET-001 Implemented, auto-merged | | | | gh pr merge --match-head-commit |

## Decisions

- 2026-11-27 10:06 — run level: quick — human did not say full
- 2026-11-27 10:06 — plan review trigger: estimate 5 ≥ 3 fired (also a selection/classification rule: CIDR refusal classes) — plan review: yes
- 2026-11-27 10:23 — claims-scan lines in the task doc's new §2/§8/§8b text are the reviewer's verbatim F4 replacements (cleared by 025-log-rev-r1-plan.md F4); Prettier reformatted 025-log-plan.md tables (whitespace only)
- 2026-11-27 10:26 — plan re-check note (D9 refuse branch for printenv status ∉ {0,1} checked by reading only) — accept: untestable via fixed /usr/bin/printenv path; code review reads that else branch
- 2026-11-27 12:31 — round 1 verdict: normal PASS + security FAIL with only a [wording] finding → PASS with edits; pass_sha = HEAD after the wording commit
- 2026-11-27 12:31 — note (sec, guard) `$0` allows `..` — accept: only the VPNC_WRAPPER constant sets it; Known limit 15, PR human-review section
- 2026-11-27 12:31 — note (sec, guard) install checks only last component for symlink — accept: admin's own checkout; Known limit 16, PR human-review section
- 2026-11-27 12:31 — note (sec, guard) wrapper lowercase internal names exported if in env — accept: Helper clears env; Known limit 17, PR human-review section
- 2026-11-27 12:31 — note (normal, guard) AC7 not-root-owned via shared pin rule — accept: planting needs root; Known limit 18, PR human-review section
- 2026-11-27 12:31 — note (normal) Settings dirty flag after only→server toggle with added row — accept: UX only, clean after Save
- 2026-11-27 12:31 — note (normal) RoutingInput Debug prints raw mode string — accept: matches auth/protocol, never prints a network
- 2026-11-27 12:31 — note (both) scripts/app-related.mjs may not select vpnc_wrapper tests for a wrapper-only diff — defer: needs a task
- 2026-11-27 12:31 — note (sec) make security fails on checkouts with task/016 fetched — defer: KF-004 (tracked in known-failures.md)
- 2026-11-27 12:31 — note (normal) AC8 and Known limit 6 need a real gateway — defer: human QA (016)

## Related logs

- 025-log-rev-r1-plan.md
- 025-log-rev-r1-plan2.md
- 025-log-imp-r1.md
- 025-log-rev-r1.md
- 025-log-rev-r1-sec.md
- 025-log-plan.md
- 025-log-usage.md
