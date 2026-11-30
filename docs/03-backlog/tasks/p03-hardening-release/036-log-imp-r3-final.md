# 036 round 3 final runs (merged HEAD 60efcc7)

## Commands run

| command                                                                                                                                                                     | exit                                                                                                                                                                          | SHA     |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| `cargo fmt --all --check`                                                                                                                                                   | 0                                                                                                                                                                             | 60efcc7 |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings`                                                                                                      | 0                                                                                                                                                                             | 60efcc7 |
| `cargo check --no-default-features`                                                                                                                                         | 0                                                                                                                                                                             | 60efcc7 |
| `cargo nextest run -p cli -p agent --test bundle_check --test control_socket --test logging_cli --test cli_e2e --test run_table --test helper_xpc_e2e --test release_check` | 0 (81/81 pass, 6 slow)                                                                                                                                                        | 60efcc7 |
| `cargo nextest run -p ocui-core`                                                                                                                                            | 1: only `boundaries core_has_no_os_or_runtime_dependency` and `test_support_depends_only_on_its_closed_list` fail: known (KF-003, core depends on quick-xml, from origin/dev) | 60efcc7 |
| `make security`                                                                                                                                                             | 0 (all scanners passed; gitleaks clean, KF-017 cleared on dev)                                                                                                                | 60efcc7 |
| `node scripts/claims-scan.mjs`                                                                                                                                              | 0 (176 lines listed, none new to the merge; round 3 claims cleared in 036-log-imp-r3.md)                                                                                      | 60efcc7 |

## Not run

| what                                                        | why                                                               |
| ----------------------------------------------------------- | ----------------------------------------------------------------- |
| `crates/agent/tests/support/packaging.rs` as its own target | helper module, exercised by bundle_check and release_check (pass) |
| full gate                                                   | run: quick                                                        |

## Class sweep

| finding           | class | siblings | result |
| ----------------- | ----- | -------- | ------ |
| n/a (merge rerun) | n/a   | n/a      | n/a    |

## Notes

| item                                           | note                                                                                                                                |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `test_support_depends_only_on_its_closed_list` | fails with the same cause as KF-003 (core dep list now includes quick-xml); not registered separately, reported to the orchestrator |
