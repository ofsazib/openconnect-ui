# 041 — implementer round 1

run: quick · mode: build · plan review: no

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run --workspace --all-features --locked --test-threads 3 -E '(package(helper) & kind(lib) & (test(/tunnel::/) \| test(/platform::openconnect::/) \| test(/platform::process::/) \| test(/platform::copy_check::/) \| test(/killswitch::/))) \| (package(ocui-test-support) & (test(/budget::/) \| test(/fake::/) \| binary(fake_bin))) \| (package(ocui-core) & test(/openconnect::copy::/))'"` (load 16 → 11) | 0 (138/138) | af4315e |
| same, at load 48 (load generator still winding down) | 2 (137/138: `slow_version_times_out_and_is_killed`, plan Known limit 3) | af4315e |
| loaded run 1: `make x CMD="cargo nextest run --workspace --all-features --locked --test-threads 3 -E 'package(helper) & kind(lib) & test(/tunnel::/)'"`, load 49.8 → 50.7 | 0 (73/73) | af4315e |
| loaded run 2 (same), load 50.7 → 56.3 | 0 (73/73) | af4315e |
| loaded run 3 (same), load 56.3 → 45.0 | 0 (73/73, 2 slow) | af4315e |
| load generator: two looping `cargo build --workspace --all-targets --all-features -j 16 --target-dir /tmp/…` (a script outside the repo) | stopped after the runs | — |
| `make security-db` (fresh worktree) | 0 | af4315e |
| `make security` | 0 | af4315e |
| `node scripts/claims-scan.mjs` | 0 (7 lines) | af4315e |
| `node scripts/merge-recheck.mjs --pre-review` | 0, `merge-dev` | af4315e |

