# 041 — development plan

run: quick · round 1 · mode: build · plan review: no

## Architecture & Design

Test-only change; no production code path, timeout or module boundary changes.

- **Cause (read from the code, `crates/helper/src/tunnel/tests.rs`):** every `tunnel::tests` test builds its config with `config_for`, whose verify closure is `verify_in_unhurried` → `check_bounded(RealFs, …, COPY_CHECK_DEADLINE /* 5 s */, &STALLED)` on **every** `Connect` and probe. The check opens, `fstat`s and SHA-256-hashes the copy (the 2.7 MB debug `fake-openconnect`, hashed by an unoptimised debug `sha2`). Read from the code: past 5 s the check gives `CopyTimeout` → `OpenconnectUnavailable` in place of the reply the test expects. **Unconfirmed as the cause of 031 r3 N1's three load-58 failures** (`ten_concurrent_probes_one_runs`, `spawn_failure_is_spawn_failed_and_idle`, `shutdown_during_probe`): three runs of unchanged `origin/dev` a62f9e5 at load 46–65 (round 2, `041-log-imp-r2.md`) had no failure, so no `CopyTimeout` was seen. Those three tests took 0.7–16.9 s there. The one failure seen in this task's runs (`shutdown_during_probe`, round 1, copy check already off its path) was the 10 s `FAKE_WAIT` ("the fake never wrote ready"), fixed by the `WAIT` deviation below.
- **`each_failure_line_sets_the_exit_reason` cause:** 70 runs, each `FakeDir::new` (copy of the 2.7 MB binary, a debug-`sha2` hash of it for the manifest) + the 5 s copy check (a second hash) + the first exec of a brand-new executable (macOS checks a new executable on its first run, `budget.rs` module doc) — 43–49 s alone (KF-007). **Confirmed load-sensitive** on unchanged `origin/dev` at load 46–65: 112.6 s, 95.0 s, 97.3 s of the 120 s nextest budget (round 2), against 3.5–10.0 s on this branch. Which share of that is the copy check is not measured. Same cause class as KF-007's row.
- **Fix, two kinds of test (closed list):**
  1. Tests whose subject is **not** the copy check get a fake copy checker: new `#[cfg(test)] pub(crate) fn verify_in_unchecked(dir)` in `platform/openconnect.rs` = `verify_with(|| Ok(CopyLayout::at(dir).paths()), NO_LOAD_DEADLINE)`: the copy layout's paths, no filesystem check, then the real `--version` run with the 60 s test deadline. `CopyLayout::paths()` is new in `platform/copy_check.rs` and `check_copy` now returns it, so the unchecked paths are by construction the ones a passing check returns.
  2. Tests whose subject **is** the copy check keep the real check through `verify_in_unhurried`, whose copy-check deadline becomes `NO_LOAD_COPY_CHECK = ocui_test_support::budget::COPY_CHECK_RUN` (new: `PER_TEST / 4` = 30 s; build-time assert `COPY_CHECK_RUN + VERSION_RUN < TEST_WAIT`) in place of the 5 s literal path.
- `config_for` (tunnel/tests.rs; also used by `otp_tests.rs`, `suspend_tests.rs`) → `verify_in_unchecked`. New `config_checked_for` (real check) for the two `tunnel::tests` whose subject is a copy-check refusal: `verify_failure_is_unavailable_and_spawns_nothing`, `probe_verify_refused_spawns_nothing`.
- `each_failure_line_sets_the_exit_reason`: one `FakeDir` and one actor for all 70 runs (new `FakeDir::set_modes` rewrites `<tmp>/mode`, which the fake reads at each start); each run waits for a run not seen before (`wait_new`) and consumes its `Exited` through `Status`. The 7 rows × 10 runs and their assertions are unchanged.
- Unchanged: `verify()`, `verify_in` (debug `--test-openconnect-dir`), `COPY_CHECK_DEADLINE`, `check_bounded`, `copy_check_tests.rs`'s 5 s tests (`check_past_deadline_times_out`, `stalled_checks_capped`) and `ocui-core` `copy_tests` (`COPY_CHECK_DEADLINE == 5 s`).
- Threads / IPC: none changed.

## Guards

