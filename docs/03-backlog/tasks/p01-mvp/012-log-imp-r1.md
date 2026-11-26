# 012 — implementation round 1

run: quick · mode: build · plan: `012-log-plan.md` (passed `012-log-rev-r1-plan2.md`) · code commit acfac73

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 1dcb6d0 + uncommitted |
| `make x CMD="cargo clippy -p agent -p ocui-core --all-targets -- -D warnings && cargo fmt --all -- --check && cargo nextest run -p agent -p ocui-core -E 'kind(lib) & (package(agent) \| test(/ui_model\|password_prompt/)) \| binary(menu_flow) \| binary(settings_flow) \| binary(settings_worker) \| binary(reconnect_flow) \| binary(password_prompt_flow) \| binary(off_main_thread) \| binary(keychain_main_thread)' --no-fail-fast"` (188 passed) | 0 | acfac73 (tree clean but the orchestrator's `012-log-orch.md`) |
| `make security-db` (fresh worktree setup) | 0 | acfac73 |
| `make security` | 0 | acfac73 |
| `node scripts/merge-recheck.mjs --pre-review` → `merge-dev` | 0 | acfac73 |
| `node scripts/claims-scan.mjs` (91 lines, all task-log / plan / review / task-doc lines; `.rs` is outside its file list) | 0 | acfac73 |
| red checks (mutation, reverted): store gate without `remember` → T04, T08, T04b FAIL; Return/Escape not consumed → T33 FAIL (`Return on Checkbox`); `begin_prompt_connect` setting the attempt → T43 FAIL | 1 (expected) | uncommitted |

| files edited |
| --- |
| `crates/core/src/password_prompt/{mod.rs,tests.rs}` (new), `crates/core/src/ui_model/{mod.rs,text.rs,action.rs,tests.rs,prompt_tests.rs}`, `crates/core/src/lib.rs` |
| `crates/agent/src/ui/{controller.rs,tray.rs,mod.rs,settings_view.rs,prompt_view.rs,secret_text.rs}`, `crates/agent/src/runtime/{connect.rs,mod.rs,settings_worker.rs}`, `crates/agent/src/platform/egui_window.rs`, `crates/agent/src/lib.rs` |
| `crates/agent/tests/{password_prompt_flow.rs (new),menu_flow.rs,settings_worker.rs,support/recording.rs}` |
| `docs/01-technical-specs/07-coding-standards/app.md` (Layout line, Doc fixes row) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final writing run (`make test` evidence) on the merged HEAD | `merge-recheck --pre-review` said `merge-dev` (origin/dev moved: task 021 touched `controller.rs`, `tray.rs`, `runtime/mod.rs`, `settings_view.rs`, `settings_model/*`, `lib.rs`, `menu_flow.rs`, `settings_worker.rs` tests); the orchestrator merges, a _Final runs_ spawn runs them |
| real window / AppKit (`EguiWindow` open, `set_title`, AlwaysOnTop on screen) | platform code, no test touches the real OS window (as 011); attributes asserted by T31, rendering by kittest T32–T36 |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| Store gate (G1) | a secret written only on one transition | every `PromptEffect::Store` construction: `grep -n "PromptEffect::Store {" crates/core/src/password_prompt/mod.rs` → 1 (`connected()`); every `creds.set` / `store.set` in `crates/agent/src` → `settings_worker.rs` (Settings `Set`/`Move`, new `store_password`) | T04 table, T04b proptest (1024 cases), T57 |
| Return/Escape consumption (D13) | a key rule over focus targets | every focusable control of the dialog (field, checkbox, Connect, Cancel, none) × {Return, Escape, Space, Shift+Return}; the Settings window's own prompt keys unchanged (011, not in scope) | T33 |
| Two openers of one dialog (F1) | two event paths with one effect | `AskPassword` sources: `grep -n "Effect::AskPassword(" crates/core/src/ui_model/mod.rs` → 3 (outcome `NoPassword`, `attempt_on_state`, `on_reconnect`); `PromptState::reopen_failed` callers → 2 (`open` own AuthFailed, `on_state`) | T21, T22, T24, T43 |
| `ConnectOutcome` gained `NoPassword` | exhaustive matches over an enum | `grep -rn "ConnectOutcome::" crates` → `connect.rs` (`outcome_kind`), `ui_model/mod.rs`, `password_prompt/mod.rs`, tests: each match lists it (compiler-checked) | T20, T30 |
| `Notice::NoSavedPassword` removed | dead status text | `grep -rn "NoSavedPassword\|No saved password" crates docs/01-technical-specs` → none left in code (log kind `no_saved_password` kept) | T27, T56 |
| Second egui window | per-window routing in the tray | `window_event`, `user_event` AccessKit, `about_to_wait` repaint, `finish`, `apply_*_wish` each handle both slots | read check; T31 |
| `capture_logs` personal data | new log lines | `grep -n "tracing::" crates/core/src/password_prompt/mod.rs crates/core/src/ui_model/mod.rs crates/agent/src/runtime/settings_worker.rs crates/agent/src/ui/controller.rs` (new lines): fields `event`, `profile_id`, `cause`, `reused`, `reason`, `outcome`, `error` only | T48 (field sets + absence of PW / username / name / server) |

## Notes

| line | cleared by |
| --- | --- |
| `password_prompt/mod.rs` "[`PromptEffect::Store`] is built in exactly one place" | T04, T04b (+ mutation red) |
| `password_prompt/mod.rs` transitions table "(closed; every pair not listed changes nothing …)" | T08 (every phase × msg × `TunnelState` variant) |
| `password_prompt/mod.rs` "Log lines (closed fields) … No name, username or typed text." | T48 |
| `prompt_view.rs` "takes every Return and Escape key press without modifiers … whatever has focus" | T33 (5 focus targets × 2 keys, Shift+Return, Space) |
| `prompt_view.rs` "after each frame its undo history is cleared" | T35 |
| `ui_model/mod.rs` "[`Effect::AskPassword`] has exactly three sources" | T20–T22 (+ grep in Class sweep) |
| `ui_model/mod.rs` user-attempt clearing list | T21 rows |
| `ui_model/mod.rs` "every Profile item that would connect or disconnect and the `Disconnect` item are disabled" | T23 |
| `ui_model/text.rs` `save_note_text` closed table | T25 |
| `settings_worker.rs` "`set` … only while Profile `id` is listed … (else `Skipped`, no Keychain call)" | T57 |
| `controller.rs` module paragraph (Quit drops the prompt; nothing is stored) | T53 |
| code change beyond the plan | `Effect::AskQuit` with a choice other than `Cancel` drops the prompt at once (not only at `Exit`): `Disconnect and Quit` waits for the Tunnel, and a `Connected` in that wait must store nothing (§4c "Agent quits with the dialog open → dropped, nothing stored"); T53 |
| for the orchestrator | the worktree has your uncommitted `012-log-orch.md` row; I did not stage it. `merge-dev` paths overlap this diff in `controller.rs`, `tray.rs`, `runtime/mod.rs`, `settings_view.rs`, `lib.rs`, `menu_flow.rs`, `settings_worker.rs` (tests): expect conflicts where 021 added its own `UiMsg` variants, worker messages and window/tray code |
| plan Test table | every row `pass @acfac73` (T58 = 011's settings_view tests in the lib run; 010 row = `reconnect_flow` binary) |

## Final runs on merged HEAD (mode: final-runs)

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` → continue | 0 | a13aaf4 |
| `make x CMD="cargo clippy -p agent -p ocui-core --all-targets -- -D warnings && cargo fmt --all -- --check && cargo nextest run -p agent -p ocui-core --no-fail-fast"` (506 passed) | 0 | a13aaf4 |
