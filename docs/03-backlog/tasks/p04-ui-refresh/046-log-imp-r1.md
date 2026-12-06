# 046 — implementation, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core && cargo nextest run -p agent --lib --test app_settings_worker --test settings_flow --test menu_flow --test build_config --test hotkey_flow --test launch_flow --test trusted_flow --no-fail-fast"` | 2 (fmt, clippy: 0; ocui-core 1057/1057 pass; agent 365/370: the 5 failures are the Not run rows 3–4) | 1c2c727 |
| red check: `after_kept` short-circuited → `cargo nextest run -p ocui-core dock_tests` | 3 of 7 failed (T22–T24), restored | 59cae90 (working tree) |
| red check: `scroll_to_me` removed → `cargo nextest run -p agent --lib -E 'test(saved_row_scrolled)'` | failed, restored | 18a5763 (working tree) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, origin/dev not moved) | c9e1ecf |
| `node scripts/claims-scan.mjs` | 0 (56 lines; see Notes) | 1c2c727 |
| `make security` | 2 (`.security-db/advisory-db/.git` missing) | 1c2c727 |
| `make x CMD="cargo update --workspace --manifest-path crates/it/Cargo.toml"` (only `agent` and `ocui-core` 0.1.1 → 0.1.3, the workspace versions of release 0.1.3; origin/dev's lock is stale the same way) | 0 | 00039400 |
| `make x CMD="cargo fetch --locked --manifest-path crates/it/Cargo.toml"`; root `cargo metadata --locked` | 0; 0 (root Cargo.lock needed no change) | 00039400 |
| `make security-db` | 0 | 00039400 |
| `make security` (1st) | 2: semgrep: 2 `unsafe` lines in `platform/dock.rs` not right after their `nosemgrep` note (fmt had wrapped them); gitleaks (commits): 2 findings | 00039400 |
| `make x CMD="cargo fmt --all && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --lib -E 'test(dock::)'"` after the fix | 0 (2/2 pass) | ca6fd310 (working tree) |
| `make security` (2nd) | 2: semgrep `No issues found`; osv, cargo-deny, cargo-audit, gitleaks (working tree) clean; only `gitleaks (commits)` fails: commits `99aad107` (`packaging/brew-lock.txt:31`) and `4202a34d` (`scripts/tests/release-brew-lock.test.mjs:259`), `generic-api-key` on Homebrew bottle `stoken` lines; both only on `origin/task/034.05-lock-bundled-homebrew-versions` (`git merge-base --is-ancestor` → not in this branch's HEAD, not on origin/dev); `gitleaks git` scans every local ref | ca6fd310 |

| files edited |
| --- |
| `crates/core/src/dock/{mod.rs,tests.rs}` (new), `crates/core/src/lib.rs` |
| `crates/core/src/settings/{mod.rs,codec.rs,codec_tests.rs}`, `crates/core/tests/app_settings_store.rs` |
| `crates/core/src/settings_model/{dock.rs,dock_tests.rs}` (new), `{mod.rs,launch.rs,text.rs,tests.rs}` |
| `crates/agent/Cargo.toml`, `crates/agent/src/{lib.rs,keys.rs,app_settings.rs}`, `crates/agent/src/platform/{dock.rs (new),macos.rs,mod.rs,reopen.rs}`, `crates/agent/src/runtime/{mod.rs,settings_worker.rs}`, `crates/agent/src/ui/{controller.rs,settings_view.rs,tray.rs}` |
| `crates/agent/tests/{app_settings_worker.rs,settings_flow.rs,menu_flow.rs}` |
| `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`, `decisions/0016-…md` (status), `decisions/0018-unsafe-for-the-dock-menu-and-quit-event.md` (new, verbatim F1), `README.md`, `046-log-plan.md` (Test table status, Q3 text) |

## Not run

| what | why |
| --- | --- |
| 1 `make test` (final writing run, evidence report) | run level quick (`run-level-guard` hook refused it) |
| 2 `make security` exit 0 | its only remaining failure is `gitleaks (commits)` on two commits of task 034.05's branch (not in this branch); out of this task's scope (no allow-list or history change made) |
| 3 `agent platform::sso::tests::{closed_cell_spawns_nothing, dropping_the_child_or_closing_the_cell_kills_it, fake_records_exact_argv_env_and_user, refused_binary_shapes_start_nothing}` | they failed: `fake-openconnect missing … run the tests with --workspace` (a per-package run doesn't build the binary); module untouched by this task |
| 4 `agent::build_config perf_selftest_is_off_in_the_product` | it failed: needs the release build of the workspace (`cargo build --release … --target …`); untouched by this task |
| 5 Q1–Q4 human QA (Dock icon, Dock click, Dock menu, popover while Regular + ⌘W with the popover open, system Dock Quit) | AppKit behaviour; Finder launch only (lessons: menubar-launch-attribution) |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| new `SettingsMsg::SetShowInDock` | message-filter placement | the 6 filter fns (`busy`, `read_only`, `prompt`, `sheet`, `confirm`, `ends_recording`), compiler-exhaustive | T21 compares all 6 against `SetConnectOnLaunch` |
| new `SettingsEffect::FocusWindow` | effect handling | `git grep "SettingsEffect::CloseWindow"`: controller, settings_view test harness, core `tests.rs::jobs` | each handled; T22–T26, T30 |
| new `UiMsg::Reopen` | message routing | `git grep "UiMsg::Activate\|UiMsg::HotkeyPressed"`: controller `handle` (exhaustive), tray `user_event`, `popover_on_msg` (wildcard → Nothing) | tray maps it (T35); controller default = Menu |
| new `AppJob::SetShowInDock` | worker job arms | `git grep "AppJob::SetHotkey"`: worker `run`, `seq()` | T18 |
| `show_in_dock` field | builders keep the field | 6 `AppSettings` builders, worker jobs, `after_job` clean-up, `encode` | T16, T19, T15 |
| settings schema bump to 4 | tests pinning the schema | `git grep -E "schema_version = (3\|4)"` over crates tests/src: `codec_tests.rs`, `app_settings_worker.rs`, `core/tests/app_settings_store.rs` (`"4"` was unsupported, now `"5"`); `profile_store.rs` hits are `profiles.toml` (different file) | all updated |
| ⌘W close | window close paths | the 5 Agent window arms in `window_event` (otp, prompt, uninstall, trust, settings) | `window_commands_route` table over `DockWindow::ALL` |

## Notes

| line | cleared by |
| --- | --- |
| ADR 0018:8, :12, :16 (copied verbatim from F1) | ruled text of plan review r1 F1; behaviour: T11, T37, G4 logs in `platform/dock.rs::add_method` |
| ADR 0016:3 `superseded by 18 (the reopen target only; …)` | plan review r1 F2; T35 |
| spec v1:127 A6, requirements.md:108, :132 | not in this diff's code changes (orchestrator / spec rows) |
| `046-log-orch.md`, `046-log-rev-r1-plan.md`, `046-log-plan.md` lines | log text, not product claims; the plan's guard/limit rows are the tested G1–G4 / Known limits |
| `app.md:88` "switched to regular … while one of the five Agent windows … is open and Show in Dock is on" | T1, T3, T6 (`DockWindow` closed list, T9) |
| `app.md:89` "… send Quit through the popover's Quit path except for a logout, restart or shutdown" | T11 (closed list of 4 reasons; quit-all also counted, as ADR 0018 says), T37 |
| `dock.rs` module docs "each only when the class has none (else it logs `dock_method_exists`)" | by construction (`instance_method` check + `class_addMethod` return); AppKit-only, Known limit 5 |
| `keys.rs` "exactly ⌘ with `q` → `Quit`, … every other key or modifier set → `None`" | T36 `window_command_table` (default branch with ⌘⇧Q, ⌃Q, ⌘E, Escape, dead key) |
| `codec.rs` docs "each is read as version 4 … `show_in_dock = true`" | T12, T14 |

| other | note |
| --- | --- |
| deviation | `FakeDock` thread check (T8) proves the test thread only; main thread is by construction (T38) |
| deviation | plan step 9 named `settings_key_route`; built as `key_command(…, recording)` + `TrayApp::command_of` (same route, tested in `window_commands_route`) |
| deviation | AC5 through the controller (T31) uses the in-window validation refusal (empty server: no job, no `SaveRefused`); the store's `SaveRefused` path is T25 |
| Known limit 1 | root cause still not reproduced; QA §11 must confirm the window stays after Add profile |
| orchestrator | spec v1 §Architecture "No Dock icon" and the A6 Sections cell: human spec edit (from plan review notes) |
