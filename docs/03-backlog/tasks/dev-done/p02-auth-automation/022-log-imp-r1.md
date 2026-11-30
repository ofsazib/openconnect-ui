# 022 — implementation round 1

run: quick · mode: build · plan review: passed (`022-log-rev-r1-plan2.md`) · first pass: partial (origin/dev moved) · after the orchestrator's merge d869275: green

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 13b4f6f |
| `make x CMD="cargo nextest run -p ocui-core --no-fail-fast -E 'test(/settings::\|launch::\|default_tests\|ui_model::\|settings_model::/) \| binary(app_settings_store)'"` | 0 (117 passed) | 13b4f6f + uncommitted (became 506913b) |
| `make x CMD="cargo clippy -p ocui-core --all-targets --all-features -- -D warnings"` | 0 | 13b4f6f + uncommitted (became 506913b) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'test(first_state_taken) \| binary(settings_flow) \| binary(menu_flow) \| binary(reconnect_flow) \| binary(settings_worker)'"` | 0 (68 passed) | 506913b + uncommitted (became 2f37317) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(app_settings_worker)'"` | 0 (6 passed) | 2f37317 + uncommitted (became 82a9eaa) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(launch_flow)'"` | 0 (12 passed) | 2f37317 + uncommitted (became 82a9eaa) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'test(/ui::settings_view::/)'"` | 0 (17 passed) | 82a9eaa + uncommitted (became 5b3af7e) |
| `make x CMD="cargo fmt --all"` | 0 | 82a9eaa + uncommitted (became 5b3af7e) |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | 82a9eaa + uncommitted (became 5b3af7e) |
| `node scripts/claims-scan.mjs` | 0 (67 lines) | 18ecc09 |
| `node scripts/merge-recheck.mjs --pre-review` | `merge-dev` | 18ecc09 |
| `make x CMD="cargo build --workspace --all-targets"` (after merge d869275) | 101 → 0 after the fixes below | d869275 + uncommitted (became b2efb6f) |
| `node scripts/merge-recheck.mjs --pre-review` | `continue` | b2efb6f |
| final: `make x CMD="cargo fmt --all --check"` | 0 | b2efb6f (clean tree) |
| final: `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | b2efb6f (clean tree) |
| final: `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'test(/settings::\|launch::\|ui_model::\|settings_model::\|ui::settings_view::\|runtime::reconnect::\|runtime::settings_worker::\|profile::codec::\|app_settings::\|profiles::/) \| binary(app_settings_store) \| binary(app_settings_worker) \| binary(launch_flow) \| binary(settings_flow) \| binary(menu_flow) \| binary(reconnect_flow) \| binary(settings_worker) \| binary(password_prompt_flow) \| binary(profile_store)'"` | 0 (315 passed) | b2efb6f (clean tree) |
| `make security-db` (fresh worktree setup) | 0 | b2efb6f |
| final: `make security` | 0 | b2efb6f (clean tree) |
| `node scripts/claims-scan.mjs` | 0 (73 lines) | b2efb6f |

Files edited: `crates/core/src/{lib.rs, launch.rs, launch_tests.rs, settings/{mod,codec,codec_tests,store}.rs, profile/codec.rs (4 helpers pub(crate)), ui_model/{mod,text,default_tests}.rs, settings_model/{mod,text,launch,default_tests,tests}.rs}`, `crates/core/tests/app_settings_store.rs`, `crates/agent/src/{lib.rs, main.rs, app_settings.rs, profiles.rs, runtime/{mod,reconnect,reconnect_tests,settings_worker}.rs, ui/{controller,tray,settings_view}.rs}`, `crates/agent/tests/{app_settings_worker,launch_flow}.rs` (new), `crates/agent/tests/{menu_flow,reconnect_flow,settings_flow,settings_worker}.rs` (new `ControllerDeps` / `spawn` arguments), `docs/01-technical-specs/{01-architecture/architecture.md, 01-architecture/openconnect-ui-technical-specification-v01.md, 05-security/threat-model.md}`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| egui's bundled fonts (Ubuntu-Light, egui-icons) have no U+2605 | a text glyph drawn in the Settings window | every new egui text: `CONNECT_ON_LAUNCH`, `MAKE_DEFAULT`, `connects_on_launch`, `settings_not_saved`, `settings_unreadable` | `★` painted as a shape (`default_star`); T28 renders every new text in the harness (missing glyph panics) |
| `SettingsEffect` / `SettingsMsg` gained variants | exhaustive matches over them | `grep -rn "SettingsEffect::LoginItem" crates` → `controller.rs`, `settings_model/tests.rs::jobs`, `settings_view.rs` harness; the four filters | each placed (compile-checked); G4 test `new_messages_in_the_filters` |
| `UiMsg` gained variants | matches over `UiMsg` | `controller.rs::handle` (exhaustive), `tray.rs` (`!= UiMsg::Tick` only) | placed |
| new checkbox in the General section | tests that count the window's checkboxes | `grep -rn "Role::CheckBox" crates/agent/src/ui/settings_view.rs` → `import_sheet_controls_labelled` | expectation updated to the three window checkboxes |
| `SettingsWorker::spawn` / `ControllerDeps` signature | every caller | `grep -rn "SettingsWorker::spawn\|ControllerDeps {" crates` → controller, tray, 3 flow tests, settings_worker test | updated |

