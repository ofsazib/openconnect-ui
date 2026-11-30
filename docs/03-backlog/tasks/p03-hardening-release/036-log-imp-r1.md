# 036 — implementation log, round 1

run: quick · mode: build · plan: `036-log-plan.md` (plan fix 2 at `5ef3316`) · code commits `a42dd50`, `a8acd52`

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`: dev changed only docs paths) | a42dd50 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent -p cli --all-targets --all-features -- -D warnings && cargo check -p cli -p agent -p ocui-core --all-targets --no-default-features && cargo build -p helper -p ocui-test-support --bins && cargo nextest run -p ocui-core -p agent -p cli --no-fail-fast -E 'not (<KF-003, KF-018, KF-005, KF-016, perf_setup_errors>)'"` | 0 (1446 passed, 5 skipped) | c04c882 (code at a8acd52; c04c882 adds only the plan's status column) |
| same, at the first code commit (with `perf_setup_errors` included) | 2 (1446 passed, 1 failed: `perf_setup_errors`, see _Not run_) | a42dd50 |
| `make x CMD="cargo nextest run -p agent --test perf_check perf_setup_errors"` (alone) | 0 | a42dd50 |
| `make security-db` | 0 | a42dd50 |
| `make security` | 2: only `gitleaks (commits)` → commit 847d4e6 (KF-017); cargo audit, cargo deny, osv-scanner, semgrep, gitleaks (working tree) clean | a8acd52 |
| `make security` (before the fix) | 2: semgrep `current-exe` in `controller.rs` → fixed in a8acd52 (display only, `nosemgrep` with reason) | a42dd50 |
| mutation: row 2b of `on_cli_disconnect` disabled | test `disconnect_with_a_pending_click_is_an_atomic_busy` FAIL (red seen), restored | before a42dd50 |
| mutation: control-socket uid check disabled | test `other_uid_is_refused_before_reading` FAIL (red seen), restored | before a42dd50 |
| `node scripts/claims-scan.mjs` | 0 (list, see _Notes_) | a8acd52 |

| files edited | |
| --- | --- |
| new | `crates/core/src/control/{mod,session,watch,install,tests}.rs`, `crates/core/src/ui_model/{cli,cli_tests}.rs`, `crates/agent/src/runtime/control.rs`, `crates/agent/src/platform/codesign.rs`, `crates/agent/tests/{control_socket,control_flow}.rs`, `crates/cli/**`, `docs/01-technical-specs/01-architecture/decisions/0014-cli-reuses-the-agent-library-for-xpc.md` |
| changed | `Cargo.toml`, `Cargo.lock`, `crates/core/src/{lib.rs,ipc/mod.rs,ipc/peer.rs,ui_model/mod.rs,settings_model/mod.rs,settings_model/text.rs,history/tracker_tests.rs,reconnect/tests.rs}`, `crates/agent/{Cargo.toml,src/platform/mod.rs,src/runtime/mod.rs,src/runtime/link.rs,src/ui/controller.rs,src/ui/settings_view.rs,src/ui/tray.rs,tests/build_config.rs,tests/bundle_check.rs,tests/support/packaging.rs}`, `packaging/{bundle.sh,check-bundle.sh}`, `README.md`, `docs/01-technical-specs/{01-architecture/architecture.md,01-architecture/openconnect-ui-technical-specification-v01.md,07-coding-standards/app.md}`, `docs/03-backlog/known-failures.md` (KF-018), `036-log-plan.md` (status column) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `ocui-core boundaries core_has_no_os_or_runtime_dependency` | known (KF-003) |
| `ocui-core boundaries test_support_depends_only_on_its_closed_list` | known (KF-018, added here: fails on `origin/dev` by construction — `block2` in `crates/test-support/Cargo.toml`, not in the test's list; 036 touches neither; dev task 039 covers it) |
| `agent profiles::tests::menu_profiles_outcomes` | known (KF-005) |
| `agent::profiles_startup agent_start_logs_profile_load_failure_without_values` | known (KF-016) |
| `agent::perf_check perf_setup_errors` (in the batch) | load-sensitive flake, not a race test: failed twice in the 1447-test batch (66–73 s, stub timing), passed alone (41 s) at a42dd50; 036 changes neither `scripts/app-perf.sh` nor `perf_check.rs`. Not yet in known-failures: orchestrator to decide on a row |
| `make security` exit 0 | `gitleaks (commits)` finds only commit 847d4e6 on `task/031-…` (KF-017); every other scanner is clean |
| x86_64 `cargo check` (`scripts/check-x86.sh`) | not in the quick Runs list; no arch-specific code added |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| plan2 F1 (refusal after partial effects) | first-match refusal tables must refuse before any effect | `on_cli_connect` (restores a model snapshot when the click gives anything but `[Connect(p, c)]`), `on_cli_disconnect` (row 2b before every effect row), `UiModel::on_trusted_disconnect` (existing: `frozen_by` before `start_click`), `on_launch_connect` (existing: checks before `on_click`) | T-D1i, T-D1j (`disconnect_with_a_pending_click_is_an_atomic_busy`: effects `[]`, `Debug` + `view` snapshot equal), `cli_connect_table` (snapshot equal on every refusal), `cli_connect_default_branch_refuses_unlisted_click_results` |
| new peer guard (uid, signature) | per-connection peer checks before reading | Helper socket (030, unchanged), Helper XPC (030.01, unchanged), `ocui`'s own check of the Agent socket's uid (F2 row 7) | `other_uid_is_refused_before_reading`, `unreadable_uid_is_refused`, `signature_check_refusals`, `changed_or_unreadable_token_is_refused`, `agent_of_another_uid_is_refused` |
| new frame decoder | decoders of outside input refuse malformed / oversize / unknown | `decode_request` (Agent side), `decode_reply` (ocui side), frame lengths both sides | `hostile_request_bodies_are_refused`, `hostile_replies_are_refused`, `hostile_frames_are_refused`, `hostile_replies_are_bad_reply`, `round_trip` (proptest) |
| socket file lifecycle | a file removed at quit must be the one bound | Helper socket removal (030, its own rule), `BoundSocket::remove_if_ours` on `Effect::Exit` and `Controller::shutdown` | `removal_only_of_our_socket`, `quit_removes_the_socket`, `two_overlapping_connects_start_one` (shutdown) |
| slot hold | per-frame deadline until the command | every pre-command read (`read_frame` under `timeout`), reply writes (`write_reply` under `timeout`), the `TooManyClients` write | `stalled_clients_time_out` (5 shapes + 4 stalled then a real `Hello`) |
| G7 dependents | `agent` dependents closed list | `build_config.rs` dependents loop now names `agent` (dev self-entry) and `cli` (normal, no feature), default refuses | `perf_selftest_is_off_in_the_product` |
| shell text in the Settings row | allow-list, never escape | `ln_command` only | `ln_command_table` (`"`, `$`, `` ` ``, `\`, `!`, `'`, `é`, tab, `\n`, `\u{1}`, `~`, `*` → `None`) |

## Notes

| item | note |
| --- | --- |
| Plan deviations | T-H1's text is `Connected · Work · 10.0.0.2 · up 1h 2m` (the menu's `uptime_text`, minutes), not `… 1h 2m 3s`. `Effect::CloseUserPrompts` carries no Profile id (the plan wrote `(p)`). `ReconnectView` has no `Resuming` variant (a driver state only): the rows list `Waiting` / `Offline` / `Attempting` / `Suspended`. `HelperEndpoint::test_service` is not `cfg`-gated: `build_config.rs` refuses attributes on pinned methods; its one caller is `ocui`'s debug-only `--test-mach-service`, and it holds the libxpc connector (G7 holds). Crate module for the Agent link is `app_link.rs` (a module named `agent` would clash with the `agent` crate). T-UT1 uses a reply sink that refuses every reply (no full-channel fake). T-LG1 asserts the server's lines; the controller's new lines (`cli_connect`, `cli_disconnect`, `control_reply`) carry `ticket`, `profile_id` and `kind` only by their code. |
| Red → green | Most new tests were written with their code in the same step; red was seen for T-D1i/j (row 2b disabled), T-S3 (uid check disabled), T-V2 (pointer click fell outside the fixed harness size: `click_accesskit` used), the cli/flow tests that failed on first run (fixture password for P2, clap usage text). |
| Settings window | The General panel grew by the `Command-line tool` row; T-V2's pointer click missed the `Copy` button inside the fixed kittest size, so the test uses the AccessKit click. A human check of the row in the real window is a QA step. |
| Claims list (code/docs) | `README.md:67` "each key always present" → `status_json_every_state` · `README.md:180`, `app.md:168`, `check-bundle.sh:12/16` "every other regular file" → existing `check_bundle_refuses_wrong_archs_and_minos` + new `no ocui` / `ocui not executable` cases · `architecture.md:42` reworded to the closed import list (`HelperEndpoint`, `helper_client`, `run_off_main`) and the mechanisms (Cargo cycle, `build_config.rs` dependents list) · `app.md:161` control-socket bullet → T-S1..T-S28, T-SC1 · module docs of `runtime/control.rs`, `control/{mod,session,watch,install}.rs`, `ui_model/cli.rs`, `cli/src/*.rs` state closed tables, each with its test (`session_order_table`, `watch_tables`, `ln_command_table`, `cli_connect_table`, F1/F2 tests) |
| For the orchestrator | Task-doc §8 already carries Known limits 3–11 (`c12e099`). New dev task 039 overlaps KF-018. `perf_setup_errors` may need a known-failures row (load-sensitive). |
