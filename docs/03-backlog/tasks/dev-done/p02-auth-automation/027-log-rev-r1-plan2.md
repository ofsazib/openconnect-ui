# 027 — plan review, round 1 re-check

verdict: FAIL
mode: plan
pass_sha: f9c55dc
scope: r1 F1–F3 (plan fix f5f9813), F4–F6 (applied 801d15f), F7 (orch Decisions row), notes (T43, Closing + Quit); new: Known limits 15–16, DF17, DF4 (4–16)
run: quick (plan mode: no source, tests, probes or make targets)

Every remaining finding is `[wording]` (exact text below): the orchestrator may treat this as PASS with edits.

## r1 findings and notes

| item                  | result                             | evidence                                                                                                                                                                                                                                                                 |
| --------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| F1 teardown cause     | closed                             | tracker `Open{user_disconnect}`, `Closing(cause: User / Other)`; table rows 82–91, 103–104; "Teardown cause" paragraph cites the Helper machine (`Exited` after `Disconnecting` = Helper-side teardown); T34 is a cause × end table; lost-state cases are Known limit 15 |
| F2 user-step ordering | closed (one non-blocking note, N1) | `DriverMsg::User(UserStepMsg)`, private field, `record(step, &mut Tracker, ..)` the only constructor; T60b over all seven producers; T60d `compile_fail`                                                                                                                 |
| F3 exit paths         | closed                             | Siblings rows 256–261 list every exit path; `shutdown` gives `Quit` (idempotent, T27 "Quit twice → one record"); `TrayApp::exiting` for AppKit terminate; T60c; SIGTERM/SIGINT/SIGKILL in Known limit 7; Known limit 16 + DF17 for the AppKit step                       |
| F4, F5                | closed                             | task doc §2 :38, §4c :52, AC5 :76 carry the r1 text exactly                                                                                                                                                                                                              |
| F6                    | closed                             | DF8b new `Received, Sent`                                                                                                                                                                                                                                                |
| F7                    | closed                             | 027-log-orch.md Decisions 2026-11-30 11:08: security pass yes                                                                                                                                                                                                            |
| note T43              | closed                             | T43 states a header-less line 1 record is read, `skipped = 1`; non-record line 1 counts once                                                                                                                                                                             |
| note Closing + Quit   | closed                             | `Closing(User)` + `Quit` → `Disconnected`, `Closing(Other)` → `AgentQuit` (T27, T60c) — but see F1 below (stale probe row)                                                                                                                                               |

## New items

| item                | judgement                                                                                                                                      |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Known limit 15      | right: states both lost-update shapes (sleep's `Suspended` lost → `Dropped`; failed user Disconnect keeps the flag → later end `Disconnected`) |
| Known limit 16      | right: the automated tests stop at `shutdown`; AppKit → `exiting` is QA-only                                                                   |
| DF17                | right; add as a new bullet after §11's existing bullet (ends at :121)                                                                          |
| DF4 (4–16 verbatim) | right; line ref stale (F2 below)                                                                                                               |

## Checklist (re-check)

| item                      | result                                                                                             |
| ------------------------- | -------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusals | pass                                                                                               |
| 2 Kinds                   | pass — cause × terminal state table complete per the Helper machine; unlisted pairs change nothing |
| 3 Locks                   | N/A — no lock                                                                                      |
| 4 AC → test row           | pass                                                                                               |
| 5 Known limits            | pass                                                                                               |
| 6 Siblings                | pass                                                                                               |
| 7 Doc fixes               | FAIL (wording) — F2                                                                                |
| 8 Outbound order          | N/A — no outbound call                                                                             |
| 9 Known traps             | FAIL (wording) — F1                                                                                |

## Findings

### F1 — [wording] stale Threat & Probe row contradicts the F1 fix (Closing(User) + Quit)

- `docs/03-backlog/tasks/p02-auth-automation/027-log-plan.md:226`: old
  ``| Agent quits during `Disconnect and Quit` wait (`Closing`) | `AgentQuit` written before `shutdown` returns | T27, T60 |``
  → new
  ``| Agent quits during the wait of a teardown it did not start (`Closing(Other)`) | `AgentQuit` written before `shutdown` returns | T27, T60c |``
  (row 230 already covers `Disconnect and Quit` → `Disconnected`; T27 and T60c assert that).
- Sibling table: `Closing(User)` + Quit → row 230 (right); `Closing(Other)` + Quit → row 226 after fix; `Open{user_disconnect}` + Quit → T27 (right); pending drop + Quit → T27 (right); `None` + Quit → T27 (right).

### F2 — [wording] Doc-fix line refs shifted by the 801d15f edits (§2 lost a line)

- Plan `:297` DF4: ``same file §8 _Known limits_ (`:88-92`, after item 3)`` → ``same file §8 _Known limits_ (`:87-91`, after item 3)``
- Plan `:302` DF8b: `` task doc §2 `:41-42` `` → `` task doc §2 `:41` ``
- Plan `:303` DF17: `task doc §11 QA Notes (end of the list)` → ``task doc §11 QA Notes (a new bullet after `:121`)``
- Plan `:294` DF1: `` `…history.md:118-122` (§11) `` → `` `…history.md:117-121` (§11) `` (applied; ref only).

## Notes (non-blocking)

- N1 accept, flag (guard): `UserStepMsg::record` takes any `&mut Tracker`, so a call site could pass a throwaway `Tracker` (step 8 does so in `tests/reconnect_flow.rs`). The by-construction claim holds for "feeds a `Tracker`", not "the controller's tracker". DF16 / the `UserStepMsg` docstring should say exactly that ("the only constructor feeds the `Tracker` passed to it; the controller passes its own"), no "cannot … without" over an open set. A deliberately evasive form, per _Convention guards_.
- N2 accept: T60d is a `compile_fail` doc test, which passes on any compile error (a wrong path too). Pair it with a compiling doc test that builds a `UserStepMsg` through `record` from the same path, so the failure is shown to be the private field.

## Commands run

| command                                            | exit |
| -------------------------------------------------- | ---- |
| git pull                                           | 0    |
| git log --oneline -6                               | 0    |
| git diff 68a1c73 HEAD --stat                       | 0    |
| git diff 68a1c73 HEAD -- task doc, 027-log-orch.md | 0    |
| git diff 20054b6 HEAD -- 027-log-plan.md           | 0    |
