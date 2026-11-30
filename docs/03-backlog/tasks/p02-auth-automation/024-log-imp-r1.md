# 024 — implementation log, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `cargo nextest run -p ocui-core` | 100 (833/834 pass; the one failure is pre-existing, see Notes N1) | d71d344 (same tree, committed after) |
| `cargo nextest run -p agent` | 100 (490/496 pass; the 6 failures are not in this diff, see Notes N2) | d71d344 (same tree) |
| `cargo nextest run -p agent --test hotkey_flow` | 0 (15/15) | d71d344 (same tree) |
| `cargo nextest run -p agent hotkey_recorder_accessible` | 0 | d71d344 (same tree) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 | d71d344 (same tree) |
| `cargo fmt --all --check` | 0 | d71d344 (same tree) |
| `cargo deny check licenses bans sources` | 0 | d71d344 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | d71d344 |
| `node scripts/claims-scan.mjs` | 0 | d71d344 |

| files edited (d71d344) |
| --- |
| `Cargo.toml`, `Cargo.lock`, `crates/agent/Cargo.toml`, `crates/core/Cargo.toml` |
| `crates/core/src/hotkey/{mod,rule,debounce,port,tests,rule_tests}.rs` (new), `crates/core/src/lib.rs` |
| `crates/core/src/settings/{mod,codec,codec_tests}.rs`, `crates/core/tests/app_settings_store.rs` |
| `crates/core/src/settings_model/{hotkey,hotkey_tests}.rs` (new), `settings_model/{mod,launch,tests}.rs` |
| `crates/core/src/ui_model/{mod,action,view}.rs`, `ui_model/hotkey_tests.rs` (new) |
| `crates/agent/src/keys.rs`, `crates/agent/src/platform/hotkey.rs` (new); `platform/{mod,macos}.rs`, `lib.rs` |
| `crates/agent/src/ui/{controller,tray,settings_view}.rs`, `runtime/{mod,settings_worker}.rs`, `app_settings.rs` |
| `crates/agent/tests/hotkey_flow.rs`, `tests/support/hotkeys.rs` (new); `tests/{build_config,app_settings_worker}.rs`; the 9 flow tests (`hotkeys:` field) |
| `docs/01-technical-specs/01-architecture/decisions/0011-global-hotkey-crate.md` (new), `docs/01-technical-specs/07-coding-standards/app.md` |
| `024-log-plan.md` (plan fix 2; Test table statuses) |

## Not run

