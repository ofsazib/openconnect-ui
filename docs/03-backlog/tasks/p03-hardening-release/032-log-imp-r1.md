# 032 — implementation log, round 1

run: quick · mode: build · plan review: fix (`032-log-rev-r1-plan2.md`, R1 human decision option 1, R2) → plan fixed in 58abd18, then built

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`: origin/dev not moved since the merge base) | 58908f0 |
| `make x CMD="cargo fmt --all -- --check"` | 0 | 0b904c4 |
| `make x CMD="cargo clippy -p ocui-core -p ocui-test-support -p helper -p agent --all-targets --all-features -- -D warnings"` | 0 | 0b904c4 |
| `make x CMD="cargo check --workspace --all-targets --no-default-features"` | 0 | 0b904c4 |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'package(ocui-core) & (test(/^killswitch::\|^profile::\|^ipc::\|^tunnel\|^ui_model::\|^settings_model::\|^reconnect::\|^openconnect::\|^import::\|^trust_model::/) \| binary(profile_store) \| binary(import_cmdline))'"` | 0 (517 passed) | 58908f0 |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E '(package(helper) & (kind(lib) \| binary(killswitch_e2e) \| binary(hostile) \| binary(install_script) \| binary(tunnel_e2e) \| binary(subscribe_e2e) \| binary(otp_e2e) \| binary(agent_e2e) \| binary(round_trip) \| binary(lifecycle))) \| (package(agent) & (test(/runtime::\|ui::controller\|ui::settings_view/) \| binary(menu_flow) \| binary(settings_worker) \| binary(settings_flow) \| binary(reconnect_flow) \| binary(otp_flow) \| binary(totp_flow) \| binary(trust_flow) \| binary(launch_flow) \| binary(password_prompt_flow) \| binary(off_main_thread)))'"` | 100 (528 passed; failed: `settings_view::tab_order`, `import_sheet_controls_labelled` (new checkboxes, rows updated), `pf::tests::stalled_pfctl…`, `boot_id_runner` (first-exec latency; scripts now warmed), `totp_flow::keychain_errors_open_dialog`; timed out: `tunnel::tests::each_failure_line_sets_the_exit_reason` — host loaded by another worktree's full `make test`) | 58908f0 |
| rerun of those six plus every FakePf / kill-switch test: `make x CMD="cargo nextest run --workspace --no-fail-fast -E '(package(helper) & (test(/killswitch\|platform::pf::tests\|each_failure_line_sets_the_exit_reason/) \| binary(killswitch_e2e) \| test(kill_switch_off_refusals))) \| (package(agent) & (test(/ui::settings_view::tests::(import_sheet_controls_labelled\|tab_order\|kill_switch)/) \| test(keychain_errors_open_dialog)))'"` | 0 (29 passed) | 0b904c4 |
| `make security-db` | 0 | 58908f0 |
| `make security` | 0 (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep: all passed; an earlier run at 58908f0 failed semgrep `temp-dir` on `fake_pf.rs`, fixed in 0b904c4) | 0b904c4 |
| `node scripts/claims-scan.mjs` | 0 (124 lines: 6 outside the task logs, cleared below) | 0b904c4 |

