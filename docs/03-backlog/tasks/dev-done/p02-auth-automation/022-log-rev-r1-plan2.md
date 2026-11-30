# 022 — review r1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: 14c46d8

Re-check of the `## Plan fix` (33e7f0b) and the orchestrator's wording (de77ed6) against
`022-log-rev-r1-plan.md` F1–F6, N1, N2. Read: `git diff 15e676d 14c46d8` of the plan and the task
doc; 010's transition table on `origin/dev` (crates/core/src/reconnect/mod.rs module docs) to check
T31's rows. Full gate not run, by policy; plan mode: no code, tests or probes. Every finding left is
`[wording]` with exact text.

## Re-check of earlier findings

| finding | result | evidence |
| --- | --- | --- |
| F1 `GaveUp` | closed | D1 ruled; driver `matches!(…, Waiting | Attempting)`; T31 rows match 010's `start(r)` (`Exited` → `Waiting`, `CookieRejected` → immediate `Attempting`, `AuthFailed` → `GaveUp(r, 0)`, cancelled → `Idle`); T21c; G3 lets a `GaveUp` view through (only `Waiting` / `Attempting` refused) |
| F2 `WaitingPolicy` deadline | closed (W1 wording, N3 note) | `WaitingPolicy{p, deadline}`, tick row, `deadline()` both states, controller ticks first; T11b; probe row rewritten |
| F3 §13 l.3 through fake Helper | closed | T21b (off, D3 file, dangling) with skip tag per row |
| F4 read-only reconcile | closed (W2 wording) | D4 text, `AppSnapshot.error`, Known limit 6 (plan and task §8), T19b both rows |
| F5 doc fixes | closed | task doc §2 / §4c / §8 and threat-model rows carry the exact text |
| F6 sibling writer | closed | Siblings row + Known limit 7 |
| N1 | folded | `Skip::NotIdle`, T21d |
| N2 | folded | D1 line, T31 cancelled row |

Checklist items 1–6, 8: pass (item 3 N/A — no lock; item 8 N/A — no outbound call). Items 7 and 9: W1, W2.

## Findings

### W1 — [wording] The state table is split by a paragraph; the `Done` row is outside it

`docs/03-backlog/tasks/p02-auth-automation/022-log-plan.md:84-88`: the paragraph "The controller
ticks the rule …" sits between the `WaitingPolicy … re-sent` row and the `| Done | any | Done |
Nothing |` row, so the blank line ends the table and the `Done` row renders as text. Fix — replace
lines 85–88 with:

```
  | `Done` | any | `Done` | `Nothing` |

  The controller ticks the rule with the handled message's `now` before it applies
  `FirstStateTaken`, so a verdict that arrives after the deadline finds `Done` (`Nothing`).
```

| shape | result |
| --- | --- |
| table rows before the paragraph | render |
| `Done` row after the paragraph | renders as text (miss) |
| G2 "every other (state, input) → `Nothing`" names `Done` | reads it from the broken row |
| Plan fix F2 row | consistent once moved |
| T12 `done_ignores_every_input` | unaffected |

### W2 — [wording] "Deleting the Default Profile clears both" stays absolute where it is written

Known limit 6 is in task §8, but the claims rule (`general.md` → _Claims_) wants it at the claim.
Task doc `docs/03-backlog/tasks/p02-auth-automation/022-default-profile-and-connect-on-launch.md`:

| file:line | old | new |
| --- | --- | --- |
| task doc:42 | `` - Deleting the Default Profile clears `default_profile` and turns `connect_on_launch` off. `` | `` - Deleting the Default Profile clears `default_profile` and turns `connect_on_launch` off (while `settings.toml` is writable; Known limit 6). `` |
| task doc:85-86 | `` deleting the Default Profile clears both settings (FR-AUTO-002). `` | `` deleting the Default Profile clears both settings while `settings.toml` is writable (Known limit 6) (FR-AUTO-002). `` |

| site stating the clear | qualified |
| --- | --- |
| task §2 bullet (l.42) | no |
| task AC3 (l.85) | no |
| task §8 Known limit 6 | yes |
| plan D4 | yes |
| plan Known limit 6 | yes |

## Notes (non-blocking)

- N3 accept: with the controller ticking before each message, a first state handled at exactly `start + 60 s` gives `Skip(HelperLate)` in the app (tick `≥`), while the rule alone (T11) takes it to `WaitingPolicy` (`now ≤ deadline`). A 1 ns boundary; AC6 holds either way. Optionally say so under T11.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git pull --ff-only origin task/022-default-profile-and-connect-on-launch` | 0 |
| `git log --oneline -6` | 0 |
| `git diff 15e676d HEAD --stat` | 0 |
| `git diff 15e676d HEAD -- <plan> <task doc>` | 0 |
| `git show origin/dev:crates/core/src/reconnect/mod.rs` (module docs, lines 20–50) | 0 |