## Notes

| item | note |
| --- | --- |
| deviation | `SettingsStoreError` / `AppJobError` have no `Encode` variant: `encode` builds the text itself and cannot fail. |
| deviation | `AppSnapshot.answered` is `Option<AppSeq>`; the write's failure is `AppSnapshot.error` (one field for app jobs and clean-ups). |
| deviation | The Settings row's `★` is painted (egui's bundled fonts lack the glyph; the plan's check looked at `emoji-icon-font.ttf`, which this build doesn't load). AccessKit role `Image`, label `default`. The menu `★` is AppKit text. |
| deviation | `LaunchRule::on_first_state` / `on_tick` return `Decision` (not `Option<Skip>`); same table. Module `ocui_core::settings_model::launch` holds `DefaultSection`. `Make Default` sits after `Save` / `Revert` (tab order of T48 unchanged). |
| T14 | added a `GaveUp` row (connects) and a quitting test. |
| N3 | with the tick before each message, a first state handled at exactly `start + 60 s` is late in the app (rule alone: in time, T11). |
| claims list | the 67 lines are the plan's and review logs' (cleared by their Test table rows) and `threat-model.md:39` (pre-existing control text; the diff adds only `settings.toml` to the list of tampering targets, covered by G1 / T3–T7). Rust doc comments added: the closed tables in `launch.rs`, `settings/codec.rs`, `settings/store.rs`, `settings_worker.rs`, `controller.rs`, `ui_model/mod.rs`, `settings_model/{mod,launch}.rs` — each cleared by T1–T31 named in the plan. |
| merge d869275 (012 + 014) | verified the 7 textual resolutions; fixed: `launch.rs` `Suspended` first state → not running (`WaitingPolicy`, the policy decides); driver `policy_active` now an exhaustive match: `Waiting`, `Attempting`, `Suspended`, `Resuming`, `Offline` → `true`, `Idle`, `GaveUp` → `false`; `UiModel::on_launch_connect` takes `Up(Idle \| Exited \| Suspended)` and only a reconnect view of none / `GaveUp` (closed list; `Offline` and `Suspended` views refuse); `#[cfg(test)]` restored on `mod prompt_tests` (lost in the merge); `d.deps.sink` in the driver; `suspend_wait` / `monitors` / `app_settings` / `settings_repo` in the `DriverDeps` / `ControllerDeps` literals (`reconnect_tests`, `launch_flow`, `password_prompt_flow`); the first-state report moved to `send_first_taken` (driver loop line cap). |
| 012 interaction | the launch connect is `on_click`, so it sets 012's user attempt (`launch_connect_sets_the_user_attempt`: `AuthFailed` after its `Connecting` → `AskPassword`) and is refused while the prompt is open (T14 row `password prompt open`, log `not_idle`). A start state `Exited{AuthFailed}` (policy `GaveUp`) now opens 012's prompt first (its third source), so the launch connect is refused and the prompt's `Connect` is the way on (`gave_up_auth_failed_at_start_opens_the_prompt`); T21c now uses `CertMismatch` (no prompt) → one launch Connect. |
| new test rows | `launch_tests::first_states` + `Suspended` (not running); T14 + `suspended` (connects), `reconnect offline`, `reconnect suspended view`, `password prompt open` (refused); T31 + `Suspended` first state of a known Profile → `true`; `launch_flow`: `suspended_at_start_resumed_by_policy` (only the policy's Connect, `policy_resuming`), `suspended_unknown_profile_launch_connects`. |
| for the orchestrator (done) | merge origin/dev (012 touches `controller.rs`, `settings_worker.rs`, `connect.rs`, `ui_model`); expected conflicts: `ControllerDeps` fields, `UiMsg` variants, `SettingsEffect` matches, `ui_model` view label loop. Then a _Final runs_ spawn. |

## Commands run — after the orchestrator's merge 86e06fa (013, 015, 018, 019, 020, 025, 026)

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo build --workspace --all-targets"` | 101 → 0 after the fixes below | 86e06fa + uncommitted (became a15a7e7) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(launch_flow)'"` | 0 (17 passed) | 86e06fa + uncommitted (became a15a7e7) |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | f732685 (clean tree) |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'test(/launch::\|ui_model::\|settings_model::\|ui::settings_view::\|runtime::reconnect::\|runtime::settings_worker::/) \| binary(launch_flow) \| binary(trust_flow) \| binary(otp_flow) \| binary(totp_flow) \| binary(password_prompt_flow) \| binary(settings_flow) \| binary(menu_flow) \| binary(reconnect_flow) \| binary(settings_worker) \| binary(app_settings_worker) \| binary(app_settings_store)'"` | 0 (392 passed) | f732685 (clean tree) |
| stress: `cargo nextest run -p agent -E 'binary(trust_flow) \| binary(otp_flow) \| binary(totp_flow) \| binary(menu_flow) \| binary(password_prompt_flow) \| binary(settings_flow)'` × 12 (after the `FirstStateTaken` drain) | 11 × 0, 1 × 100 (`totp_flow::keychain_errors_open_dialog` timeout, see Notes) | a15a7e7 − 1 file (uncommitted) |
| same stress on a detached origin/dev (df68315) worktree × 25 | 24 × 0, 1 × 100 (same test, same timeout) | df68315 |
| `node scripts/claims-scan.mjs` | 0 (76 lines) | f732685 |
| `node scripts/merge-recheck.mjs --pre-review` | `merge-dev` (origin/dev at 0574625, task 016: `crates/it/**`, `scripts/{it.sh,app-security.sh,lib/dockerfile-pins.mjs,tests/*}`, `tests/it/**`, `Cargo.toml`, `Makefile`, `.gitignore`, `.gitleaks.toml`) | a15a7e7 |

Files edited: `crates/core/src/{launch.rs, launch_tests.rs, settings_model/{mod,default_tests}.rs, ui_model/default_tests.rs}`, `crates/agent/src/{runtime/{reconnect,reconnect_tests}.rs, ui/{controller,settings_view}.rs}`, `crates/agent/tests/{launch_flow,trust_flow,otp_flow,totp_flow,password_prompt_flow,settings_flow}.rs`, `022-log-plan.md` (Test table T10, T14, T22, T31, T32, new T32b; Known limit 5; Self-review row 4).

## Not run — after merge 86e06fa

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final writing run, `make security` | `merge-recheck --pre-review` → `merge-dev` (origin/dev moved to 0574625); a _Final runs_ spawn runs them on the merged HEAD |

## Class sweep — after merge 86e06fa

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `TunnelState::AwaitingOtp` (018) unclassified by the launch rule | exhaustive matches over `TunnelState` in 022 code | `launch.rs::on_first_state` (compile error, fixed); `UiModel::on_launch_connect` (`matches!` closed list: `Idle \| Exited \| Suspended` → `AwaitingOtp` refused); driver `state_profile` (dev already lists it); driver `first_taken` matches policy `State`, not `TunnelState` | `launch_tests::first_states` + `AwaitingOtp` (running); T14 row `awaiting otp (task 018)` → `[]`; T31 row `AwaitingOtp` first → `policy_active: false`; T22 + `AwaitingOtp(Work)` with a `tunnel_running` line |
| new `ControllerDeps` fields (022 `app_settings` / `settings_repo`; dev `notifier` / `totp_clock` / `launcher` / `sso_deadline`) and `Desktop` methods (013) | every `ControllerDeps {` literal and `impl Desktop` in tests | `grep -rn "ControllerDeps {\|impl Desktop for" crates/agent/tests` → launch_flow, trust_flow, otp_flow, totp_flow (others already had both) | each filled; compile-checked |
| `UiMsg::FirstStateTaken` (022) in dev's new flow tests that read the next message strictly (`totp_flow::request_at` asserts `next()` is `OtpRequested`: failed with `FirstStateTaken { policy_active: false }` in `send_outcomes`) | flow-test harnesses that pump only to the first `State` | `grep -n "pump_until(\|m\| matches!(m, UiMsg::State(_)))" crates/agent/tests` → harness starts of totp_flow, otp_flow, password_prompt_flow, settings_flow, trust_flow (menu_flow / reconnect_flow: helper methods, not the start) | each harness now also pumps to the one `FirstStateTaken` (always sent after the first `State`); stress above: no `FirstStateTaken` panic in 12 runs |
| 022's `launch_controls_follow_view` clicked `Make Default` below the fold after 025/026 grew the editor | settings_view tests that click editor controls in the default-size harness | `grep -n "\.click()" crates/agent/src/ui/settings_view.rs` in 022's tests (T28 renders only; T29 `launch_controls_follow_view` clicks) | T29 on dev's `harness_sized(.., 1400)` |
| clippy `too_many_lines` after the merge (`SettingsState::update` 101, `reconnect_driver` 103, `Controller::new` 111, `Controller::handle` 111) | functions both sides grew | the four named by clippy | extracted `on_delete_clicked`, `report` (view + `FirstStateTaken` send), `start_monitors`, `launch_rule`, `on_first_taken`, `on_app_settings`, `on_notice`; behaviour unchanged (same tests pass) |

## Notes — after merge 86e06fa

| item | note |
| --- | --- |
| decision: `AwaitingOtp` first state | openconnect runs and waits for a code (a Tunnel mid-connect), so it is `TunnelRunning` like `Connecting`: `Skip(TunnelRunning)`, no launch connect; 018's dialog / 019's auto answer handle that Tunnel. The driver reports `policy_active: false` for it (no drop), irrelevant since the rule is already done. Module table and `Skip::TunnelRunning` doc updated. |
| 013 interaction | the launch connect is the click path, so an unpinned Default Profile probes first and opens the trust dialog (T32b, password and SSO rows); no `Connect` before the user trusts. `launch_flow`'s Profiles are now pinned (`PIN`) so its existing rows still see a direct `Connect` (013: a pinned Profile needs no probe). |
| 018 / 019 interaction | a launch connect that is asked for a code goes through 018 / 019 exactly as a click (same `Effect::Connect` path; their own flow tests cover it); not duplicated. |
| 020 interaction | §8 SSO at launch now tested (T32): pinned SSO Default Profile → launcher entered once, status `Signing in to Work in your browser…`, no `Connect` frame, one `launch_connect` line. |
| merge resolutions verified | the 9 files listed by the orchestrator: all compile; `on_tunnel_state` order (019 `auto.on_state`, then launch `on_first_state` on the first state, then `drive`) kept; `next_deadline` = min(model, otp, launch) (only re-indented by fmt); `WorkerMsg::Job(Box<Job>)` arm runs then `app.after_job`; settings_view harness allows `SettingsEffect::App`; `rows()` used by `view()`. |
| pre-existing race (for the orchestrator) | `totp_flow::keychain_errors_open_dialog` times out in `done()` about 1 run in 12–25, on origin/dev too (1/25 at df68315, without any 022 code): `totp_task`'s `TotpDone` (fast `Unavailable` path) can arrive before the fake Helper's `State(AwaitingOtp)`, so `request_at`'s `state()` pump consumes it and `done()` waits forever. Task 019's test, outside this task's scope; not changed here. |
| doc issue (task doc, not edited) | task doc §8 Known limit 5 ("prompts … arrive when those tasks hook `connect_task`") is stale: 012/013/018/020 are all on dev; the plan's Known limit 5 now says so (T21c, T32b, T32). |
| claims list | 76 lines; new since b2efb6f: none outside the plan / review logs; the changed sentences are `launch.rs` module table row and `Skip::TunnelRunning` doc (cleared by `launch_tests::launch_rule_table` with the `AwaitingOtp` row) and the plan rows above (each its test). |
