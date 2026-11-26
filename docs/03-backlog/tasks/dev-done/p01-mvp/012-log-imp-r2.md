# 012 — implementation round 2 (small fix)

run: quick · mode: fix · size: small · reviews: `012-log-rev-r1.md` (F1, N1), `012-log-rev-r1-sec.md` (N2; N1 deferred = task-doc Known limit 8) · code commit ad7b2af · fix note: `012-log-plan.md` → _Fix Round 2_

## Commands run

| command                                                                                                                                                                                                                                                                                                                                                                                                                                                  | exit           | SHA                   |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------- | --------------------- |
| `make x CMD="cargo clippy -p agent -p ocui-core --all-targets -- -D warnings && cargo fmt --all -- --check && cargo nextest run -p agent -p ocui-core -E 'kind(lib) & (package(agent) \| test(/ui_model\|password_prompt/)) \| binary(menu_flow) \| binary(settings_flow) \| binary(settings_worker) \| binary(reconnect_flow) \| binary(password_prompt_flow) \| binary(off_main_thread) \| binary(keychain_main_thread)' --no-fail-fast"` (204 passed) | 0              | ad7b2af (clean tree)  |
| `make security`                                                                                                                                                                                                                                                                                                                                                                                                                                          | 0              | ad7b2af (clean tree)  |
| red checks (mutations, reverted): reopen keeps the old probe id → `late_probe_after_reopen_ignored` FAIL; `Exited{q≠p}` before seen closes → `start_state_before_connecting_ignored` FAIL                                                                                                                                                                                                                                                                | 100 (expected) | ad7b2af + uncommitted |

| files edited                                                                                                                                                                                                      |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/core/src/password_prompt/{mod.rs,tests.rs}`, `crates/agent/src/ui/{controller.rs,tray.rs}`, `crates/agent/tests/password_prompt_flow.rs`, `docs/03-backlog/tasks/p01-mvp/012-log-plan.md` (_Fix Round 2_) |

## Not run

| what                              | why                                                                                                                                                     |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| preflight, test-related           | run level quick                                                                                                                                         |
| a real `EguiWindow::open` failure | platform code (needs a real event loop / GPU refusal); the flow test drives `Controller::prompt_window_failed`, the one call the tray's `Err` arm makes |

## Class sweep

| finding | class                                                       | siblings checked                                                                                                                                                                                              | fixed / tested                                                                              |
| ------- | ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| r1 F1   | a platform effect failing without telling its state machine | `Show` with no window from triggers 1, 2, 3; reuse while `Editing` and the own-AuthFailed reopen (window exists → `focus`, no failure path); Settings window open failure (011: no menu freeze, out of scope) | fixed; `window_open_failure_unfreezes_menu` (3 triggers), `window_failed_closes` (3 phases) |
| r1 N1   | stale start state taken as a result                         | `Idle`, `Exited` × {own, other Profile} × 5 reasons, before and after `Connecting{p}`                                                                                                                         | fixed; `start_state_before_connecting_ignored`                                              |
| sec N2  | a late async answer applied to a newer dialog               | probe-id holders: `open` (new id), `reopen_failed` (now new id)                                                                                                                                               | fixed; `late_probe_after_reopen_ignored`                                                    |

## Notes

| line                                                                                                                                 | cleared by                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `password_prompt/mod.rs` table row "`Connecting(p)`, not seen \| `Idle`, `Exited` of any Profile … unchanged"                        | `start_state_before_connecting_ignored`                                                    |
| `password_prompt/mod.rs` row "open \| its window could not be opened \| hidden" + `on_window_failed` doc "nothing is sent or stored" | `window_failed_closes`, `window_open_failure_unfreezes_menu`                               |
| `controller.rs` `prompt_window_failed` doc "the menu's Profile items are enabled again"                                              | `window_open_failure_unfreezes_menu`                                                       |
| reopen row "a new probe id (a late check answer changes nothing)"                                                                    | `late_probe_after_reopen_ignored`                                                          |
| new close reason `window_failed` (log `password_prompt_closed`)                                                                      | closed `reason` list of the F5 table gains it; T48's field-set check unchanged (same keys) |
