verdict: FAIL
mode: scoped
pass_sha: f2f407f

# 009 — review, round 3 (run: quick, mode: scoped)

run: quick. Full gate not run, by policy. test-related was not run either: the run: quick rule overrides the scoped mode's 4.2.

Scope: the r2 F1 class after the human's option A. That covers:

- `is_fresh` and its default branch;
- the r2 sibling table and the implementer's siblings (T50–T52, T55, T57, T58);
- `Pending::Stopping`;
- D20–D23;
- Known limit 15;
- the password path.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Tests run

- `ocui-core ui_model::*`, `agent` `menu_flow`, and T56: **46 out of 46 pass**. That includes T50, T51, T52, T57, T58, T55 (extended), T6, T53, T54 and T37.
- clippy (`ocui-core`, `agent`, all targets, `-D warnings`): 0. fmt check: 0.

## Plan check (Fix Round 3)

- The steps were followed.
- The code changes since 6b7aef1 are limited to `ui_model/mod.rs` and its tests, `menu_flow.rs`, and two `controller.rs` docstrings.
- The dev merge (1ec9825) brought only `.claude/`, `scripts/` and docs paths. `crates/agent/src/runtime` is unchanged, so the password path code is unchanged.
- The deviations from the human's brief are recorded and hold:
  - `Connected(p)` counts as fresh on its own. It can't be the start state, because the view enables a Connect only on `Idle` or `Exited`.
  - `Stopping` is new; it is the Disconnect side of the same rule.
  - `HelperDown` ends only the post-result phases (`Started`, `Stopping`).

## r2 F1 status: fixed

- **Closed list.** `is_fresh` (`crates/core/src/ui_model/mod.rs`) has three listed arms and the default `_ => false`.
  - A Connect of `p` counts only `Connecting(p)` and `Connected(p)`.
  - A Disconnect of `a` counts only `Idle` and `Exited(a)`.
  - By the view rule (`busy()` gating), none of these can be the state the click started from.
- **Default branch.** T57 checks 4 pending kinds × 11 states, including the test-made `UNKNOWN` id. `true` comes back exactly for the closed list.
- **r2 sibling table.** Every row is now permanent, and T58 runs all of them end to end. Each T58 row then shows the other side: `Connecting(P1)` gives `Disconnect Work`.

| r2 shape                                                                               | round-3 test                                   | result                                     |
| -------------------------------------------------------------------------------------- | ---------------------------------------------- | ------------------------------------------ |
| `Exited(P1)`, `Lagged` → resubscribe during the read, own `Sent`                       | T58 row 1, T50                                 | items disabled, (1 read, 1 `Connect`)      |
| same via `TooManySubscribers` / `HelperDown` → resubscribe                             | T58 rows 2, 3, 7                               | holds                                      |
| `Started`, stale `Idle`                                                                | T58 row 8, T51                                 | holds                                      |
| `Exited(P2)` shown, `Started`, stale `Exited(P2)`                                      | T58 row 11, T51                                | holds                                      |
| `Lagged` → `Idle`, then `Sent`                                                         | T58 row 9                                      | holds                                      |
| `Exited(P1)` re-sent after `Sent`, or `Lagged` after `Sent`                            | T58 rows 5, 6, 10                              | holds                                      |
| plain double click and the r1 shapes                                                   | T53                                            | holds                                      |
| Disconnect: own `DisconnectDone` while `Connected` is still shown, then a second click | T55 (extended), T52 (22 rows × 3 start states) | 1 `Disconnect`, item disabled until `Idle` |
| Quit path's `Disconnect` id vs the user's pending click                                | T52, part 2                                    | holds                                      |

**Mutations.** The implementer made `is_fresh` return `true` for every state, once for Connect and once for Disconnect. T50, T51, T57 and T58 fail on the first; T52, T55 and T57 fail on the second. The tests do detect a fail-open default.

**My own probes.** I made no new probe file: creating one was denied by the permission system in r2. These shapes I checked against the tables that ran:

- unknown-Profile `Disconnect`: `Exited(UNKNOWN)` is fresh by `a`; T57 has the `UNKNOWN` rows;
- a `Disconnecting` start state with `Disconnecting` re-sent: a T52 row;
- `Connecting(P2)` or `Connected(P2)` around `Sent`: T50 and T51;
- `Started` + `HelperDown`: T51 ender.

