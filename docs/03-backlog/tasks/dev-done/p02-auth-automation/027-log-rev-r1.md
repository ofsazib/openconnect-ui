# 027 — review round 1 (normal)

verdict: FAIL
mode: normal
pass_sha: 2909763a88a6bf7c956417c101aacbd7271674bd
run: quick

Every finding is `[wording]` or `[process]`. The code and tests are right, so the orchestrator can apply them as edits.

Full gate not run, by policy. `run: quick`: the reviewer runs no tests and no `make` test or check target (`AGENT-RULES.md` → _Run level_).
Evidence is the implementer's _Final runs 3_ at 623c854: `make test` 1398 tests, reds KF-003 and KF-005 only; `make security` 0.
623c854..2909763 changes only `027-log-imp-r1.md`, `027-log-orch.md` and `027-log-usage.md`.

## 4.0 reuse check (app)

| line    | value                                                        |
| ------- | ------------------------------------------------------------ |
| reuse   | no                                                           |
| reason  | the raw report has 2 failed or errored test(s) (condition 5) |
| retried | (empty)                                                      |

The 2 reds are KF-003 and KF-005, both listed in `docs/03-backlog/known-failures.md` and untouched by the diff.

## Not run

| what                                                                 | why                                                                                                                                              |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| preflight, test-related                                              | run level quick                                                                                                                                  |
| 4.1 new tests, lint and types on touched files; probes 4b; doc tests | run level quick (reviewer runs no tests); taken from the implementer's _Final runs 3_ `make test` (includes doctests, app.md _Tests_) at 623c854 |

## Findings (most severe first)

### F1 [wording] Task doc Known limit 9: "selecting the tab again reloads it" is false through the window

- `docs/03-backlog/tasks/p02-auth-automation/027-live-traffic-counters-and-connection-history.md:97`.
- The model reloads on `Tab(History)` from either tab (T50).
- The window never sends it while `History` is shown: `crates/agent/src/ui/settings_view.rs` `tabs()` pushes `Tab(t)` only `if … .clicked() && tab != t`. Clicking `History` while on History does nothing, so a user who follows the limit gets no reload.
- Found by reading. Not probed (quick).
- Fix (code stays, the text changes):
  - old: `9. The open History tab does not refresh when a session ends; selecting the tab again reloads it.`
  - new: `9. The open History tab does not refresh when a session ends; selecting `Profiles`and then`History` again reloads it.`
- Class: claims about what a user step does in the window, checked against the view (not the model).

| shape                                      | result                                    |
| ------------------------------------------ | ----------------------------------------- |
| model `Tab(History)` while on History      | reloads (T50)                             |
| view click `History` while on History      | no message (`tab != t`)                   |
| view click `Profiles` → `History`          | `Tab(History)` → Load                     |
| reopen the Settings window                 | new `HistoryTab` / epoch → Load on select |
| History selected while a Load is in flight | no second request (`in_flight`)           |

### F2 [wording] `tracker.rs` module table: "IP and anchor kept from the first" contradicts the code and its own clause

- `crates/core/src/history/tracker.rs:24`.
- `from_open` sets `s.ip = *ip` for `Connected{p}`. It keeps `started_at` (the first `since`) and the anchor.
- T18 `second_connected_continues_the_session` asserts both: the next read asks `ip2`, and `started_at == SINCE`.
- Fix:
  - old: `| `Open{p}`|`Connected{p}`|`Open` (IP and anchor kept from the first; the next read asks the new IP) | — |`
  - new: `| `Open{p}`|`Connected{p}`|`Open` (`started_at` and anchor kept from the first; the IP is the new one, which the next read asks) | — |`
- Class: module-doc transition rows checked against the code.

| shape                                                                            | result                 |
| -------------------------------------------------------------------------------- | ---------------------- |
| row `Open{p}` + `Connected{p}`                                                   | doc wrong (IP)         |
| row `Open{p}` + `Connected{q}` (Disconnected if `user_disconnect`, else Dropped) | matches `from_open`    |
| row `Closing(User)` + `Connected`                                                | matches `from_closing` |
| row `AwaitDecision{user_ended}` + `Connected{p}`                                 | matches `on_state`     |
| row `Quit` in `Closing(User)` / `Closing(Other)`                                 | matches `on_quit`      |

### F3 [process] Plan departures built and tested but not recorded in the impl log (closed list item 5)

The code follows task doc §8 ("two `Connected` events in one session → one record, counters continue") and its tests assert it. It departs from the reviewed plan, and `027-log-imp-r1.md` _Notes_ has no row for it. Add this _Notes_ row:

`| deviation | `Open{user_disconnect = true}`+`Connected{p}`(same Profile) continues the session (§8: one record), not the plan table's`Write(Disconnected)`+ new session (T34 "connected p" → no write);`started_at`stays the first`Connected`'s `since`(plan: "since updated"; T18);`HistoryView.skipped_note`not built (§4c lists only`No sessions yet`/`History could not be read`; the count is logged as `history_lines_skipped`) |`

## Orchestrator's questions

