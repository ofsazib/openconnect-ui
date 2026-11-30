verdict: FAIL
mode: normal
pass_sha: 63598b6

# 032 — code review, round 3

run: quick · security_sensitive · base origin/dev · round 3 (round-2 rules: only an unfixed earlier finding or a sibling of its class, a defect in lines changed since b800640, an invariant, a check h issue or a failing test blocks).
The full gate was not run, by policy. Run level quick: no preflight and no test-related. No `.test-evidence` files exist, so as the orchestrator asked I reran the new and affected tests myself through `make x`.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests / affected sets

- fmt `--check` + clippy `--workspace --all-targets -D warnings`: pass.
- helper `test(/killswitch/) | binary(killswitch_e2e) | binary(install_script) | binary(hostile)`: 79/79 pass at load avg ~8. T45 passed in 4.2 s and T29 in 4.6 s. The new round-3 rows (`arm_wait_covers_two_budgets_per_config`, `pf_wait_outlasts_the_test_arm_wait`, `with_kill_switch_takes_the_workers_arm_wait`) pass.
- ocui-core (whole package) + agent lib, menu_flow, settings_flow, settings_worker, reconnect_flow, history_worker: 1055/1057 pass. The 2 failures are known: KF-003 `core_has_no_os_or_runtime_dependency` and KF-005 `menu_profiles_outcomes`. The merge rows (`kill_switch_toggles_refused_by_every_filter`, `kill_switch_item_and_traffic_line_exclusive`, notify `refused_connect_table` with 11 rows) pass.
- crates/it: lib 29/29, clippy pass.
- helper `kind(lib)` (minus KF-007) + tunnel_e2e + subscribe_e2e: 165/166 pass. **1 failure: `platform::pf::tests::runner_fixed_argv_stdin_env` (5.01 s).** Rerun alone: pass (0.9 s). See F1.
- `make security`: exit 1. The only failure is gitleaks (commits): 2 hits in `16d8f7b` and `1dbdc1a`, which are task/030 commits. Neither is an ancestor of HEAD or of origin/dev. The commit scan walks every ref of the shared repo. `gitleaks git --log-opts=origin/dev..HEAD` reports no leaks. cargo audit, cargo deny, osv and semgrep pass. This is not a 032 finding.

## Round-2 finding re-checked

| finding                                                                   | status                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r2 F1 (T45 failed under load: 12 s ARM_WAIT over the 30 s test pf budget) | fixed for T45 and T29. `with_kill_switch` takes the handle's `arm_wait` (production 12 s, test 62 s; the release build has no Test config, `cfg(debug_assertions)` in lib.rs and cli.rs). Under 24 CPU burners (load avg up to 200), killswitch_e2e plus the killswitch and tunnel::killswitch_tests units ran 3 times: T45 and T29 passed every run. The class sweep missed 2 siblings (F1) |

## Findings (most severe first)

### F1 — same class as r2 F1: `pf_tests::soon()` puts a 5 s deadline on the first exec of a freshly written fake script, so 2 of the task's tests fail under ordinary load

- Where: `crates/helper/src/platform/pf_tests.rs:32-34` (`soon()` = now + 5 s, the production `KILLSWITCH_DEADLINE` value). It is used at :62 (`runner_fixed_argv_stdin_env`, the first `run_pfctl` of the fresh `recorder`) and at :151 (`boot_id_runner`, the first `run_boot_id` of the fresh `recorder`).
- What's wrong: the file's own `staller` doc (:93-95) says macOS checks a new executable on its first run, "which can take seconds on a loaded host". `staller` is warmed for that reason, but `recorder` and `script` are not, and their runs get 5 s. Under load the deadline fires on the first exec. The panics are at :62:47 and :151:41 at 5.03 s, which is the `unwrap()` of `Err(Timeout)` / `None`.
- Reproduced: in the helper lib batch at load avg ~8, `runner_fixed_argv_stdin_env` failed at 5.014 s. Alone, it passed in 0.9 s. With `platform::pf` + `killswitch::` (9 tests) during another worktree's build, both tests failed at 5.03 s. Under CPU load, both failed in 3 of 3 runs.
- Why blocking: the class is the one round 3 itself named for r2 F1: "a wait shorter than the budget of the work it waits on" (`032-log-imp-r3.md`, Class sweep). That sweep listed tunnel, e2e and fake-pf waits but not `pf_tests::soon()`. r2 F1's sibling table already counted the non-race T29 in the class. Neither the r2 review filter (`test(/killswitch/)`) nor the round-3 runs selected `platform::pf::tests`, so these tests have never been run in a batch by a reviewer.
- Fixed looks like: either warm each fresh script once before the timed call, as `staller` does, or give the non-stall runs a safety-net deadline above the first-exec cost (for example `helper::killswitch::TEST_BUDGET`). The stall rows keep `STALL_DEADLINE` and `assert_reaped`. Also re-sweep the remaining callers of `run_fixed`, `run_pfctl` and `run_boot_id` in the tests.
- Class: a test that times a fake's run against the production deadline while the fake's first exec has no such bound.

