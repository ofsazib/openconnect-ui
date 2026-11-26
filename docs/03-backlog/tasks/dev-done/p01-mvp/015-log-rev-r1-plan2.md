verdict: FAIL
mode: plan
pass_sha: 577fb6037313ea1754ee33dca2e65c93820555a7

# 015 — plan review re-check (round 1, plan 2)

Scope:

- F1, F2, F4 and F5, against the plan's `## Plan fix` (577fb60: D5b / table C, D10 / table N,
  D9 extended, T22–T30, red paths);
- F3 and F6 as applied in 458193f;
- the plan's _Final text for the task doc_ (R14 §8:86, R2 Known limits 1–12, R15 §4c Threads).

Plan mode, run quick: no source, tests, `make` or probes. Claims about the code in D10 / D9
(`Idle` + `NetworkChanged` is `NOTHING`; `on_settings_done` sends `DriverMsg::Profiles`) are taken
as the plan states them. The build review checks them.

Not re-reviewed: the parts of the plan the fix did not touch (passed in round 1).

Both findings are `[wording]` only (the orchestrator treats this as PASS with edits).

## Re-check of round-1 findings

| finding | result                             | evidence                                                                                                                                                                                                                                                                                                                                              |
| ------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | fixed                              | D5b and table C: a closed, exhaustive list of 9 `ConnectOutcome` kinds, each with its yield. The excluded kinds (`Sent`, `AlreadyConnected`, `NoPassword`) are stated with reasons. KL6 is narrowed. The texts come from one source (T28b). Tests: T28 (core), T29 / T29b (menu, with positive controls), T30 (prompt). §4c Threads is changed by R15 |
| F2      | fixed                              | D10 and table N cover rows N1–N12. These include network loss with a live Tunnel, `Offline` back, `Kick`, `Offline` / `Resuming` give-up and a user Disconnect while `Offline`. Tests: T22 (rows), T23 (episode with an exact post list), T24 (`Kick` posts nothing, with a positive control). New KL11                                               |
| F4      | fixed                              | D9 extended: names the refresh message (`DriverMsg::Profiles` from `on_settings_done`) and the controller's own list. Tests T25–T27 (added, renamed before a drop, renamed during an episode), each with a stale-list red                                                                                                                             |
| F5      | fixed                              | T12–T21 and the §9b rows now have a red path. T15–T19 name a positive control. T18 is now `start_connected_is_silent_then_drop_posts_lost`                                                                                                                                                                                                            |
| F3      | applied, one punctuation slip (F7) | §2:32, §2:33 and §1/§2:41 (R1) are in the task doc. §8:86 is pending as R14                                                                                                                                                                                                                                                                           |
| F6      | applied                            | `015-log-plan.md:112` now reads "T9's `notify::tests::gate_table` walks every pair"                                                                                                                                                                                                                                                                   |

## Findings

### F7 — [wording] Task doc §2:33–34 has a doubled clause end

- What: line 33 ends with `…<reason text>\`;`and line 34 is`(reason from the same table as
  009's status line);`. This came from round 1's suggested text.
- Fix: `015-notifications-for-connected-connection-lost-reconnected-and-failed.md:33`
  - old: ``  - the policy gives up, or a user connect fails (its Tunnel ends before `Connected`, or the Connect is refused before a Tunnel starts, see §8) → `Couldn't connect to <name>: <reason text>`;``
  - new: ``  - the policy gives up, or a user connect fails (its Tunnel ends before `Connected`, or the Connect is refused before a Tunnel starts, see §8) → `Couldn't connect to <name>: <reason text>``

  (drop the trailing `;`; line 34 stays.)

### F8 — [wording] Final task doc KL12 lists fewer Helper causes than the plan's KL12

- What: the plan's Known limit 12 lists six causes: not reachable, connection closed, timeout, an
  unexpected reply, an encode error, the task ended. The _Final text for the task doc_ item 12 lists
  only the first four. Its parenthesis reads as a closed list, so the task doc would understate the
  limit.
- Fix: `015-log-plan.md:404-405` (the text the orchestrator applies through R2)
  - old: `  12. A user Connect that fails for a Helper reason (not reachable, connection closed, timeout,` / `      unexpected reply) shows \`Helper not running\` for each of them.`
  - new: `  12. A user Connect that fails for a Helper reason (not reachable, connection closed, timeout,` / `      unexpected reply, an encode error, the connect task ended) shows \`Helper not running\` for each of them.`

## Final text check (R14, R2, R15)

| item            | result                                                                                                                      |
| --------------- | --------------------------------------------------------------------------------------------------------------------------- |
| R14 §8:86       | consistent with table C (the 6 notifying texts match table C exactly; `NoPassword` and `AlreadyConnected` post none)        |
| R2 KL1–12       | consistent with the plan's list, apart from F8. Items 1 and 2 replace the current two; KL3 / KL4 match D4; KL11 matches D10 |
| R15 §4c Threads | exact old → new; matches D5b                                                                                                |

## Checklist (re-check scope)

| #   | item                          | result                                                                                                           |
| --- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| 1   | threat model / refusal shapes | pass. Table C adds only `&'static str` from closed tables, so Gn1's allow-list is unchanged                      |
| 2   | kinds                         | pass: table C (9 kinds), table N (014 inputs and states), Profile-list kinds (5)                                 |
| 3   | locks                         | N/A. `connect_click` is main-thread-owned; no lock                                                               |
| 4   | AC / §8 / §13 → rows          | pass                                                                                                             |
| 5   | known limits                  | pass (F8 is wording)                                                                                             |
| 6   | siblings                      | pass: connect outcomes, `spawn_connect` false, 012 prompt outcome, 014 kick / network inputs, `on_settings_done` |
| 7   | doc fixes                     | wording only (F7, F8)                                                                                            |
| 8   | outbound                      | N/A                                                                                                              |
| 9   | stale text                    | pass. D5 is marked superseded, which is acceptable as history                                                    |

## Notes (non-blocking)

- Suggested test (not blocking): probe P16 (a stale or unknown click's `ConnectOutcome` posts
  nothing) cites "T29 (reading of the slot)". Reading is not evidence. Add a `menu_flow` row:
  handle a `UiMsg::ConnectOutcome` whose `ClickId` is not in `connect_click`, then assert posts 0,
  and a following real click still posts (positive control).
- Accepted, worth one T1 row: a refused click (table C) leaves the driver's `armed = true` until
  the next `UserConnect` / `UserDisconnect`. Table W row 4 clears only `user`. A non-user
  `Connecting` while `Idle` would bind and post a stray `Connected`. One example is a `Kick`, if
  the Helper publishes `Connecting` during it. T24's fake publishes only `Connected`. Suggested:
  table W row 4 also sets `armed = false`, or the build review confirms that a `Kick` never
  publishes `Connecting`.

## Commands run

The plan and task doc were read with sed / grep (no source).

| command                               | exit |
| ------------------------------------- | ---- |
| `git pull`                            | 0    |
| `git log --oneline -5`                | 0    |
| `git rev-parse HEAD`                  | 0    |
| `git show 458193f --stat`             | 0    |
| `git diff 34c5fe9 HEAD -- <task doc>` | 0    |
| `git diff 458193f 577fb60 -- <plan>`  | 0    |
| `git status --short`                  | 0    |