Files edited: `crates/helper/src/platform/{copy_check.rs,openconnect.rs,openconnect_tests.rs,process.rs}`, `crates/helper/src/tunnel/{tests.rs,otp_tests.rs,suspend_tests.rs,killswitch_tests.rs}`, `crates/test-support/src/{budget.rs,fake.rs}`, `crates/test-support/tests/fake_bin.rs`, `docs/03-backlog/known-failures.md` (KF-007 row deleted), `041-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| per-test copy-check time on the **unmodified** code (§2 "measure"): an instrumented `tunnel::tests` run (`eprintln` of `check_bounded`'s elapsed time) under load and at normal load | both attempts denied by the session's permission classifier (it ran no test); the instrumentation was reverted, never committed. Earlier measures stand in: KF-007 37.6–49 s alone; 031 r3 N1 failures at load 58 |
| final runs on a base with current `origin/dev` | `merge-recheck --pre-review` → `merge-dev` (paths below); the orchestrator merges |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| 5 s copy check on the path of tests whose subject is not the copy check | a production deadline inside a test's path | `grep -rn "verify_in_unhurried\|verify_in(" crates`: `tunnel/tests.rs` `config_for` (also `otp_tests`, `suspend_tests`), `tunnel/killswitch_tests.rs::start_with`, `platform/process.rs` tests, `openconnect_tests.rs` `Fixture::verify`, `copy_check_tests.rs` (subject: copy check), `tunnel/killswitch_tests.rs` `/nonexistent` (instant refusal), `lib.rs` debug `--test-openconnect-dir` (Helper e2e) | first four → `verify_in_unchecked` / `verify_in_unhurried` (30 s); copy-check subject tests → `verify_in_unhurried`; e2e: plan Known limit 1 |
| a literal test wait shorter than the work it covers (`FAKE_WAIT` 10 s over a `--version` run) | wait vs. work (032's class) | `grep -n FAKE_WAIT crates/helper/src`: `tunnel/tests.rs`, `otp_tests.rs`, `suspend_tests.rs` → `WAIT` (`budget::TEST_WAIT`); `platform/process.rs` (waits start after `verify` returned: they cover one fake start, no `--version`) unchanged | `waits_come_from_the_budget`; 3 loaded runs |
| literal 10 s probe deadline in tests whose subject is not the deadline | same | `grep -n "start_probe(" tunnel/tests.rs`: 7 calls → `NO_LOAD_PROBE`; `probe_deadline_both_sides` keeps its 300 ms case | `waits_come_from_the_budget` |
| one new FakeDir per run (70 copies, 70 first execs) | per-run fixture cost | `grep -n "for .* in 0\.\." tunnel/*.rs` loops creating a FakeDir: `each_failure_line_sets_the_exit_reason` (70), `unexpected_exit_is_reported_once` (2), `probe_mismatch_wins…` (rows), otp loops | the 70-run test shares one FakeDir; the others: plan Known limit 2 (all ≤ 43 s at load ≥ 45) |

## Notes

### Measured under load (af4315e, `tunnel::`, load 45–56)

| test | run 1 | run 2 | run 3 | copy check on its path |
| --- | --- | --- | --- | --- |
| `each_failure_line_sets_the_exit_reason` | 10.0 s | 3.5 s | 4.8 s | no (was 70 × 5 s-bounded check + 70 new copies) |
| `ten_concurrent_probes_one_runs` (concurrency) | 2.8 s | 9.6 s | 1.4 s | no |
| `spawn_failure_is_spawn_failed_and_idle` | 1.0 s | 1.2 s | 0.6 s | no |
| `shutdown_during_probe` | 1.1 s | 1.1 s | 0.7 s | no |
| `probe_mismatch_wins_over_untrusted_and_failure_rows` | 4.2 s | 4.5 s | 2.2 s | no |
| `verify_failure_is_unavailable_and_spawns_nothing` | 0.09 s | 0.14 s | 0.08 s | yes (30 s budget; refusal) |
| `probe_verify_refused_spawns_nothing` | 0.08 s | 0.20 s | 0.07 s | yes (30 s budget; refusal) |
| slowest others | `otp_tests::empty_label_prompts_refused` 18.8 s | `suspend::suspend_ends_by_stage` 11.8 s | `otp_tests::non_code_prompts_never_asked` 43.0 s, `empty_label_prompts_refused` 38.2 s | no |

- Before the wait fix (copy check already off the path, load 45–63): run 1 failed `shutdown_during_probe` at 10.45 s ("the fake never wrote ready", `FAKE_WAIT`), runs 2–3 72/72 → the wait deviation in the plan. Not retried as a flake: fixed, then 3 new runs.
- §8: no test exceeded its budget in the three runs (slowest 43.0 s of 120 s).
- KF-007: same cause (a new copy, hash and first exec per run, plus the copy check) → row deleted (`known-failures.md`: "Delete the row in the change that fixes it").
- For the orchestrator: `merge-dev` paths that this task also changes: `crates/helper/src/platform/process.rs`, `crates/helper/src/tunnel/otp_tests.rs`, `crates/helper/src/tunnel/tests.rs`, `crates/test-support/src/fake.rs`; others: `crates/core/src/openconnect/{args,copy,copy_tests,paths}.rs`, `crates/helper/src/platform/{copy_check_tests,copy_install,copy_install_tests}.rs`, `crates/helper/tests/{install_script,openconnect_bundle,tunnel_e2e}.rs`, `crates/agent/tests/{release_check.rs,support/packaging.rs}`, `crates/it/…`, `packaging/…`, `tests/it/ocserv/Dockerfile`. After the merge, rerun the _Commands run_ rows (the three loaded runs need a load generator).
- Follow-up candidate (not this task): `slow_version_times_out_and_is_killed` (5 s `--version` deadline test) fails at load ~48; load-sensitive, not a race test.

### Claims list

| line | cleared by |
| --- | --- |
| `041-log-orch.md:18` (orchestrator's note) | not this round's text |
| plan:9 "on **every** `Connect` and probe" | code: `config_for`'s closure is the config's verify, run per `Connect`/probe (`tunnel/mod.rs` start path); now historic (changed) |
| plan:15 "one `FakeDir` and one actor for all 70 runs" | `each_failure_line_sets_the_exit_reason` asserts `spawned().len() == 70` |
| plan:23 "a release or debug Helper always runs the copy check before `--version`" | `verify()` and `verify_in` call `check_bounded` before `run_version`; `verify_in_unchecked` is `#[cfg(test)]` |
| plan:31 "never retried" | loaded runs 1–3 above: one run each, no rerun |
| plan:51 probe row | same |
| plan:71 "only `each_failure_line_sets_the_exit_reason` shares one FakeDir" | `grep -n set_modes crates/helper/src` → that test only |