| shape                                                              | result                                         |
| ------------------------------------------------------------------ | ---------------------------------------------- |
| `runner_fixed_argv_stdin_env` (fresh recorder, 5 s)                | FAIL (batch ~load 8; 3/3 under load)           |
| `boot_id_runner` (fresh recorder, 5 s)                             | FAIL (3/3 under load; 1/1 in the 9-test run)   |
| `boot_id_runner` / runner stall rows (warmed staller, 8 s)         | pass (the failure is the first, unwarmed exec) |
| T45 `off_during_arm_on_a_second_connection` (arm wait from config) | pass 4/4, including 3 under load               |
| T29 `pfctl_argv_holds_no_profile_value`                            | pass 4/4, including 3 under load               |
| `tunnel::killswitch_tests` (PF_WAIT)                               | pass 4/4                                       |
| install_script KF-010/011/012                                      | pass this run (known rows)                     |

## Probes (new or different from the impl log)

| probe                                                                                                                                                     | result                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| production arm wait after the round-3 change (lib.rs:95, `with_kill_switch` sets it from the handle; `Test` is only built under `cfg(debug_assertions)`)  | Production / Unavailable 12 s, as §4c and Known limit 16 say                              |
| killswitch_e2e + unit kill-switch tests × 3 under 24 `yes` burners                                                                                        | race tests pass; only F1's 2 tests fail                                                   |
| merge: `MenuId::KillSwitchOff` click → `KillSwitchOff` + `CancelReconnect`; the controller now routes `CancelReconnect` through `user_step(Cancel)` (027) | the effect chain is kept (menu_flow pass)                                                 |
| merge: `sheet_passes` × SetKillSwitch/SetAllowLan                                                                                                         | refused (pass)                                                                            |
| merge: Traffic line vs Turn Off Kill Switch, Active/Degraded × 6 states                                                                                   | exclusive (pass)                                                                          |
| `git diff b800640 HEAD` on killswitch core, ipc, profile, openconnect, helper platform/server, packaging                                                  | empty: round 3 and the merge leave the security-critical code unchanged since r2's probes |
| gitleaks on origin/dev..HEAD                                                                                                                              | no leaks                                                                                  |
| state matrix                                                                                                                                              | round 3 changes no route, peer check or command; `hostile` binary 100% pass               |

## Non-blocking notes

- note: `make security`'s gitleaks commit scan fails on task/030 branch commits in this shared repo (not on this branch). The orchestrator may want this tracked against 030 or the script's ref scope.
- note: T30 now installs once, and only row 1 checks bootout before flush. Later rows rerun on a prefix whose job is gone. Accept: P16's order is still asserted once, and the uninstall_with_a_failed_bootout test covers the refusal.
- claims: `claims-scan` lists 246 lines. The round-3 claim lines (`TEST_ARM_WAIT` and `arm_wait()` docs, the `with_kill_switch` doc, the `PF_WAIT` doc, the `READY_WAIT` doc, the `head_items` and `on_close_requested` docs) are cleared as `032-log-imp-r3.md` and `032-log-imp-r3b.md` say, by the round-3 tests I ran.

## Commands run

| command                                                                                                                                                                                                                                          | exit                                     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------- |
| git fetch origin                                                                                                                                                                                                                                 | 0                                        |
| node scripts/test-evidence.mjs check --app app --task-doc <032 task doc>                                                                                                                                                                         | 1 (reuse: no)                            |
| make tools-up                                                                                                                                                                                                                                    | 0                                        |
| make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo nextest run -p helper -E 'test(/killswitch/) \| binary(killswitch_e2e) \| binary(install_script) \| binary(hostile)'"             | 0 (79/79)                                |
| make x CMD="cargo nextest run -p ocui-core -p agent -E 'package(ocui-core) \| (package(agent) & (kind(lib) \| binary(menu_flow) \| binary(settings_flow) \| binary(settings_worker) \| binary(reconnect_flow) \| binary(history_worker)))'" (×2) | 100 (KF-003, KF-005)                     |
| make x CMD="cargo test --manifest-path crates/it/Cargo.toml --lib; cargo clippy crates/it -D warnings"                                                                                                                                           | 0                                        |
| make x CMD="cargo nextest run -p helper -E '(kind(lib) & !test(each_failure_line_sets_the_exit_reason)) \| binary(tunnel_e2e) \| binary(subscribe_e2e)'"                                                                                         | 100 (runner_fixed_argv_stdin_env)        |
| make x CMD="cargo nextest run -p helper -E 'test(runner_fixed_argv_stdin_env)'"                                                                                                                                                                  | 0                                        |
| make x CMD="cargo nextest run -p helper -E 'binary(killswitch_e2e) \| test(/^killswitch::/) \| test(/^tunnel::killswitch_tests/) \| test(/^platform::pf::/)'" × 3 under 24 CPU burners                                                           | 100 ×3 (F1's 2 tests only)               |
| make x CMD="cargo nextest run -p helper -E 'test(/^platform::pf::/) \| test(/^killswitch::/)'"                                                                                                                                                   | 100 (F1's 2 tests)                       |
| make security                                                                                                                                                                                                                                    | 1 (gitleaks commits: task/030 refs only) |
| gitleaks git --log-opts=origin/dev..HEAD                                                                                                                                                                                                         | 0                                        |
| node scripts/claims-scan.mjs                                                                                                                                                                                                                     | 0                                        |
