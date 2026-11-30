# 031 — orchestration log

task: 031 · branch: task/031-bundle-openconnect-and-its-libraries-in-the-signed-app-verified-before-use · security_sensitive: true · started: 2026-11-30 18:36 · pr:

## Timeline

| When             | Step | Agent (model, mode)                     | Result                    | Duration | Log                    | Commit  | Note                                                                                                                                                                                                                |
| ---------------- | ---- | --------------------------------------- | ------------------------- | -------- | ---------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-11-30 18:36 | 0    | orchestrator                            | pre-flight PASS           |          |                        |         | doc Ready on origin/dev; 028, 030 Merged to dev; no 031 PR                                                                                                                                                          |
| 2026-11-30 18:36 | 1    | orchestrator                            | branch cut, `In Progress` |          |                        |         | parallel worktree task-031                                                                                                                                                                                          |
| 2026-11-30 18:36 | 2    | orchestrator                            | plan review: yes          |          |                        |         | trigger: estimate 5 ≥ 3                                                                                                                                                                                             |
| 2026-11-30 18:49 | 2    | task-implementer (Opus, build, fresh)   | plan                      | 12m 21s  | 031-log-plan.md        | cbfcc25 | D1 copy-to-root-owned stage dir (differs from §2); ADR 0012 (0004 taken); rulings needed: D1, ADR no., §11 QA note, Known limit 4 (minos 26.0)                                                                      |
| 2026-11-30 19:00 | 2    | task-reviewer (Opus, plan)              | plan review: FAIL         | 4m 28s   | 031-log-rev-r1-plan.md |         | F1 stage copy by path (symlink/hardlink/FIFO/uchg/xattr) [security]; F3 MutexGuard !Send permit; F4 licence open set; F5 helper-uninstall/029 unregister siblings; F2, F6, F7 [wording] applied by the orchestrator |
| 2026-11-30 18:57 | 2    | task-implementer (Opus, build, resumed) | plan                      | 2m 47s   | 031-log-plan.md        | c43c9d0 | plan fix F1 fd-based walk (O_NOFOLLOW, nlink 1, 0700 stage, xattr closed list); F3 AtomicBool permit; F4 `packaging/bundled-licences.txt`; F5 helper-uninstall + KL12; new deps `nix` dir feature, `xattr` 1.x      |
| 2026-11-30 19:05 | 2    | task-reviewer (Opus, plan, resumed)     | stopped                   |          |                        |         | plan re-check (031-log-rev-r1-plan2.md) stopped unfinished; superseded by the rescope                                                                                                                               |
| 2026-11-30 19:05 | 1    | orchestrator                            | merge origin/dev, rescope |          |                        | b59e22b | PR #44 (spec A2, ADR 0013) rewrote the 031 doc: root-owned copy + SHA-256 manifest, `CopyInvalid`; dev's doc taken (status kept `In Progress`); old plan renamed 031-log-plan-discarded-signature.md                |
| 2026-11-30 19:05 | 2    | orchestrator                            | plan review: yes          |          |                        |         | rescoped doc: estimate 5 ≥ 3                                                                                                                                                                                        |
| 2026-11-30 20:26 | 2    | task-implementer (Opus, build, fresh)   | plan                      | pending  | 031-log-plan.md        | c380704 | re-plan from rescoped doc; P1–P10 host probes; D1–D13; ADR 0014 (LGPL) + 0015 (disable-library-validation); human decisions H1–H6; Doc fixes rows for task doc and 029 doc                                          |

## Decisions

- 2026-11-30 18:36 — run level: quick — human did not say full
- 2026-11-30 18:36 — plan review trigger fired: estimate 5 ≥ 3 (also a selection rule: system vs non-system load paths)
- 2026-11-30 19:00 — plan review rulings taken: D1 stage copy accepted; ADR 0013; §11 QA Doc fixes row 8 accepted; Known limit 9 accepted; SSO launcher (020) deferred to a follow-up task (needs a task, should block 034)
- 2026-11-30 19:00 — needs human decision (non-blocking for the build, surfaced in hand-off): Known limit 4 minos 26.0 option (a) warn / (b) check-release fails / (c) raise minimum — reviewer recommends (b); whether `LGPL-2.1-or-later AND GPL-3.0-only` (gnutls) may ship (F4)
- 2026-11-30 19:00 — notes: 5 s bound vs separate `--version` 5 s → defer into app.md Doc fix (implementer); spec amendment A2 vs next version → human; xattr signatures through notarization → human QA item for a Developer ID build
- 2026-11-30 18:57 — correction: the three 19:00 entries above were written at about 18:55 without running `date`; logs are append-only, so they are left as written
- 2026-11-30 19:05 — human rescoped 031 (PR #44): take dev's task doc, discard the signature plan, re-plan from the new doc. The earlier pending human decisions (minos option, gnutls licence allow-list) and the SSO-launcher follow-up belonged to the signature plan; the new plan must raise again any that still apply
- 2026-11-30 19:05 — fresh implementer for the re-plan: the previous one holds the discarded design and passed 150k tokens (214k); a fresh plan reviewer too
- 2026-11-30 19:05 — plan review trigger (rescoped doc): estimate 5 ≥ 3; also a selection rule (system vs non-system load paths) and a concurrency case (§13: two Connect checks racing)
- 2026-11-30 20:26 — re-plan implementer duration reported: 80m 54s (timeline row says pending); implementer context 221k > 150k → the build after plan review is a resume per step 2, but a fresh Opus implementer will be used if a full fix round follows

## Related logs

- [031-log-usage.md](031-log-usage.md)
- [031-log-plan-discarded-signature.md](031-log-plan-discarded-signature.md), [031-log-rev-r1-plan.md](031-log-rev-r1-plan.md) — discarded signature plan and its review
