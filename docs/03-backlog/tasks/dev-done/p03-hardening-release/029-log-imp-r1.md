# 029 — implementer round 1

run: quick · mode: build · last code commit 6c426d7

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 5924d6a |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --locked && cargo nextest run -p ocui-core -E 'test(helper_setup) \| test(ui_model::)' && cargo nextest run -p helper -E 'binary(install_script)' && cargo nextest run -p agent --no-fail-fast -E 'test(platform::helper_install) \| test(ui::settings_view) \| binary(helper_setup_flow) \| binary(password_prompt_flow) \| binary(trust_flow) \| binary(menu_flow) \| binary(otp_flow) \| binary(hotkey_flow) \| binary(launch_flow) \| binary(trusted_flow) \| binary(settings_flow) \| binary(reconnect_flow) \| binary(totp_flow) \| binary(bundle_check) \| binary(build_config) \| binary(xpc_helper_e2e)'"` (core 115, helper 37, agent 286: all pass) | 0 | 6c426d7 (clean tree) |
| `make security` | 0 | 6c426d7 (clean tree) |
| `make security-db` (fresh worktree, once) | 0 | 6c0325c |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(release_check)'"` | 100 (27 pass; 3 TIMEOUT at 120 s: `check_release_item_15`, `check_release_refuses_a_release_helper_without_a_matching_team_id`, `check_release_checks_signing_identifiers`) | 5924d6a |
| `make x CMD="cargo test -p agent --test release_check -- --exact check_release_checks_signing_identifiers"` | 0 (33 s) | 5924d6a |
| `make x CMD="cargo test -p agent --test release_check -- --exact check_release_item_15 check_release_refuses_a_release_helper_without_a_matching_team_id --test-threads 1"` | 0 (68 s) | 5924d6a |
| red check: `begin_prompt_connect` gate and view gate removed → `connect_entries_gated`, `version_mismatch_offers_update`, `trust_accept_while_helper_missing_sends_no_connect`, `prompt_connect_refused_while_helper_removal_runs` FAIL; restored | — | uncommitted (5924d6a) |
| `node scripts/claims-scan.mjs` | 0 (56 lines; cleared below) | 6c426d7 |