| what | why |
| --- | --- |
| `make test` (final writing run, the evidence report) | run level quick: the run-level guard hook blocks it |
| the rest of `make security` (gitleaks, cargo audit, osv-scanner, semgrep) | run level quick; `cargo deny check licenses bans sources` ran (the new crate's licence check) |
| §11 human QA (a real Carbon registration, ⌘Q / ⌘H / ⌥⌘H reaching the recorder) | human-run (Known limits 3 and 9) |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| new `settings.toml` key | builder that drops a field | `with_default`, `with_connect_on_launch`, `without_default`, `with_trusted`, `with_disconnect_on_trusted`; every `AppJob` arm and `after_job` | all keep it (`..self`); `builders_keep_hotkey`, `every_app_job_keeps_hotkey` |
| codec version gate | key of a later version in an earlier file | v1 and v2 files × `toggle_hotkey` and the 023 keys | `version_key_sets`, `v2_keys_refused_in_v1` |
| new `MenuId` | closed id list | `parse`, `Display`, `on_click`'s no-op arm, `same_structure` | `menu_hint_and_ids` |
| new `SettingsMsg` / `SettingsEffect` variants | exhaustive filters | `busy_passes`, `read_only_passes`, `prompt_passes`, `sheet_passes`, `confirm_passes`, `ends_recording`, `tests.rs::jobs`, `settings_view` effect allow-list | compile-checked (no `_` arm); `other_messages_end_recording` |
| guard default branch | refusing default | `keys::record_input` `_ => Unsupported`, `map_error` `_ => Unavailable`, `Shortcut::parse` | `record_input_table`, `error_map`, `parse_table` + proptests |
| unregister only what is registered | registration state | `sync_hotkey`, `shutdown` | both check `HotkeyStatus::Registered`; `failed_registration_shows_unavailable`, `retry_after_recording`, `shutdown_unregisters` |
| duplicate AccessKit label `Clear` | ambiguous a11y label | the fingerprint row's `Clear`, the recorder's `Clear` | the recorder's is labelled `Clear shortcut`; `hotkey_recorder_accessible` |

## Notes

| line | cleared by |
| --- | --- |
| ADR 0011: "its media-key path (a `CGEventTap`) never runs" | by construction: only `Key` values reach `code_of` / `hot_key` (exhaustive match over the 77-key enum, no media key); `every_key_and_mod_set`, `code_and_accelerator` |
| ADR 0011: "macOS reports a combination as taken only when another app holds it through Carbon" | Known limit 2 (task doc §8, DF4), referenced in the same sentence |
| `HotkeySection` docs: Record / Clear / Save rule table | `refused_in_model` (view flag == `allowed(op)` per state) |
| `ui_model` docs: blocked-item list | `blocked_table` |
| controller docs: "not retried until the wanted value changes" | `failed_registration_shows_unavailable` (second Tick: no call), `retry_after_recording` |

| note | for |
| --- | --- |
| N1 pre-existing: `ocui-core::boundaries core_has_no_os_or_runtime_dependency` fails on `quick-xml` (added to core by task 033; its allow-list was not updated). Not touched by this diff. | orchestrator (a follow-up for 033's guard) |
| N2 not in this diff: `platform::sso::tests::*` (4) need the workspace run for `fake-openconnect` (`test-uses-bins`); `profiles::tests::menu_profiles_outcomes` and `profiles_startup::agent_start_logs_profile_load_failure_without_values` fail on the 1 MiB+1 `profiles.toml` case in this environment; `profiles.rs` is unchanged | orchestrator |
| Deviation: egui's bundled font has no ⌃ ⌥ ⇧ ⌘ ⌦ arrow glyphs (the harness panics on them; probed in a scratch test). The Settings field shows `Ctrl+Opt+Cmd+V` (`Shortcut::label`, `Key::label`: `Up`, `Fwd Del`, `Page Up`, …), not `⌃⌥⌘V`. The refusal texts say `Add Command, Option or Control to the shortcut` and `Shift alone is not enough — add Command, Option or Control`. The menu's key-equivalent hint (AppKit) still draws the symbols. The words for VoiceOver are unchanged (`Control Option Command V`). | plan _Texts_ and T19 / T27 text superseded by the code; no task doc sentence names the symbols |
| The recorder's `Clear` button has the AccessKit label `Clear shortcut` (the fingerprint row already has a `Clear`) | reviewer |
| The controller unregisters only while the status is `Registered` (a failed registration is not unregistered), at sync and at shutdown | reviewer (refines D5) |
| The debounce runs before the recording check (D8); a press while recording is recorded as the stored shortcut | reviewer |
| Quit-waiting rows of PF1 are built with a busy Tunnel only (a Quit wait needs one); `Idle` + Quit wait is not reachable | reviewer (T11f) |
| Task doc §8 Known limits should also gain the font note: "The Settings field writes modifiers as words (`Ctrl+Opt+Cmd+V`): egui's bundled font has no ⌃ ⌥ ⇧ ⌘ glyphs." | orchestrator (doc fix) |

## Round 1, addendum (coordinator: security run, known failures)

| command | exit | SHA |
| --- | --- | --- |
| `make security-db` | 0 | 6fb60b5 (code unchanged since d71d344) |
| `make security` | 2: only `gitleaks (commits)` failed = known (KF-015); gitleaks working tree, cargo audit (both lockfiles), cargo deny, osv-scanner and semgrep passed | 6fb60b5 |
| `git branch -a --contains bd573f6 / 16d8f7b / 1dbdc1a`; `git merge-base --is-ancestor <c> HEAD` | 0 | each is on `task/030-…` only; none is in this branch's history |
| `cargo nextest run --workspace -E 'package(agent) & test(/platform::sso::tests::/)'` | 0 (4/4) | 6fb60b5 |
| `cargo nextest run -p agent --test profiles_startup` in a scratch worktree at `origin/dev` bfc9f99 | 100: `agent_start_logs_profile_load_failure_without_values` fails there too → new row KF-016 | bfc9f99 |
| `node scripts/claims-scan.mjs` | 0 (code/doc lines as in _Notes_; the rest are task-log lines) | 6fb60b5 |

| not run / known | why |
| --- | --- |
| `make test` | on the quick run level's never-run list |
| `boundaries::core_has_no_os_or_runtime_dependency` | known (KF-003) |
| `profiles::tests::menu_profiles_outcomes` | known (KF-005) |
| `profiles_startup::agent_start_logs_profile_load_failure_without_values` | known (KF-016, added in this commit) |
| `platform::sso::tests::*` (4) | pass when run with `--workspace` (it builds `fake-openconnect`); not failures |

| note | for |
| --- | --- |
| Task doc §8 Known limit 12: "The Settings field writes the shortcut with words for the modifiers (`Ctrl+Opt+Cmd+V`) and the refusal texts name Command, Option, Control and Shift: egui's bundled font has no ⌃ ⌥ ⇧ ⌘ glyphs. VoiceOver reads the words (`Control Option Command V`); the menu's key-equivalent hint, drawn by AppKit, shows the symbols." | orchestrator |