| files edited | |
| ------------ | - |
| new | `crates/core/src/killswitch/{mod,addr,rules,pf,state,controller,controller_tests}.rs`, `core/src/ui_model/kill_switch_tests.rs`, `core/src/settings_model/kill_switch_tests.rs`, `helper/src/killswitch.rs`, `helper/src/killswitch_tests.rs`, `helper/src/platform/{pf,pf_tests,ifaces,state_file,state_file_tests}.rs`, `helper/src/tunnel/killswitch_tests.rs`, `helper/tests/killswitch_e2e.rs`, `test-support/src/fake_pf.rs` |
| core | `lib.rs`, `profile/{codec,codec_tests,field,mod,model,server_url}.rs`, `ipc/{message,mod,session,test_fixtures,tunnel,wire}.rs`, `tunnel.rs` (+ otp/suspend tests), `openconnect/{args,sso}.rs`, `ui_model/{mod,action,text}.rs`, `settings_model/{form,mod,tests}.rs`, `reconnect/{mod,tests}.rs`, `import/cmdline.rs`, `trust_model/tests.rs`, `tests/{profile_store,import_cmdline}.rs` |
| helper | `Cargo.toml` (nix `net`), `lib.rs`, `cli.rs`, `platform/mod.rs`, `server/{mod,connection}.rs`, `tunnel/{mod,start,tests,otp_tests}.rs`, `tests/{common/mod,hostile,install_script,subscribe_e2e,tunnel_e2e}.rs` |
| agent | `runtime/{connect,cookies,helper_client,helper_client_tests,mod,otp,reconnect,reconnect_tests}.rs`, `ui/{controller,settings_view}.rs`, `tests/{menu_flow,settings_worker}.rs`, `tests/support/fake_helper.rs` |
| other | `packaging/helper-install.sh`, `Makefile`, `README.md`, `Cargo.lock`, `app.md`, `architecture.md`, `crates/it/src/{preflight,teardown,scenario}.rs`, `test-support/src/lib.rs`, `032-log-plan.md` (plan fix 2; Test table statuses) |

## Not run

| what | why |
| ---- | --- |
| preflight, test-related | run level quick |
| `make check`, `make test` (the writing evidence run) | run level quick: its closed list runs lint, type check, the changed files' tests through `make x` and `make security` only |
| `crates/it` (own workspace, `make it`) | not built by `make check`; needs Docker and ocserv; only `Reply::Status` patterns and one `ProfileInput` literal changed (formatted with rustfmt) |
| T46 real pf (QA, §11) | human-run: needs root and a real gateway; N/A — QA |
| `cargo check --release` of the debug-only flag (T44 release row) | the release half of `test_flags_exist_only_in_debug_builds` runs only under `cargo test --release` (not in quick) |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| ----------------- | ----- | ---------------- | -------------- |
| R2 sysctl spawn | privileged spawn without a fixed-argv guard | `grep -rn "Command::new" crates/helper/src` → `platform/process.rs` (openconnect, pinned + `args`), `platform/pf.rs::run_fixed` (pfctl, sysctl) | pfctl argv T6/T17/T29, sysctl argv/env/output T17b; openconnect unchanged |
| R1 status claim | a status claim wider than its mechanism | menu rows from `KillSwitchStatus` (`ui_model::icon_and_status`), `Status` / `KillSwitchChanged` wire values, Settings note texts | `Degraded` row T32, wire T12, binary T26 (`-E`, `-f` failing) |
| new `Reply` / `Request` variants | exhaustive protocol matches | compiler over every `match` on `Reply` / `Request` / `StreamEvent` / `Effect` (agent `helper_client::step_of`, `connect::outcome_of`, `reconnect::outcome_of_reply`, `cookies::keeper_msg`, helper `connection::log_reply`, agent test `fake_helper`) | T12, T13, T34, T38 |
| wire `ProfileWire` gained required keys | hand-written wire Profile JSON | `grep -rn '"dns"' crates/*/tests crates/core/src/ipc` → `ipc/test_fixtures.rs`, `message.rs` tests, `helper/tests/common/mod.rs`, `tunnel_e2e.rs` largest frame | all updated; T14 refuses missing / `"true"` / `1` / `null` |
| `profiles.toml` v5 | writers and readers of a Profile | Settings Save (`form.rs::validate`), import (`cmdline.rs`, `xml.rs` default), pin save (`settings_worker` via `to_input`), wire decode | T35, T41, T42, T14, T15, T16 |
| kill-switch clearing senders | stop actions (D6) | `Request::Disconnect` senders (`connect.rs::disconnect_task`, OTP cancel, Quit); `CancelReconnect`, `CancelSignIn` send none | T25 (every phase), T32 (item offered after both) |

## Notes

