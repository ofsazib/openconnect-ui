# 011 — orchestration log

task: 011 · branch: task/011-settings-window-to-manage-profiles-and-saved-passwords · security_sensitive: true · started: 2026-11-26 16:07 · pr:

## Timeline

| When             | Step | Agent (model, mode)                          | Result                                            | Duration | Log                     | Commit  | Note                                                                                                                                                                                                                                                                                        |
| ---------------- | ---- | -------------------------------------------- | ------------------------------------------------- | -------- | ----------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-11-26 16:07 | 0    | orchestrator                                 | pre-flight OK (009 Merged to dev, no PR)          |          |                         |         | worktree task-011 slot 4                                                                                                                                                                                                                                                                    |
| 2026-11-26 16:07 | 1    | orchestrator                                 | branch cut from origin/dev; In Progress           |          |                         |         |                                                                                                                                                                                                                                                                                             |
| 2026-11-26 16:19 | 2    | task-implementer (Opus, build, fresh)        | plan                                              | 12m      | 011-log-plan.md         | 8120138 | plan T01–T59, R1–R15 rulings (egui-winit+wgpu, no eframe; font licence ADR 0004; has_password; settings-worker); DF1–DF15 proposed                                                                                                                                                          |
| 2026-11-26 16:25 | 2    | task-reviewer (Opus, plan)                   | plan review: FAIL                                 | 5m       | 011-log-rev-r1-plan.md  |         | R1–R15 ruled (R14 → F2); F1 Unknown status + username change deletes password, F2 busy/read-only filters deny-lists, F4 Forget/Status username, F5 no active_profile row; F3/F6/F7 wording applied by orchestrator (ADR 0005 supersedes 0002, KL 9–13, G3 siblings); DF15 deferred to human |
| 2026-11-26 16:28 | 2    | task-implementer (Opus, build, resumed)      | plan                                              | 2m       | 011-log-plan.md         | 6c86c99 | F1 start-state table + `turned off` keying (Unknown → Keep/Move only); F2 closed allow-lists (exhaustive match); F4 Forget = delete_all_for_profile(id), Status uses saved username; F5 T27                                                                                                 |
| 2026-11-26 16:30 | 2    | task-reviewer (Opus, plan, resumed)          | plan review: PASS (with edits)                    | 2m       | 011-log-rev-r1-plan2.md |         | r1 F1–F7 fixed/applied; W1–W3 wording only, applied by orchestrator (task doc §13 Forget → delete_all_for_profile, DF22; plan Move{None} NotFound rule; R2 checked constant)                                                                                                                |
| 2026-11-26 16:58 | 3    | task-implementer (Opus, build, resumed)      | partial (origin/dev moved)                        | 27m      | 011-log-imp-r1.md       | fd761a1 | built per plan; make x (core 54, agent 51) + make security green at fd761a1; pre-review `merge-dev` (app.md, app-security.test.mjs, scripts/app-security.sh); deviations: `• connected`, Forgot carries status, new Known limit (non-Latin names)                                           |
| 2026-11-26 16:58 | 3    | orchestrator                                 | merged origin/dev                                 |          |                         | 6201511 | clean merge; no doubled union-file rows                                                                                                                                                                                                                                                     |
| 2026-11-26 16:59 | 4    | task-implementer (Sonnet, final-runs, fresh) | green                                             | 1m       | 011-log-imp-r1.md       | f53f0de | make x (agent 51/51), make security, app-security.test.mjs 30/30, claims-scan on merged HEAD; pre-review `continue`                                                                                                                                                                         |
| 2026-11-26 17:30 | 4    | task-reviewer (Opus, normal)                 | FAIL                                              | 30m      | 011-log-rev-r1.md       |         | F1 stale password retry deletes the re-saved password (G2 bypass, needs permanent test); F2 G4 bypass via AccessKit SetValue on disabled TextEdits (form always mutable); F3 Duplicate drops unsaved edits without prompt; W1/W2 wording applied by orchestrator                            |
| 2026-11-26 17:30 | 4    | task-reviewer (Opus, security)               | FAIL                                              | 10m      | 011-log-rev-r1-sec.md   |         | F1 same as normal F1 (stale `StaleItem::Password(id, u)` retry after re-save); all other security probes held                                                                                                                                                                               |
| 2026-11-26 17:30 | 5    | orchestrator                                 | Changes Requested; round 2 full, approach: change |          |                         |         | guard bypasses (G2 retry, G4 AccessKit)                                                                                                                                                                                                                                                     |
| 2026-11-26 17:30 | 2    | orchestrator                                 | round 2 In Progress; pre-review `continue`        |          |                         |         |                                                                                                                                                                                                                                                                                             |

