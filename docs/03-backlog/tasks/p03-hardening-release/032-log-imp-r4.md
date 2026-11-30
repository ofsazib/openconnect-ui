# 032 — implementation log, round 4

run: quick · mode: fix · size: full · approach: change · review `032-log-rev-r3.md` F1 (class history r2 F1, `032-log-imp-r3.md`) · fix commit `04adf6e` (plan `## Fix Round 4` in the same commit)

## Approach pick

| finding | pick | mechanism |
| --- | --- | --- |
| r3 F1 (class: a wait shorter than the budget of the work it waits on) | safe by construction | `ocui_test_support::budget`: every kill-switch test bound derived from `PER_TEST` (nextest 120 s, parsed), build-time `const` assert `ARM_WAIT + VERSION_RUN < TEST_WAIT < PER_TEST`; `write_script` is the only writer of the tests' fake `/bin/sh` programs and warms each before returning; helper `TEST_BUDGET` 30 → 20 s so arm (42 s) + `--version` (60 s) fits the test budget; mirrors checked by tests |

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 | 04adf6e |
| `make x CMD="… cargo nextest run -p ocui-test-support -p helper --no-fail-fast -E 'package(ocui-test-support) \| test(/killswitch/) \| test(/^platform::pf::/) \| binary(killswitch_e2e) \| binary(hostile)'"` (idle host) | 0 (60/60) | 04adf6e code, before the shared-recorder change |
| same filter plus `(kind(lib) & !test(each_failure_line_sets_the_exit_reason)) \| binary(tunnel_e2e) \| binary(subscribe_e2e)`, × 3 under 24 `yes` burners (load average 40–66) | 100 × 3: 207/208, 207/208, 206/208; every kill-switch, pf and budget test passes 3/3; failures only KF-013 (3/3) and KF-014 (1/3), see Notes | 04adf6e code |
| `make security` | 1: gitleaks (commits) only, hits `16d8f7b`, `1dbdc1a` (task/030, not ancestors of HEAD); cargo audit, deny, osv, semgrep pass | 04adf6e |
| `gitleaks git --log-opts=origin/dev..HEAD .` | 0 (no leaks) | 04adf6e |
| `node scripts/merge-recheck.mjs --pre-review` | `continue` (origin/dev not moved) | 04adf6e |
| `node scripts/claims-scan.mjs` | 0 (261 lines; this round's lines under Notes) | 04adf6e |

Files edited: `crates/test-support/src/budget.rs` (new), `crates/test-support/src/lib.rs`, `crates/test-support/src/fake_pf.rs`, `crates/test-support/Cargo.toml` (`toml` dev-dep), `Cargo.lock`, `crates/helper/src/killswitch.rs`, `crates/helper/src/killswitch_tests.rs`, `crates/helper/src/cli.rs` (doc), `crates/helper/src/platform/pf_tests.rs`, `crates/helper/src/tunnel/killswitch_tests.rs`, `crates/helper/tests/common/mod.rs`, `crates/helper/tests/killswitch_e2e.rs`, `docs/01-technical-specs/07-coding-standards/app.md` (20 s), `docs/03-backlog/known-failures.md` (KF-013, KF-014), `032-log-plan.md`.

Under-load times (3 runs): `runner_fixed_argv_stdin_env` 5.0–6.2 s (the warm run takes most of it; the old 5 s deadline would have fired), `boot_id_runner` 17.4–19.6 s, `stalled_pfctl_times_out_and_is_reaped` 13.2–15.0 s, T45 2.6–5.3 s, T29 2.9–5.7 s, `disconnect_in_every_phase_clears` 22.1–34.0 s (the longest kill-switch test; under `PER_TEST` 120 s).

## Not run

| what | why |
| --- | --- |
| final writing run (`make test`), evidence files | run level quick (closed list: never `test`) |
| test-related, preflight, full gate | run level quick |
| ocui-core / agent tests | no core or agent file changed; workspace clippy passes (agent builds against test-support) |
| KF-013 / KF-014 on origin/dev under the same load | a baseline run is outside run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r3 F1 | a wait shorter than the budget of the work it waits on (incl. a fresh fake's first run under a production deadline) | every test caller of `run_fixed` / `run_pfctl` / `run_boot_id` (all in `pf_tests.rs`: 4 recorder runs + exit-3 + absent in `runner_fixed_argv_stdin_env`; ok + no-newline + 7 rows + stall + absent in `boot_id_runner`; the stall in `stalled_pfctl_times_out_and_is_reaped`; the staller's warm `run_fixed`), `FakePf` shared-script first run, `FakePf::wait_for_line` / `open_gate`, tunnel `kill_switch_is` / `wait_state` / `spawned_ready` / Kick loop / 300 ms arm-wait stall row, e2e `session` read timeout (72 s < arm 62 s + `--version` 60 s: a sibling not in the review), `common::READY_WAIT`, e2e `h.wait()` (no pf work), worker-test awaits (no deadline), `hostile::kill_switch_off_refusals`, `install_script` uninstall stubs (no deadline), core controller tests (injected clock) | the plan's `## Fix Round 4` sibling table lists each with before / after; rows `budget::tests::*`, `budget_matches_the_test_support_bounds`, `e2e_waits_come_from_the_budget`; the batch × 3 under 24 burners |
| r3 F1 | the per-test sum (several sequential waits) | the longest kill-switch test under load: 34 s | stated limit: `PER_TEST` bounds each wait, nextest bounds the test |

## Notes

| item | cleared by |
| --- | --- |
| `budget.rs` module doc: "Every bound comes from `PER_TEST`" and the four bullets | `budget::tests::bounds`, `per_test_matches_nextest_config`, the `const` assert (build), `budget_matches_the_test_support_bounds`, `e2e_waits_come_from_the_budget` |
| `budget.rs`: "The longest work one wait covers is a kill-switch `Connect`: its arm, then the fake's `--version`" | `tunnel/start.rs::start` (arm wait, then `verify()`); the sibling table lists every wait and its work |
| `write_script` / `warm` docs (warm line, warm run before return, panics) | `write_script_warms_without_running_the_body`, `warm_of_a_missing_program_panics`, `warm_of_a_failing_program_panics` |
| `wait_until` / `wait_until_async` docs (`# Panics` naming `what`) | `wait_within_returns_or_names_what` (shared loop shape; the async twin has the same assert text) |
| `fake_pf.rs` `shared_scripts` doc ("warmed once per process … no Helper call is a script's first run") | construction: `FakePf::new` calls `shared_scripts()` (a `OnceLock` that warms both) before it returns a directory |
| `pf_tests.rs` `script` / `recorder` docs ("no timed run below is a script's first run"; rows switch through a sourced `tail` file) | construction: the file's only writer is `script` → `budget::write_script`; runs under load above |
| `killswitch.rs` `TEST_BUDGET` doc (20 s, equals `PF_OPERATION`), module doc 20 s, `cli.rs` 20 s, `app.md` 20 s | `arm_wait_covers_two_budgets_per_config` (20 s / 42 s), `budget_matches_the_test_support_bounds` |
| `common::READY_WAIT` doc, e2e `session` doc | `e2e_waits_come_from_the_budget`, `budget_matches_the_test_support_bounds` |
| Top-FAIL (1) hostile pick: the fake openconnect copy is not warmed | stated limit in the plan: its first run is the Helper's `--version` under `VERSION_RUN`, which `TEST_WAIT` covers (const assert) |
| Top-FAIL (2): the stall rows' `elapsed < STALL_DEADLINE + 2 s` under load | passed 3/3 under 24 burners (13–15 s including the warm run, which is before `started`) |
| Top-FAIL (3): a wait could still use `FAKE_WAIT` / `common::WAIT` | grep of the task's kill-switch test files: none left except `h.wait()` on a Helper exit with no pf work (listed) |
| removed: `fake_pf::PF_WAIT` (75 s) and `pf_wait_outlasts_the_test_arm_wait` | replaced by `budget::TEST_WAIT` and `budget_matches_the_test_support_bounds` |
| for the orchestrator: KF-013 `tunnel_e2e disconnect_while_connect_pending` (3/3 under load) and KF-014 `subscribe_e2e scripted_sequence_over_the_socket` (1/3) | not kill-switch tests; same class in the task-006 harness (10 s session / read timeouts vs a fresh fake's first run; 014 review N1). Need a tracking task (harness waits from `budget`, or warm `FakeDir`'s copy) |
| for the orchestrator: `make security` gitleaks commit scan fails on task/030 refs (as in r3) | `gitleaks git --log-opts=origin/dev..HEAD` clean |