| item | note |
| ---- | ---- |
| plan deviation D7 | the subscriber writes the first `KillSwitchChanged` after the first `StateChanged` only when it is not `Inactive` (the Agent starts, and resets on `HelperDown`, at `Inactive`); keeps every pre-032 stream test's frame order; `connection.rs` doc says so; T26/T28 assert it |
| plan deviation D5 | `Disarm` (a `Connect` without the kill switch) clears only an active switch; inactive → no pfctl run (`killswitch_tests::disarm_clears_only_an_active_switch`) |
| plan deviation restore order | one order for every restore (`Enable`, `WriteState`, `Load`, then the old same-boot token's `Release`); the plan's tampered row listed `Load` before `WriteState`. A failed `-E` still tries the load (fail closed), status `Degraded` |
| plan deviation re-arm | an arm while active loads first, then rewrites the record (a failed load keeps the old rules and file); D1's write-before-load order is the fresh arm |
| plan deviation codec | a non-boolean `kill_switch` / `allow_lan` is `LoadError::WrongType` at its line (the plan named `BadValue`, which does not exist) |
| new test seam detail | `--test-killswitch-dir` also sets a 30 s operation budget (`killswitch::TEST_BUDGET`): under a loaded host the fake scripts took more than 5 s to start; the 5 s deadline itself is tested in `controller_tests` (deadline rows) and `pf_tests` (stall rows). app.md row updated |
| FakePf | `pfctl` / `sysctl` are symlinks to two shared scripts under `$TMPDIR/ocui-fake-pf-1/` (one first-exec check per host, not per test) |
| T18 owner row | the "file not owned by the required uid" shape needs root to create; as non-root the required uid ≠ euid also refuses the directory first (`DirRefused`), asserted; Known limit for the e2e (T26b note) |
| T23 | asserts the Kick's reload with the real `getifaddrs` (multicast lines present); the recompute with a changed net is the core row T10f |
| T36 | the kittest is in `ui/settings_view.rs` tests (its harness lives there), not `tests/settings_flow.rs` |
| `lan_ifaces` | an IPv6 netmask `getifaddrs` gives in a family other than `AF_INET6` is skipped (no IPv6 LAN pass for it); unverified on macOS → QA (Known limit 12 list) |
| orchestrator | task doc §8 Known limits and the §2 rows of _Doc fixes_ remain the orchestrator's; 029's doc row unchanged (other task) |

| claims line | cleared by |
| ----------- | ---------- |
| `app.md:114` `KillSwitchChanged` events (`Active`, `Inactive` or `Degraded`; after the first state only when not `Inactive`) | closed enum (T12 wire + unknown-value refusal); first-event rule asserted by `killswitch_e2e::kill_switch_off_clears` / `restart_with_failing_pfctl_still_serves` and the pre-032 stream tests (unchanged frame order) |
| `app.md:131` sysctl output used only when it is exactly one UUID | `pf_tests::boot_id_runner` (T17b) + `state::tests::boot_id_parse` (T7b) |
| `app.md:133` an empty environment and the rules only on stdin; one state file | T17 (`runner_fixed_argv_stdin_env`), G4 by construction (`PfCommand::stdin`), `StateDir` is the only writer (`state_file_tests`) |
| `app.md:187` test-only flags list, "all three compiled out of release builds" | `#[cfg(debug_assertions)]` on each field; `cli::tests::test_flags_exist_only_in_debug_builds` (release half under `cargo test --release`, not run at quick) |
| `helper-install.sh:19` `-X` only when exactly one token line and one boot line match the current boot | `install_script::uninstall_releases_only_a_well_formed_token` (5 rows) + `uninstall_flushes_anchor_and_deletes_state` |
| `helper-install.sh:405` run only after unload | `uninstall_with_a_failed_bootout_runs_no_pfctl`, bootout-before-flush order in `uninstall_flushes_anchor_and_deletes_state` |
| `032-log-plan.md` (82 lines) | the plan's own rows: each cites its Test table row; statuses set to `pass` at the SHA below |
| task doc (2 lines, orchestrator edits) | not the implementer's text; §2 / §4c `Degraded` claims cleared by T12, T26, T32 |