## Decisions

- 2026-11-26 16:07 — run level: quick — default; launch message did not say `full`.
- 2026-11-26 16:07 — plan review: yes — trigger `estimate` ≥ 3 (estimate 5).
- 2026-11-26 16:07 — targeted security pass at round 1 — task stores a secret (Keychain password set/delete).
- 2026-11-26 16:25 — plan review r1 wording (F3, F6, F7) applied to the plan; orchestrator DF rows applied: DF10 (task doc Known limits 3–13), DF11, DF17–DF20 (task doc), DF21 (012 doc) — exact text from the review log.
- 2026-11-26 16:25 — DF15 (keel-generated `eframe` strings in CLAUDE.md, AGENTS.md, general.md, ai guide, keel.json) deferred to a human by plan-review ruling; not changed in this task.
- 2026-11-26 16:28 — the plan's step 1 says the implementer merges origin/dev; merging dev stays an orchestrator step (pre-review script decides); the build spawn says so.
- 2026-11-26 16:30 — plan re-check: only `wording` findings W1–W3 → PASS with edits; applied exactly as written. Notes (busy ∩ read-only allow-list, busy prompt `Save` restore, N1–N5) passed to the build spawn; decided at code review.
- 2026-11-26 17:30 — round 1 W1 (`• connected` text in task doc §2 + two code comments) and W2 (task doc Known limit 14) applied as written by the orchestrator; deviations ruled accept (`• connected`, Known limit 14, `Outcome::Forgot` carries status, busy prompt without Save).
- 2026-11-26 17:30 — round 2 size `full`: F1/F2 are guard bypasses (G2, G4) — `small` excludes guards; `approach: change` (first guard bypass, step 5). Implementer fresh: previous context ~500k tokens (> 150k).
- 2026-11-26 17:30 — note (normal) busy-prompt Discard while a Save runs still completes the Save — defer: needs a task (prompt text).
- 2026-11-26 17:30 — note (normal) PR4 a closed window's job result reaches a reopened window before its Load — defer: needs a task (window generation tag on jobs).
- 2026-11-26 17:30 — note (normal) Delete during a pending Connect click — accept: already Known limit 7.
- 2026-11-26 17:30 — note (normal) `EguiWindow` not behind a trait — accept: platform/ code checked by reading, like other OS adapters.
- 2026-11-26 17:30 — note (sec) `Move{None}` with Remember off + Unknown moves the password — accept: G2 threat line and §2 "moved" already state it.
- 2026-11-26 17:30 — note (sec) default `has_password` body loads the secret; a future production wrapper that forgets the override loads it silently — guard note: passed to round 2 (remove the default body if cheap); otherwise defer, needs a task.
- 2026-11-26 17:30 — note (sec) cargo-deny warns `MPL-2.0` allow entry unmatched — accept: pre-existing allow-list entry, not this task's change.

## Related logs

- 011-log-usage.md
- 011-log-plan.md
- 011-log-rev-r1-plan.md
- 011-log-rev-r1-plan2.md
- 011-log-imp-r1.md
- 011-log-rev-r1.md
- 011-log-rev-r1-sec.md
