# 009 — implementation log, round 1 (run: quick, mode: build)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` (origin/dev not moved) | 0 | d2e9f04 + uncommitted (before the commit) |
| `make lint` (clippy, workspace, `-D warnings`) | 0 | d2e9f04 |
| `make typecheck` | 0 | d2e9f04 |
| `make x CMD="cargo fmt --all --check"` | 0 | d2e9f04 |
| `make x CMD="cargo nextest run -p ocui-core ui_model"` (22 tests: T1–T19, T46 unit, 2 helpers) | 0 | d2e9f04 |
| `make x CMD="cargo nextest run -p agent --no-fail-fast"` (86 tests: lib T20–T27, T24b, T44, T45, T47, T49; `menu_flow` T28–T41, T46; `off_main_thread` T42; `keychain_main_thread`; `ping_helper_cli` T48; `tray_quit` T43; the agent's other existing tests) | 0 | d2e9f04 |
| `node scripts/claims-scan.mjs` (93 lines, all in 009 task docs/logs) | 0 | d2e9f04 |
| mutation check: `step_of` `Lagged`/`TooManySubscribers` → `Down`, and `LazyStore` without its off-main check → T24b and T42 fail; files restored | 1 (expected) | d2e9f04 − uncommitted |

Files edited: `Cargo.toml`, `Cargo.lock`, `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `crates/core/src/lib.rs`, `crates/core/src/ui_model/{mod,action,text,view,tests}.rs`, `crates/agent/Cargo.toml`, `crates/agent/src/{cli,lib,main,profiles}.rs`, `crates/agent/src/platform/{mod,macos}.rs`, `crates/agent/src/runtime/{mod,cookies,helper_client,helper_client_tests,connect,lazy_store}.rs`, `crates/agent/src/ui/{mod,controller,icon,tray}.rs`, `crates/agent/src/ui/state.rs` (deleted), `crates/agent/tests/{menu_flow,off_main_thread,ping_helper_cli,tray_quit}.rs`, `crates/agent/tests/support/fake_helper.rs`, `009-log-plan.md` (F9 fix fbbce06; Test table statuses).

## Not run

| what | why |
| --- | --- |
| `make security`, `make check`, `make test`, `preflight`, `test-related` | run: quick (closed list in `AGENT-RULES.md` → _Run level_) |
| real `NSAlert` / `NSWorkspace` / VoiceOver / real gateway | human QA (§11); the `Desktop` fake covers the logic (T35, T36) |
| a release-build test run | not needed for F9: `check_socket_flag` is tested for both `release` values in the debug suite (T44) |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F4 / AC10 off-main debug check | blocking OS call on the main thread | `grep -rn "UnixStream::connect\|KeychainStore::login\|SecKeychain" crates/agent/src`: `helper_client::connect_stream` (the only connect; `ping`, `command`, `subscribe_loop` go through it), `LazyStore` (wraps `KeychainStore::login` and every store call), `KeychainStore` adapter (existing check); `NSAlert`/`NSWorkspace` need main and take a `MainThreadMarker` by construction; `profiles::open_at_startup` is file I/O before the loop starts (existing) | T42 (`socket`, `lazy_store`), `keychain_main_thread` |
| F3 stream outcomes | closed table over `Reply` | `step_of` (exhaustive `match`, no `_` arm: a new `Reply` variant fails to compile), `connect::outcome_of`, `connect::notice_of` (exhaustive over `CredentialError`), `disconnect_task` kinds | T24, T24b, T25 (12 rows), T27, T47 (3 rows), T30 (4 rows), T40 (5 rows) |
| F9 / G6 socket override | test-only override reaching a secret path | `grep -rn "socket" crates/agent/src/cli.rs crates/agent/src/main.rs`: only `--socket`; `--timeout-ms` and `--self-test-quit` carry no path; 010's reconnect will use the controller's socket | T44 (both `release` values), `ping_helper_cli` bad-flags row (release only) |
| G4 menu ids | closed parse | `MenuId::parse` (canonical form only: uppercase, braced and simple UUIDs refused), `on_click` re-check against the current view | T15 (12 refused shapes), T19 |
| F7 start-up outcomes | classification of `ProfileStore` results | `menu_profiles` guard is `Ok(store) if load_error().is_none()`; every other value → unreadable | T49 (9 rows), T17 |

## Notes

| item | note |
| --- | --- |
| claims list | 93 lines, all in 009 task docs/logs: plan lines (63) are cleared by the Test table row named on each (plan text = code docs); review logs (24) and the orch log (2) are reviewer/orchestrator text; task doc lines 39 (reason/notice table) → T2, T12, T30, T40; 55 (Reattach + tray at 5 s) → T33, T46; 127 (Profile load outcomes) → T49, T17; 141 (Known limit 5) → T44 (release builds use only the production socket) |
| plan2 note 1 (exit wait) | `Controller::shutdown` joins the cookie keeper **on the main thread at exit** (after the runtime): if a queued cookie delete raises a Keychain prompt, quitting waits on that prompt. Exit-time only; it is what makes F6 hold (T35). |
| deviation: shutdown order | the plan said keeper first, then runtime; built as runtime `shutdown_timeout(1 s)` first, then `CookieKeeper::finish()`, because the subscription and Connect tasks hold `KeeperSender` clones and the keeper thread ends only when every sender is dropped. `UserDisconnect` is queued on the main thread before the Disconnect command, so it is still drained (T35 asserts the cookie is gone). |
| deviation: `KeeperSender` | new `CookieKeeper::sender()` / `KeeperSender` (008 module) so the subscription loop and Connect tasks queue messages; `finish()` doc says senders must be dropped first. |
| deviation: existing test | `ping_helper_cli::bad_flags_exit_2_without_connecting`: the row `--socket <s>` alone is now release-only (in debug it runs the menu bar, R8/F9). |
| T37 positive control | `connect_sent` and `disconnect_outcome` lines are present; planted password, username, server, Profile name and assigned IP absent; the password is in the `Connect` frame only. |
| test-first | the core tests and the code were written in one pass; their red side is the mutation check above (T24b, T42) plus each table row's exact assertion. |
| tray-icon API | `with_icon_templated` / `set_icon_templated` (the older `*_as_template` calls are deprecated in 0.26). |
| top-3 hostile probes | (1) a Helper that acks and goes silent hides the tray → T47 + T46 (tray at 5 s, Quit works); (2) a release `--socket` redirects the password → T44; (3) Quit right after `Disconnect and Quit` loses the cookie delete → T35 (cookie gone after `shutdown`). All hold. |
| for the orchestrator | none of D12–D16 left to apply (done in 1207123); no task-doc change needed from the build. |