Files edited: `crates/core/src/helper_setup/{mod,applescript,osascript,tests,applescript_tests}.rs` (new), `crates/core/src/lib.rs`, `crates/core/src/ui_model/{mod,action,text,helper_tests}.rs`, `crates/agent/src/platform/{helper_install,helper_install_tests}.rs` (new), `crates/agent/src/platform/mod.rs`, `crates/agent/src/lib.rs`, `crates/agent/src/runtime/{helper_check.rs (new),helper_client.rs,mod.rs}`, `crates/agent/src/ui/{controller,settings_view,tray}.rs`, `crates/agent/tests/helper_setup_flow.rs` (new), `crates/agent/tests/support/{installer_fake.rs (new),fake_helper.rs,packaging.rs}`, `crates/agent/tests/{bundle_check,password_prompt_flow,trust_flow,menu_flow,otp_flow,hotkey_flow,launch_flow,trusted_flow,settings_flow,reconnect_flow,totp_flow,xpc_helper_e2e}.rs`, `crates/helper/tests/install_script.rs`, `packaging/{app-helper-install.sh,app-helper-uninstall.sh}` (new), `packaging/{helper-install.sh,bundle.sh,check-bundle.sh}`, `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`, `docs/01-technical-specs/05-security/threat-model.md`, `029-log-plan.md` (statuses, build notes).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `release_check` 3 heavy tests under nextest's parallel run at 6c426d7 | they time out at 120 s when run next to each other (load, not a race; each passes alone: rows above, at 5924d6a, whose test code equals 6c426d7's: the two later commits change only docs and `platform/helper_install*.rs`) |
| real administrator prompt, Touch ID, `launchctl bootstrap` as root (task §11 QA) | human-run: needs root and the macOS dialog |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| Connect gate (plan F1) | a user Connect started without the view's enabled check | `grep -n 'Effect::Connect(' crates/core/src/ui_model/mod.rs` (1 emitter, `on_click`), `on_hotkey`, `on_launch_connect`, `begin_prompt_connect`, controller `TrustEffect::Connect` → `on_click`, `prompt_connect` → `begin_prompt_connect`; `grep -n 'self.connect(' controller.rs` (2 callers) | `UiModel::connect_allowed` in the view rule and `begin_prompt_connect`; `connect_entries_gated` (5 entries × 6 blocking states + 3 control states), CF prompt/trust tests |
| argv into the root run | a value from the Agent reaching `osascript` | `admin_argv` (only builder), `MacHelperInstaller::run` (only spawn), `grep -rn 'Command::new' crates/agent/src` (2: osascript, SSO openconnect) | `CheckedScript` / `AllowedUid` / `AdminArgv` by construction; AS-*, PI-* |
| script-side path check | app paths in `helper-install.sh` | `--helper-bin`, `--openconnect-dir` (now `valid_src_path`), `--prefix` (kept strict), every `$HELPER_BIN` / `$OC_DIR` expansion (`grep -n 'HELPER_BIN\|OC_DIR'`: all inside double quotes) | `app_source_paths_with_special_characters` |
| `current_exe` (semgrep `current-exe`) | the app named from the executable path | `grep -rn current_exe crates`: only test-support and test code besides `helper_install.rs` | replaced with `NSBundle.mainBundle.bundlePath`; Known limit 11 |
| stderr text leaving the outcome | external program output in logs/UI | `map_outcome` (only mapper), `install_task` log lines, menu note, Settings note | `failure_maps_without_text`, `failure_shows_the_code_only` |

## Notes

| line | cleared by |
| --- | --- |
| README.md:58 "Touch ID where macOS offers it in that dialog" | reworded (no "always"); task §8 KL 2 |
| README.md "Connect items are disabled while no Helper is installed, … differs, … runs" | `connect_entries_gated`, `missing_helper_menu`, `outdated_blocks_connect_ok_enables` |
| threat-model.md:80 "The app installs the Helper through the administrator prompt …; `make helper-install` runs the same script with sudo" | `install_from_missing_to_connect` (argv), `make_helper_install_builds_only_the_helper` (recipe) |
| app.md:107 "never shows UI and never reads the Keychain" | pre-existing sentence, rewrapped only |
| app.md:180 "`check-bundle.sh` checks each is a regular file, 0755 and byte-equal to its source" | `check_bundle_refuses_each_bad_helper_script` |
| app.md:194 "The Agent runs two: `/usr/bin/osascript` … and the pinned openconnect copy" | `grep -rn 'Command::new' crates/agent/src` (2 non-test sites) |
| app.md:196 "the command line `do shell script` hands to `/bin/sh` is `/bin/bash` followed by the single-quoted …" | `install_argv_is_exactly_the_fixed_text`, `real_osascript_quoting` |
| packaging/app-helper-install.sh:5 "every other value taken from the app" (closed: bundle id, Helper, openconnect tree) | `wrappers_forward_exact_arguments` |
| packaging/app-helper-uninstall.sh:6 "Exit 2 when given any argument or … not in …/helper" | `wrappers_forward_exact_arguments`, `wrappers_refuse_outside_an_app` |
| packaging/helper-install.sh:58 "each value is only ever expanded inside double quotes" | `grep -n 'HELPER_BIN\|OC_DIR'` (every expansion quoted); `app_source_paths_with_special_characters` (no `pwned` file) |
| packaging/helper-install.sh:100 `valid_src_path` rule list | `app_source_paths_with_special_characters` refusal rows |
| task doc / plan / review lines in the scan | the orchestrator's and the plan's text; each design claim has its Test table row (all `pass`) |
| Flakes (rerun once, passed): `trusted_flow::stalled_read_keeps_ui`, `join_during_reconnect_attempt`, `read_timeout_is_no_join` | failed only in the 315-test parallel run with `release_check`; `trusted_flow` alone 15/15 twice, and in the final run |
| For the orchestrator | task doc §8 item 11 (plan _Build notes_ Doc fixes row); `security_sensitive`: no `unsafe` added (`platform/helper_install.rs` is `#[forbid(unsafe_code)]`) |
| Top-FAIL check (3 likely findings) | (1) `Checking` window lets Connect through → task KL 10; (2) prompt with no deadline keeps `Installing…` → KL 5 (plan KL 3); (3) `release_check` timeouts under load → _Not run_ row with the passing single runs |