| guard | mechanism | invariant | threat line | allow-list |
| --- | --- | --- | --- | --- |
| `verify_in_unchecked` is not reachable from a Helper binary | by construction: `#[cfg(test)]` + `pub(crate)` (only the crate's unit-test target compiles it; no other crate can name it) | a release or debug Helper always runs the copy check before `--version` | protects against a test-only bypass shipping; does not protect a test that picks the wrong helper (review) | callers: `tunnel/tests.rs::config_for`, `tunnel/killswitch_tests.rs::start_with`, `platform/process.rs` tests, `platform/openconnect_tests.rs::verify_in_unchecked_skips_the_copy_check` (closed list) |

## Test Table

| source | test | status |
| --- | --- | --- |
| §2 measure under load | per-test durations of `tunnel::tests` under load ≥ 40 (impl log table) | pass for test durations and failures: unchanged `origin/dev` under load (`041-log-imp-r2.md`: 0 failures in 3 runs; `each_failure_line_sets_the_exit_reason` 95–113 s) and the fixed code (`041-log-imp-r1.md` → _Notes_). The copy check's own time is not measured (Known limit 4). Cause: confirmed for `each_failure_line_sets_the_exit_reason`'s load sensitivity; unconfirmed for the three N1 failures, which did not reproduce |
| AC 1, §13 line 1 | `make x CMD="cargo nextest run … -E 'package(helper) & kind(lib) & test(/tunnel::/)'"` 3 runs in a row at load ≥ 40 (two looping `cargo build -j 16` of the workspace), 73/73 (72 + `waits_come_from_the_budget`) | pass |
| AC 1, §13 line 3 (concurrency) | `ten_concurrent_probes_one_runs` in those 3 runs, never retried (2.8 s, 9.6 s, 1.4 s) | pass |
| AC 1 (`each_failure_line_sets_the_exit_reason`) | same 3 runs; red: 120 s nextest timeout under load (KF-007; 37.6–49 s alone); green: 10.0 s, 3.5 s, 4.8 s | pass |
| AC 2, §13 line 2 | `copy_check_tests` (unchanged file) + `ocui-core copy_tests` green; `check_past_deadline_times_out` asserts 5 s and `CopyTimeout` | pass |
| AC 2 (no production timeout) | `git diff origin/dev...HEAD -- crates/core crates/helper/src/platform/openconnect.rs`: no `crates/core` change; `openconnect.rs` adds only `#[cfg(test)]` items | pass |
| design 1 | `verify_in_unchecked_skips_the_copy_check`: a FakeDir whose `bin/openconnect` mode is 0775 (copy check refuses: red with `verify_in_unhurried` = `Copy(FileMode)`) → `verify_in_unchecked` `Ok`, `version_runs() == 1`, paths = `CopyLayout::at(pins).paths()` | pass |
| design 2 | `no_load_copy_check_is_the_budget`: `NO_LOAD_COPY_CHECK == budget::COPY_CHECK_RUN`, `> COPY_CHECK_DEADLINE`, `+ NO_LOAD_DEADLINE < budget::TEST_WAIT` | pass |
| design 2 | `budget::tests::bounds` asserts `COPY_CHECK_RUN == 30 s` and the sum bound | pass |
| design (`set_modes`) | `fake_bin::set_modes_applies_to_the_next_run`: `<tmp>/mode` == `"output\nexit=0"` after `set_modes`, and the next run of the same fake prints (the run before did not) | pass |
| design (`paths`) | `verify_in_unchecked_skips_the_copy_check` asserts the unchecked paths equal `CopyLayout::at(pins).paths()`; `check_copy` returns `layout.paths()` (one constructor), covered by the existing `copy_check_tests` path asserts | pass |
| §8 still over budget | impl log names the test and its measured time; no retry/skip | pass |
| §8b | N/A — not security_sensitive or data_loss | N/A — task doc |
| §9b 031 / 032 / KF-007 | 031: copy check tests unchanged; 032: budget module extended; KF-007 row updated | pass |

## Threat & Probe Matrix

| probe | expected |
| --- | --- |
| a tunnel test that tests a copy-check refusal silently moved to the unchecked config | it would return `Connecting`; the two refusal tests use `config_checked_for` and assert `CopyInvalid` |
| `verify_in_unchecked` paths differ from a passing check's | `CopyLayout::paths()` is the one constructor for both |
| reused FakeDir picks up the previous run's record | `wait_new` excludes earlier pids |
| concurrency test still load-sensitive after the copy check is off its path | loaded runs; never retried |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `tunnel/otp_tests.rs`, `tunnel/suspend_tests.rs` (use `config_for`) | 5 s copy check on each Connect | yes, via `config_for` | AC 1 run covers `tunnel::` |
| `tunnel/killswitch_tests.rs::start` | same | yes → `verify_in_unchecked` | lint/types; run with `tunnel::` |
| `tunnel/killswitch_tests.rs` `/nonexistent` verify | real check refusal, no load risk (ChainOpen at once) | unchanged | — |
| `platform/process.rs` tests | same | yes → `verify_in_unchecked` | run `platform::process` |
| `platform/copy_check_tests.rs` `verify_in_unhurried` | tests the copy check | real check, 30 s budget | AC 2 row |
| `crates/helper/tests/*` (e2e through `--test-openconnect-dir`) | 5 s copy check inside a debug Helper | no | Known limit 1 |

## Outbound order

N/A — no outbound call or job.

## Known limits

1. The Helper e2e tests (`crates/helper/tests/*.rs`) run a debug Helper whose `--test-openconnect-dir` verify keeps the 5 s copy check; a deadline flag for it is outside this task's scope (`tunnel::tests`).
2. Tests on the unchecked config still run `FakeDir::new` (a copy and a hash) and a first exec per FakeDir; only `each_failure_line_sets_the_exit_reason` shares one FakeDir.
3. Tests of the production 5 s deadlines keep them (Out of Scope) and stay load-sensitive: `platform::openconnect::tests::slow_version_times_out_and_is_killed` failed once at load 48 (5.06 s, its fake never wrote its pid before the 5 s `--version` deadline) and passed at load 16; KF-002 is the same file's wall-clock test.
4. The per-test time spent in the copy check was not instrumented: an instrumented run was denied by the session permission classifier and was not tried again. Section 2's measurement is the whole-test durations and failure messages of unchanged `origin/dev` and of this branch under load (`041-log-imp-r1.md`, `041-log-imp-r2.md`).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/test-support/src/budget.rs:1` module doc | "The time bounds of the kill-switch tests (task 032)" | adds `COPY_CHECK_RUN` (task 041) to the list |
| `docs/03-backlog/known-failures.md` KF-007 row | open row | deleted (the file's rule: "Delete the row in the change that fixes it") once the loaded runs pass |

## Build deviations (round 1)

| deviation | why | test |
| --- | --- | --- |
| `tunnel/tests.rs` waits: `FAKE_WAIT` (10 s literal) → `WAIT = budget::TEST_WAIT` (also in `otp_tests.rs`, `suspend_tests.rs`); probe deadlines of tests whose subject is not the deadline: `Duration::from_secs(10)` → `NO_LOAD_PROBE` (40 s, from the budget) | the first loaded run after the copy-check change failed `shutdown_during_probe` at 10.45 s: "the fake never wrote ready" (`wait_for`'s 10 s covered the `--version` run of a new executable) | `waits_come_from_the_budget`; 3 loaded runs |
| `openconnect_tests.rs` `Fixture::verify` → `verify_in_unhurried` (real check, 30 s budget) | same class: a `--version`-rule test with the 5 s copy check on its path | `platform::openconnect::` tests |

## Step-by-Step Instructions

1. `budget.rs`: `COPY_CHECK_RUN`, const assert, `bounds` test.
2. `copy_check.rs`: `CopyLayout::paths()`; `check_copy` returns it.
3. `openconnect.rs`: `NO_LOAD_COPY_CHECK`, `verify_in_unhurried` uses it, `verify_in_unchecked`.
4. `openconnect_tests.rs`: `verify_in_unchecked_skips_the_copy_check`, `no_load_copy_check_is_the_budget`.
5. `fake.rs`: `set_modes`, used by `new`; test.
6. `tunnel/tests.rs`: `config_for` → unchecked; `config_checked_for` for the two refusal tests; rework `each_failure_line_sets_the_exit_reason`.
7. `tunnel/killswitch_tests.rs::start`, `platform/process.rs` tests → `verify_in_unchecked`.
8. Lint, types, the changed tests; loaded runs.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards | pass | one guard (cfg(test) bypass), by construction; threat line and closed caller list above |
| 2 Kinds | pass | two kinds of test (copy check subject / not), closed list; `grep -rn verify_in_unhurried crates` → 4 files, each classified in Siblings |
| 3 Locks | N/A — no lock |
| 4 Tests | pass | each AC, §8, §9b, §13 line has a row |
| 5 Known limits | pass | e2e sibling and per-FakeDir cost listed |
| 6 Siblings | pass | `grep -rn "verify_in_unhurried\|config_for\|FakeDir::new" crates` → rows above |
| 7 Doc fixes | pass | `grep -rn "kill-switch tests" crates/test-support`, `grep -n KF-007 docs/03-backlog/known-failures.md` |
| 8 Outbound | N/A — none |
| 9 Stale text | pass | no open decision |
