# 014 — orchestration log

task: 014 · branch: task/014-suspend-on-sleep-resume-on-wake-and-react-to-network-changes · security_sensitive: true · started: 2026-11-26 18:35 · pr: https://github.com/ofsazib/openconnect-ui/pull/26

## Timeline

| When             | Step | Agent (model, mode)                         | Result                                               | Duration | Log                     | Commit  | Note                                                                                                                                                                                 |
| ---------------- | ---- | ------------------------------------------- | ---------------------------------------------------- | -------- | ----------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 2026-11-26 18:35 | 0    | orchestrator                                | pre-flight PASS                                      |          |                         |         | doc Ready on origin/dev; 010 Merged to dev; no PR                                                                                                                                    |
| 2026-11-26 18:35 | 1    | orchestrator                                | branch cut, `In Progress`                            |          |                         |         | parallel worktree task-014                                                                                                                                                           |
| 2026-11-26 18:46 | 2    | task-implementer (Opus, build, fresh)       | plan                                                 | 10m 52s  | 014-log-plan.md         | 8c87417 | plan review: yes; D1–D6 for review                                                                                                                                                   |
| 2026-11-26 18:52 | 2    | task-reviewer (Opus, plan)                  | plan review: FAIL                                    | 4m 17s   | 014-log-rev-r1-plan.md  |         | F1 late Suspended after Wake; F2 G3 deny-list / Debounce kinds; F3, F4 wording applied                                                                                               |
| 2026-11-26 18:56 | 2    | task-implementer (Opus, build, resumed)     | plan                                                 | 3m 50s   | 014-log-plan.md         | 84bb2bd | plan fix F1, F2 + notes a–d                                                                                                                                                          |
| 2026-11-26 18:58 | 2    | task-reviewer (Opus, plan, resumed)         | plan review: FAIL (fixes stated, build)              | 2m 07s   | 014-log-rev-r1-plan2.md |         | G1 late Suspended undoes Cancel; G2 power test can't be forbid(unsafe); G3 wording applied                                                                                           |
| 2026-11-26 21:37 | 2    | task-implementer (Opus, build, resumed)     | green                                                | 157m 52s | 014-log-imp-r1.md       | 69af9c3 | plan fix 2 (G1, G2) 096fe86; one concurrency test failed once in a parallel run (`disconnect_while_connect_pending`), left to the reviewer                                           |
| 2026-11-26 22:58 | 4    | orchestrator                                | merge origin/dev                                     |          |                         | 200fbfe | `--pre-review` merge-dev; task 033 merged in; Cargo.toml objc2 features conflict unioned                                                                                             |
| 2026-11-26 22:58 | 4    | orchestrator                                | merge origin/dev                                     |          |                         | 89ed02b | dev moved again (task 012); controller.rs, ui_model/mod.rs conflicts resolved; merged tree fails `cargo check` (Suspended not covered in 012's password_prompt and attempt_on_state) |
| 2026-11-26 23:07 | 4    | task-implementer (Opus, build, fresh)       | green                                                | 8m 51s   | 014-log-imp-r1.md       | 789e27d | post-merge fix: Suspended in 012's prompt/attempt tracking; begin_prompt_connect allowed from Suspended                                                                              |
| 2026-11-26 23:17 | 4    | task-reviewer (Opus, normal)                | FAIL                                                 | 8m 40s   | 014-log-rev-r1.md       |         | F1 wake-run give-up hidden by `Paused for sleep` (needs permanent test); G1, G2 fixed                                                                                                |
| 2026-11-26 23:17 | 4    | task-reviewer (Opus, security)              | FAIL (wording only)                                  | 5m 38s   | 014-log-rev-r1-sec.md   |         | F1 [wording] `TunnelError::Busy` doc; no bypass                                                                                                                                      |
| 2026-11-26 23:18 | 4    | openconnect-ui-domain (Opus, clarify)       | (a) GaveUp wins over Tunnel Suspended                | 0m 40s   |                         |         | spec §F5 "notify", FR-RECON-004                                                                                                                                                      |
| 2026-11-26 23:18 | 5    | orchestrator                                | `Changes Requested`                                  |          |                         |         | round 1 FAIL: F1 (normal)                                                                                                                                                            |
| 2026-11-26 23:18 | 2    | orchestrator                                | `In Progress`                                        |          |                         |         | round 2 (small)                                                                                                                                                                      |
| 2026-11-26 23:21 | 2    | task-implementer (Opus, fix small, resumed) | green                                                | 3m 11s   | 014-log-imp-r2.md       | 689ab4d | F1: GaveUp wins over Tunnel Suspended                                                                                                                                                |
| 2026-11-26 23:23 | 4    | task-reviewer (Opus, scoped, resumed)       | PASS (scoped)                                        | 1m 43s   | 014-log-rev-r2.md       | 689ab4d | closes the small round 2 → step 6                                                                                                                                                    |
| 2026-11-26 23:24 | 6    | orchestrator                                | `In Review`, archived to dev-done                    |          |                         |         | pass_sha 55e1029 (code 689ab4d); HEAD diff since is docs only                                                                                                                        |
| 2026-11-26 23:24 | 6    | orchestrator                                | PR opened                                            |          |                         |         | https://github.com/ofsazib/openconnect-ui/pull/26                                                                                                                                    |
| 2026-11-26 23:24 | 6b   | orchestrator                                | `--pre-mr` merge-as-is; `Merged to dev`, auto-merged |          |                         |         | register FR-RECON-003 Implemented; process-metrics row                                                                                                                               |

## Decisions

- 2026-11-26 18:35 — run level: quick — the launch message did not say `full`.
- 2026-11-26 18:35 — plan review: triggered — `estimate: 5` (≥ 3); the doc also names a concurrency case (bounded worker wait on will-sleep).
- 2026-11-26 18:35 — round-1 security pass: yes — security_sensitive; two new privileged Helper commands (a guard change).
- 2026-11-26 18:52 — plan review FAIL (1st): applied F3, F4 [wording] as written (task doc §2, §4c, §8b, adr_refs; architecture.md:23/26/65; plan R1/R3/R6b/line 175). Implementer resumed with `plan review: fix 014-log-rev-r1-plan.md (normal: F1, F2)`.
- 2026-11-26 18:52 — D1–D6 accepted by the plan reviewer (D4 with conditions). Plan doc fixes R3/R4 to the task doc (§2 policy bullet, §8 known limits) wait for the plan re-check, since F1/F2 may change them.
- 2026-11-26 18:52 — note (accept): NSWorkspace will-sleep can't delay sleep, so the clean pre-sleep disconnect is best effort; ADR 0007 gives a revisit trigger. Goes in Known limits and the PR's human-review section.
- 2026-11-26 18:52 — note (accept, guard): `tests/power_observer.rs` keeps `#![forbid(unsafe_code)]`; the plan must say how it posts notifications without `unsafe`. Sent with the fix.
- 2026-11-26 18:52 — note (defer to this task's build): `NetworkChanged`/`NetworkBack` must not reset a run past `CookieRejected` back to `CookieFirst`. Sent with the fix.
- 2026-11-26 18:52 — note (accept): SIGINT logoff after a started SIGHUP detach is unverified; add to Known limit 4.
- 2026-11-26 18:58 — plan review FAIL (2nd): G1 and G2 each give a stated fix and need no decision (G2 stays inside ADR 0007's accepted `platform/power.rs` scope), so no escalation and no third plan review. Applied G3 [wording] (R4b 4–12 → 4–13). Implementer resumed with `plan review: fix 014-log-rev-r1-plan2.md, then build`; round-1 code review checks G1, G2 by id.
- 2026-11-26 18:58 — note (accept): `Instant`/tokio time don't advance during macOS sleep; the budget uses wall time so sleep can't cause a give-up. A `netwatch` comment at build time; sent with the fix.
- 2026-11-26 21:37 — applied task-doc fixes R3, R4, R4b (Known limits 4–13) from the plan, as listed in 014-log-imp-r1.md.
- 2026-11-26 22:58 — the session was interrupted by host sleep; the round-1 implementer's transcript is gone, so a fresh Opus implementer fixes the post-merge compile errors (step 4: a failing run after the merge goes back to the build implementer, fresh on Opus when it is gone). Its green replaces the Final runs spawn.
- 2026-11-26 23:17 — applied security F1 [wording] (`ipc/tunnel.rs` `Busy` doc) and normal N4 [wording] (KL7 `en` + 1 to 3 digits, task doc and plan) as written.
- 2026-11-26 23:17 — normal F1 asks a domain question (task §2 "Paused for sleep" vs FR-RECON-004 "notify"); openconnect-ui-domain spawned in clarify mode before the fix round.
- 2026-11-26 23:17 — note N1 (helper e2e `BrokenPipe` flakes in `disconnect_while_connect_pending`, `other_uid_*`; predate 014): defer — needs a task (helper test-harness: accept EPIPE on write and still read the reply).
- 2026-11-26 23:17 — note N2 (no Disconnect in the menu while Tunnel `Suspended`; Quit exits without asking; relaunch resumes without checking `at`'s age): defer — needs a task (menu actions in `Suspended`). Touches the cookie lifetime, so also added to the PR's human-review section.
- 2026-11-26 23:17 — note N3 (plan Test table keeps pre-rename names; the impl log maps them, reviewer verified): accept — the plan is append-only evidence, the mapping is recorded.
- 2026-11-26 23:17 — security note N1 (`Deadline(Hup)`/`Deadline(Int)` interchangeable in the Tunnel machine; the actor holds one timer so it can't fire stale): accept — a teardown-timer note, so recorded in task doc §8 Known limits and the PR's human-review section.
- 2026-11-26 23:17 — security note N2 (a `Suspend` joining an already-reaped child reports `Suspended{Hangup}`, the run's failure reason is lost): accept — covered by KL2 / 008 KL1.
- 2026-11-26 23:18 — applied the domain's amended task-doc text (§2, §4c, §6 AC, §8 edge case, §9b, §13 test row) for F1.
- 2026-11-26 23:18 — round 2 size: small — one blocking finding (F1, a status-precedence bug in `icon_and_status`, needs a permanent test), no new route/contract, not concurrency/locks/guard. The round-1 build implementer's session is gone; resume the post-merge implementer (it holds ui_model and the prompt code). Closed by a scoped review of F1.

## Related logs

- 014-log-usage.md
- 014-log-plan.md
- 014-log-rev-r1-plan.md
- 014-log-rev-r1-plan2.md
- 014-log-imp-r1.md
- 014-log-rev-r1.md
- 014-log-rev-r1-sec.md
- 014-log-imp-r2.md
- 014-log-rev-r2.md