## Password path (Guard 2)

It still holds.

- `connect.rs`, `ClickResult` and the log lines are unchanged since r2.
- T37 passes: a planted password, username and server appear in no log and no frame other than `Connect`.
- No dependencies changed.

## Findings

### F1 [wording] — D20 (§8b Guard 3) and D21 (Known limit 14) say `Helper not running` re-enables the Profile items, but the code keeps them disabled while the Helper is down

The code is right. `on_helper_down` ends a `Started` or `Stopping` click. While `Link::Down`, `view()` still disables every Profile item (`frozen`), as §4c says ("Helper not running → … Profile items disabled"). The items come back on the resubscription's first state. The doc sentences contradict §4c.

Replacements:

- **D20:** `docs/03-backlog/tasks/p01-mvp/009-tray-menu-with-connection-state-per-profile-connect-and-reattach.md:165`
  - old: `After the reply, \`Helper not running\` also re-enables them.`
  - new: `After the reply, \`Helper not running\` also ends the click; the items then follow the state the Helper reports when it is back.`
- **D21:** same file, line 150
  - old: `the Profile items stay disabled until the next fresh state or \`Helper not running\`; \`Quit\` stays enabled.`
  - new: `the Profile items stay disabled until the next fresh state, or until the Helper is back after \`Helper not running\`; \`Quit\` stays enabled.`

Class: a guard claim that names a release event without what the view does next.

| shape                                                     | result                                                |
| --------------------------------------------------------- | ----------------------------------------------------- |
| `Started` + `HelperDown`                                  | `pending` None, items disabled (`Link::Down`)         |
| `Stopping` + `HelperDown`                                 | same                                                  |
| `Connect` (no result yet) + `HelperDown`                  | click kept, items disabled                            |
| `HelperDown` → resubscribe → `Idle` after `Started` ended | items enabled                                         |
| module doc `on_helper_down`                               | "a `Started` or `Stopping` one ends": true, no change |

## Known limits judged

- **14 (`Lagged` hides every fresh state; the menu waits):** **accept**. This is the cost the human chose with option A. `Quit` stays enabled, and broadcast lag needs a 16-event backlog. Flag: guard. Wording fix in F1.
- **15 (`Failed` after a written frame ends the click; a second `Connect` is possible):** **accept**. It is outside the r2 F1 class: the click is ended by its own result (an ambiguous one), not by a stream state.
  - Reaching it needs the Helper to take the frame and then neither answer within 30 s nor publish `Connecting` before that, or the connection to close without a reply (a Helper crash, after which it restarts `Idle`).
  - Impact: still one openconnect. The Helper answers `AlreadyConnected`, and the password reaches only the Helper.
  - Closing it (an `Unanswered` outcome that waits like `Sent`) would freeze the menu on a hung Helper until 010's liveness check.
  - Flag: guard and secret (a second password frame to the Helper). Propose **defer** to 010, together with its liveness check.
- **16 (the no-spawn branch):** **accept**. It matches the code (`controller.rs` applies `Failed` / `DisconnectDone`, and `Stopping` then waits). It is unreachable in 009, and 011 tests it. Flag: guard.

## Not reviewed (scoped)

- ACs and checks outside the r2 F1 class: done in r1 and r2.
- `make security` beyond gitleaks: `.security-db` is missing in this worktree (the r2 process note). No dependencies changed.
- test-related: run: quick.

## Commands run

| command                                                                                                                                                | exit             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------- |
| `git fetch origin`                                                                                                                                     | 0                |
| `git diff 6b7aef1 HEAD --stat`; `git diff 6b7aef1 HEAD -- crates/core/src/ui_model/mod.rs crates/agent/src crates/agent/tests/menu_flow.rs <task doc>` | 0                |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>` (from r2; tree unchanged, no `.test-evidence.json`)                             | 1 (reuse: no)    |
| `make x CMD="cargo nextest run -p ocui-core -p agent -E 'test(/ui_model::/) \| binary(menu_flow) \| test(click_result_sent_exactly_once)'"`            | 0 (46 out of 46) |
| `make x CMD="cargo clippy -p ocui-core -p agent --all-targets -- -D warnings"`                                                                         | 0                |
| `make x CMD="cargo fmt --all --check"`                                                                                                                 | 0                |
