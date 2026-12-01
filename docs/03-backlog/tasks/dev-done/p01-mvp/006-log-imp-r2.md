# 006 — implementer, round 2 (small fix)

run: quick · mode: fix · size: small · code commits d104462, 8472fb0

## Commands run

| command                                                                                                                                                                                                           | exit                                                                                                                                         | SHA                                                |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| `make security`                                                                                                                                                                                                   | 0 (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep: "all scanners passed"; security-db already present)                              | d104462 (uncommitted at run time: none in crates/) |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace --all-features -E 'package(helper) \| package(ocui-test-support)'"` | 1: 132 run, 131 passed, 1 failed = `platform::openconnect::tests::flood_and_first_line_boundaries` ("slow": a < 4 s timing assert, task 005) | 8472fb0                                            |
| same, `-E 'package(helper) & test(flood_and_first_line_boundaries)'` (rerun alone)                                                                                                                                | 0 (passed)                                                                                                                                   | 8472fb0                                            |
| `pgrep -f 'pins/openconnect' \| wc -l` after the run                                                                                                                                                              | 0                                                                                                                                            | 8472fb0                                            |

Files edited: `crates/test-support/src/bin/fake-openconnect.rs`, `crates/test-support/src/fake.rs`, `crates/test-support/tests/fake_bin.rs` (new), `crates/helper/src/tunnel/tests.rs`, `crates/helper/tests/tunnel_e2e.rs`.

## Not run

| what                                           | why                                                                                                                              |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| preflight, test-related                        | run level quick                                                                                                                  |
| core and agent tests                           | unchanged this round                                                                                                             |
| `flood_and_first_line_boundaries` in the batch | flake: load-sensitive timing assert (not a race test); failed under the parallel batch, passed alone. Not this task's code (005) |

## Class sweep

| finding    | class                                       | siblings checked                                    | fixed / tested                                       |
| ---------- | ------------------------------------------- | --------------------------------------------------- | ---------------------------------------------------- |
| F1         | semgrep-flagged env reads in test code      | `grep -rn "current_exe\|args_os\|env::args" crates` | 4 annotated; `make security` 0                       |
| orphans    | test leaves a child process running         | all fake-starting tests (unit, platform, e2e)       | `finish()` / `stop()` assert no spawned pid survives |
| stale fake | a test binary of another member not rebuilt | test-support bins (1)                               | integration test forces the build                    |

## Notes

| item                                      | detail                                                                                                       |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| orphans on the host                       | the 12 left by earlier runs were killed (`pkill -f "pins/openconnect --protocol=gp"`, my own test processes) |
| why the check is per test, not per module | `finish()`/`stop()` run inside each test, so a leak fails the test that caused it                            |
