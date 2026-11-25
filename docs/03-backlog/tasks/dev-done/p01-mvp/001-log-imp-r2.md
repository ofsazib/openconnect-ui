run: quick

# 001 — implementer log, round 2 (fix, small)

## Commands run

| command                                                                                                                                                                                                                                                                                                                                     | exit           | SHA                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------- | --------------------- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run -p ocui-core --all-features --locked"` (72 passed, clean tree; run before the stale result was read, so not a final run) | 0              | a401222               |
| mutation: `Invalid` line → the table line, `-E 'test(/hostile_field_values/)'` (restored after)                                                                                                                                                                                                                                             | red (1 failed) | a401222 + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                                                                                                                               | `merge-dev`    | a401222               |

| files edited                                                                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------- |
| `crates/core/src/profile/test_shapes.rs` (new), `crates/core/src/profile/{mod,text,protocol,options,server_url,codec_tests}.rs` |
| `docs/03-backlog/tasks/p01-mvp/001-log-plan.md` (T33 row, `## Fix Round 2`)                                                     |

## Not run

| what                          | why                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| preflight, test-related       | run level quick                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| final runs on the merged HEAD | `merge-recheck` → `merge-dev`: origin/dev moved in app code (task 003 merged: `crates/core/src/logging/*`, `crates/core/src/redact.rs`, `crates/agent/*`, `crates/helper/*`, `crates/test-support/*`, `Cargo.toml`, `Cargo.lock`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/core/tests/boundaries.rs`, `crates/agent/src/{lib,main}.rs`, `crates/agent/src/platform/*`, `crates/agent/tests/tray_quit.rs`, app.md, architecture.md) |

## Class sweep

| finding | class                                | siblings checked                                                                          | fixed / tested                                                                                                        |
| ------- | ------------------------------------ | ----------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| F1      | "each shape" row built from a subset | T02, T03, T05, T07, T09, T22, T23, T33, T65 (`grep -n "each" 001-log-plan.md` Test table) | T02/T03/T05/T07/T09/T33 share one table set; T22/T23 are already one row per shape; T65 claims a table of 3, not each |

## Notes

| line                                                                                                          | cleared by                                            |
| ------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `test_shapes.rs` //! "shared by the constructor tests and the file-load test T33 … so both run the same rows" | the six tests import the tables; T33 asserts 100 rows |

| item for the orchestrator | detail                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| merge needed              | origin/dev is not docs-only: task 003 (rolling logs) touched several files this task also changes (`Cargo.toml`, `Cargo.lock`, `crates/core/src/lib.rs`, `crates/core/tests/boundaries.rs`, `crates/agent/src/{lib,main}.rs`, `crates/agent/src/platform/*`, `tray_quit.rs`, app.md, architecture.md). Expect conflicts in `boundaries.rs` (core allow-list) and `main.rs` (start-up). |

## Fix after the dev merge (a75d996)

| command                                                                                                                                                                                                                                                                           | exit | SHA                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | --------------------- |
| `node scripts/merge-recheck.mjs --pre-review` (`continue`)                                                                                                                                                                                                                        | 0    | 43c5d47 + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run --workspace --all-features --locked"` (190 passed, clean tree) | 0    | 6a25c81               |

| failure                                | cause                                                                                          | change                                                                                                                                                           | test                                                                                     |
| -------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `profiles_startup.rs` both tests (T65) | after task 003 the Agent logs to `$HOME/Library/Logs/<bundle id>/agent.log.<date>`, not stderr | the test reads stderr plus every file in `ocui_core::logging::agent_log_dir(home)`; assertions unchanged (event, line + field text, no markers, file bytes kept) | `agent_start_logs_profile_load_failure_without_values`, `agent_start_logs_profile_count` |

| note                 | detail                                                                                                                      |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| plan T65 row wording | says "stderr has `profiles_load_failed`"; now read from the Agent log file (plus stderr). Plan not edited (log-only round). |
| `profiles.rs` tests  | still use `tracing-subscriber` (agent dev-dep added in the merge); not switched to `ocui-test-support::capture_logs()`      |