| item                                                               | judgement                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| KF-003, KF-005 the only reds (_Final runs 3_)                      | Accepted. Both are listed in known-failures.md. The diff touches neither `crates/agent/src/profiles.rs` nor a core dependency (the `crates/core/Cargo.toml` diff is the `description` line only).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| T60b runs the menu-reachable sites only                            | Accept. Trust-flow `TrustEffect::Connect` → `model.on_click(MenuId::Profile)` → `Effect::Connect`, and an SSO Profile's click → `Effect::Connect`. Both are the same `run` arm as the tested menu Connect (`user_step` then `self.connect`, which branches to `spawn_sign_in`). `prompt_connect` is the only other `self.connect` caller (2 in all, `grep`), and it calls `user_step(Connect)` first. A same-Profile Connect while a drop waits is not reachable from the menu: the Profile item is `Cancel reconnect` (`ui_model::on_click`). T39 covers the tracker in every arrival order. Accept note: no through-app test of `prompt_connect`'s `user_step` line, so a mutation deleting it would also drop the driver's `UserConnect`. Guarded only by construction (T60d plus the compiling pair). |
| App-level rows in `tests/reconnect_flow.rs`, not `history_flow.rs` | Accept. That file already has the fake-Helper harness (`harness_custom`). All of T60–T65 are there.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 022 Connect at launch after the bbf1460 merge                      | Holds. `UiMsg::FirstStateTaken` → `on_first_taken` → `launch_connect` → `UiModel::on_launch_connect` → `run`'s `Effect::Connect` → `user_step(Connect)` → `UserStepMsg::record` → `DriverMsg::User` → `user_input` → `Input::UserConnect`. That is the same driver input as origin/dev's `drive(DriverMsg::UserConnect)` at the same arm. `on_tunnel_state` order is auto-answer → tracker → 022's first-state launch check → driver. `launch_flow.rs` gained only `history: HistoryDeps::none()` and is green in _Final runs 3_.                                                                                                                                                                                                                                                                         |
| Plan review N1 / N2                                                | Both done. N1: the `UserStepMsg` docstring and the controller module docs say "feeds the `Tracker` passed to it … the controller passes its own". Known limit 17 is in the task doc. N2: a compiling doc test (`record` → `msg.step()`) is paired with the `compile_fail` literal on the same path (`runtime/reconnect.rs`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

## Checks (only rows that differ from the impl log, or are new)

| check             | result                                                                                                                                                                                                                                                                      |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a ACs 1–6         | Each AC has a named test with real assertions:<br>AC1: T09–T11, T16, T61, T62<br>AC2: T01, T02, T13, T61<br>AC3: T20–T34, T39, T60<br>AC4: T40–T42, T45, T47, T48<br>AC5: T50–T58, T65<br>AC6: T44<br>FR-STAT-001 has its AC.                                               |
| a2 Test table     | T51 and T52 are one test, `rows_newest_first_with_names` (it asserts the order, `deleted Profile` and the rename). T60d is the doc-test pair. No row is missing.                                                                                                            |
| b §13             | 7 / 7 lines have tests. T66 N/A holds (perf is human-run; T62 asserts no read while disconnected).                                                                                                                                                                          |
| c Out of scope    | No per-app traffic, graph or export.                                                                                                                                                                                                                                        |
| d Invariants      | No personal data in logs: T35, T68; `IfEntry`/`ReadRequest`/`HistoryJob` `Debug` hide addresses. Secure storage: the file is 0600 and holds no secret (G1). Helper command set and Keychain: untouched.                                                                     |
| f Spec terms      | Profile, Tunnel, Reconnect policy, Session used.                                                                                                                                                                                                                            |
| g Stack checks    | Each `unsafe` block in `ifstats.rs` has `// SAFETY:` plus `nosemgrep` with the rule id. `libc` comes from `[workspace.dependencies]`. I/O runs on `history-worker`. `forbid(unsafe_code)` is kept on every other platform module. ADR 0009 is added.                        |
| h `make security` | 0 at 623c854 (impl log).                                                                                                                                                                                                                                                    |
| i Docs            | architecture.md _Data_, tech spec §4, app.md layout and `unsafe` rule, ADR 0009 and the crate docs match the code. Claims scan: 7 non-log lines; the 3 code/doc lines are cleared in the impl log _Notes_; the 5 task-doc lines are the orchestrator's text. See F1 and F2. |
| non-blocking      | Accept: when the Profile store is unavailable, every History row reads `deleted Profile` (implementer note; the T65 assertion).                                                                                                                                             |
| non-blocking      | Accept: `Clear all 1 sessions?`. §4c's closed text has no singular form.                                                                                                                                                                                                    |
| non-blocking      | Accept: a Helper restart that comes back `Idle` ends an open session `Disconnected` (plan table `Open` + `Idle`). That is plan-reviewed behaviour.                                                                                                                          |

## Probes

None run (run level quick; the reviewer runs no tests). Instead, by reading, I traced:

- each user-step producer to `user_step`;
- the 022 launch path;
- the Exit and `shutdown` / `exiting` paths. `exiting` is a no-op after `finish` because `controller` is already taken.

The Threat & Probe Matrix rows are covered by the implementer's tests in the green `make test`.

## Commands run

| command                                                                                                           | exit          |
| ----------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                                                | 0             |
| `git diff --stat origin/dev...HEAD` (and per-file diffs)                                                          | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …/027-live-traffic-counters-and-connection-history.md` | 1 (reuse: no) |
| `node scripts/claims-scan.mjs`                                                                                    | 0             |
| `git diff --stat 623c854 HEAD`                                                                                    | 0             |
| `git merge-base --is-ancestor origin/dev HEAD`                                                                    | 0             |
