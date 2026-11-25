# 003 — implementation log, round 1

run: quick · mode: build · code commit: 30b8bbc

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | 30b8bbc |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features && cargo nextest run --workspace --no-fail-fast -E '<filter below>' && cargo test --doc -p ocui-core"` → 96 nextest tests passed, 2 doctests passed (incl. `compile_fail`) | 0 | 30b8bbc (clean tree) |
| filter: `package(ocui-test-support) \| (package(ocui-core) & (test(~logging::) \| test(~redact::) \| binary(logging_init) \| binary(boundaries))) \| binary(logging_cli) \| binary(logging) \| binary(ping_helper_cli) \| binary(agent_e2e) \| binary(hostile) \| binary(lifecycle) \| binary(round_trip) \| binary(tray_quit) \| ((package(agent) \| package(helper)) & (test(~cli::tests::) \| test(=tests::classify_home_kinds) \| test(=tests::log_sink_without_home_is_unusable) \| test(=tests::startup_lines_carry_no_path) \| test(=tests::log_sink_is_stderr_unless_root)))` | — | — |
| `make x CMD="cargo deny check licenses bans sources"` (licence probe) | 0 | 30b8bbc + uncommitted (none in Cargo files) |
| mutation probe: G4 `dated_name` → prefix-only, G3 `symlink_metadata` → `metadata`; ran `prune_keeps…`, `symlinked_dir…`, `non_directories_are_refused…` → 3 FAIL; sources restored | 1 (expected red) | pre-commit |
| `node scripts/claims-scan.mjs -- crates README.md docs/01-technical-specs` | 0 | pre-commit |

| files edited |
| --- |
| `Cargo.toml`, `Cargo.lock`, `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md` |
| `crates/core/{Cargo.toml, src/lib.rs, src/redact.rs, src/logging/{mod,date,dir,level,rolling,spec}.rs, tests/boundaries.rs, tests/logging_init.rs}` |
| `crates/test-support/{Cargo.toml, src/lib.rs}` (new member `ocui-test-support`) |
| `crates/agent/{Cargo.toml, src/cli.rs, src/lib.rs, src/main.rs, src/platform/{mod,macos}.rs, tests/ping_helper_cli.rs, tests/tray_quit.rs, tests/logging_cli.rs}` |
| `crates/helper/{Cargo.toml, src/cli.rs, src/lib.rs, src/main.rs, src/platform/{mod,macos}.rs, tests/common/mod.rs, tests/hostile.rs, tests/agent_e2e.rs, tests/logging.rs}` |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| log lines now reach stderr through the writer thread | test reads a child's stderr right after an action | `grep -n "stderr()" crates/helper/tests/*.rs crates/agent/tests/*.rs`: hostile.rs:209, :263 (live Helper); agent tests read stderr only after exit (`output()`) | hostile.rs uses new `Helper::stderr_with(needle)` (polls up to `WAIT`); agent sites need nothing (guard flushes before exit) |
| spawned `agent` writes to `$HOME/Library/Logs` | test binary writing into the real home | `grep -n "Command::new" crates/*/tests/*.rs`: `ping_helper_cli.rs`, `tray_quit.rs`, `agent_e2e.rs`, `logging_cli.rs` | each sets `HOME` to a temp dir (or removes it in I7) |
| symlink-safe path check (G3, G5) | `lstat` before use of a log path | `dir.rs::prepare_dir` (dir), `rolling.rs::open_day` (dated file), `rolling.rs::prune` (delete candidates) | all three use `symlink_metadata`; tested by T23/T24/T24b, T25, T5 |
| redaction shapes (G1) | value printed through `Debug`/`Display`/error chain/panic | field `?`, message `{:?}`, struct field, error `%`, `Redacted` `?`/`%`/`{:#?}`, chain `?`/`%`/walk/`{:#?}`, error enum `{:#?}`, panic | one table (`redact::tests::shapes`) at 5 levels through capture (T15) and file (T18); T15b, T17 |

## Notes

| item | note |
| --- | --- |
| claim: `logging/mod.rs` "the `RUST_LOG` environment variable is never read" | cleared by I4 `rust_log_has_no_effect`, I5 `helper_level_and_rust_log` (no `EnvFilter` exists in the build) |
| claim: `logging/mod.rs` "the thread that logs never waits for a write" | cleared by T28 `stalled_writer_never_blocks_the_caller` (lossy, bound `LINE_BUFFER`) |
| claim: `rolling.rs` "`write` always returns `Ok(buf.len())`" | cleared by T26 `write_errors_are_swallowed` (failing writer and refusing opener) |
| claim: `rolling.rs` prune "Only regular files … named exactly `<binary>.log.<YYYY-MM-DD>` … every other entry stays" | cleared by T5 (planted list incl. dir, symlink, invalid dates) + mutation probe |
| claim: `redact.rs` "`Debug` … and `Display` print `[redacted]` for every `T`" | by construction (one generic impl); T17 with test-defined `Planted` |
| claim: `test-support` "a dev-dependency of each, never a normal one" | cleared by T30 `test_support_is_only_a_dev_dependency` |
| claim: `log_startup` "They carry no path" | cleared by T33 `startup_lines_carry_no_path` (agent and helper) |
| claim: README "stderr with one `log_dir_unusable` warning when that directory can't be used or `HOME` is unset, empty or relative" | cleared by T23, T24, I6, I7 |
| claim: `LogHandle` "dropping it flushes the queued lines (waiting at most about a second)" | `tracing-appender` 0.2.5 `WorkerGuard::drop`: 100 ms to enqueue shutdown + 1000 ms for the worker; read in source |
| deviation: dir mode | `prepare_dir` sets exactly `dir_mode` whenever the mode differs (narrows a wider mode, as planned; also widens a narrower one such as `0500` so the dir stays usable) |
| deviation: fallback warning level | the `log_dir_unusable` warning goes through its own WARN-level subscriber on the same writer, so it appears once even at `--log-level error` (T23/T24/T36 build at `Error`) |
| deviation: reopen of a full day | a file is treated as full on reopen when it ends with `log file full\n` or has no room for that line (T8 + `reopening_a_file_with_no_room_for_the_marker_writes_nothing`) |
| Known limit 12 | verified: `tracing-appender` 0.2.5 `prune_old_logs` filters by `starts_with(prefix)` only, so `agent.log.notadate` would be deleted |
| test names vs plan | T24/T24b → `logging::tests::non_directory_log_dir_falls_back_to_stderr_once`; T9b → `date::tests::{proptest_round_trip, parse_strict_table}`; I3b → `helper tests/logging.rs::bad_log_level_exits_2_and_binds_nothing`; extra: `rolling::tests::{one_byte_under_the_boundary_still_fits, clock_backwards_past_seven_newer_files_keeps_the_current_one, existing_file_with_wider_mode_is_narrowed}`, `dir::tests::{missing_dir_is_created_with_its_mode, parent_that_is_a_file_gives_an_io_problem}`, `logging::tests::stderr_sink_writes_to_stderr_without_warning`, `redact::tests::struct_debug_shows_both_markers`, `test-support tests::events_from_another_thread_are_not_captured` |
| helper harness | `Helper::start_at` now builds a `Command` and calls new `Helper::from_command` (used by `tests/logging.rs` to set `HOME`/`RUST_LOG`/cwd) |
| clap help | `--log-level` help text shows `` `RUST_LOG` `` with backticks (clippy `doc_markdown`) |
