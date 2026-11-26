verdict: PASS
mode: plan
pass_sha: a45b1af

# 010 plan review, round 1 re-check

Scope: F1, F2, F3, F5 (implementer, a45b1af); F4, F6, F7 (orchestrator wording, 06e37ef); the R6 condition and the G2 note
from `010-log-rev-r1-plan.md`. Read: `git diff e3d5962 a45b1af` of `010-log-plan.md` and the task doc. Plan mode: no source,
tests, `make` or probes; full gate not run, by policy. Reuse check (4.0) N/A: plan mode.

## Re-check

| finding              | result  | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| -------------------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 resume kinds      | fixed   | R7 now a closed list of 7 kinds with outcomes; `Exited.was_connected` (option a) required on both trigger rows; kind 7 (Disconnect race across a restart) = Known limit 9; T8 (`was_connected: false` × 5 reasons, after Quit, age 600/900), T9 (kinds 1–6, future `at`, wall set back), T19 (kinds 1–6, each fresh), T12a/T12b (wire + machine) rows. Accept the deviation: `was_connected = link.is_some()` on `Running`, `false` on `Starting{failed}`, so a wrong password at first connect (arrives while `Running{link: None}`) is `false`; T12b asserts it |
| F2 keeper sibling    | fixed   | Siblings gain keeper `UserConnect` (only unmarks; capture needs no arming), capture after a policy-made `Connected`, and keeper state after restart; T16 extended (new cookie stored, next drop's attempt 1 is `Secret::Cookie(c2)`), T19b added                                                                                                                                                                                                                                                                                                                  |
| F3 outbound claim    | fixed   | T25 asserts 0 accepted connections per password-read error kind, a panicked read, and with the cancel flag set; _Outbound order_ cites it                                                                                                                                                                                                                                                                                                                                                                                                                         |
| F4 Known limit 5     | applied | text as given                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| F5 §2 resume doc fix | fixed   | D10 (§2 resume), plus D11 (§2 `Exited` fields), D12 (AC8), D13 (§9b), each with exact old → new; D2 now appends limits 4–9                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| F6 D3 / D5           | applied | D3 inline texts (already in the task doc AC9), D5 exact rows and item rule                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| F7 `dropped_at`      | applied | both trigger rows set `dropped_at = min(at, wall)`; `age = wall.saturating_sub(at)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| R6 condition         | met     | R6: every `wall − x` is `saturating_sub`; T5 (wall set back below `dropped_at`, future `at`) and T9 rows assert it                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| G2 note              | met     | `Attempting + Exited{p, r}` and `Attempting + Outcome{id, o}` are single arms with inner exhaustive `match`; stated in the table text and G2                                                                                                                                                                                                                                                                                                                                                                                                                      |

Anything the change broke: the live trigger dropped `last = Connected{p}` in favour of `was_connected: true` + age < 600; G1's
allow-list and threat line and T8's rows were updated to match (control row `Connected→Exited{true}` → `Waiting`); a resubscription
after a Helper-link outage now triggers on a fresh drop and not on one ≥ 600 s old. No new gap found.

## Notes (non-blocking)

- accept: D2, D10–D13 are not yet in the task doc (the orchestrator applies them); D1 and D3 are.
- accept: the `Waiting + Tick` table row still writes `wall − dropped_at`; R6's blanket rule makes it `saturating_sub`.

## Commands run

| command                                                 | exit |
| ------------------------------------------------------- | ---- |
| `git fetch origin`                                      | 0    |
| `git log --oneline -4`                                  | 0    |
| `git diff e3d5962 HEAD --stat` / `-- <plan> <task doc>` | 0    |
