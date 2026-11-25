verdict: PASS (scoped)
mode: scoped
pass_sha: f115aa73fa8854b7965e39114c243489514b16f2

# 006 — review, round 2 (scoped)

run: quick · branch `task/006-helper-connect-disconnect-and-status-commands` · base `origin/dev` · diff `0d624b9..f115aa7` (code d104462, 8472fb0)

Full gate not run, by policy; scoped to the diff via test-related. Not run: preflight, test-related: run level quick.
Test results come from the implementer's r2 run (impl log `006-log-imp-r2.md`: helper + ocui-test-support,
132 run, 131 passed, 1 failed = `flood_and_first_line_boundaries`, passed when rerun alone; `pgrep -f pins/openconnect` → 0 afterwards).

## 4.0 Reuse check (app)

Not rerun this round: the previous result still applies (`reuse: no`; `security_sensitive`). Running tests: not run (quick).

## Scope re-check

| item                                        | result                                                        | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1 / r1-sec F1: `make security`          | fixed                                                         | `make security` → "all scanners passed", exit 0 at f115aa7. All 4 lines have a one-line reason plus `// nosemgrep: <rule id>` (`fake-openconnect.rs:27,72,101` (they moved), `fake.rs:56`), the same form as `keychain_main_thread.rs:28-29`. `git diff origin/dev...HEAD -- .semgrepignore scripts/app-security.sh` is empty                                                                                                                                    |
| sec note: fake children outlive tests       | fixed (pass path)                                             | All 15 `#[tokio::test]` in `helper/src/tunnel/tests.rs` end with `H::finish()`: actor shutdown, then `!alive(pid)` for every recorded pid. The 9 e2e tests that spawn end with `stop()`: SIGTERM, exit 0, every pid gone. The e2e tests that spawn nothing assert `spawned() == []`. `platform/process.rs` tests: the sentinel is SIGKILLed and reaped; the other children exit by themselves. Checked by parsing each test body for its end check (table below) |
| new `crates/test-support/tests/fake_bin.rs` | ok                                                            | Adding an integration test makes cargo build the package's `[[bin]]` for every `--workspace` test build. The test asserts `fake_bin()` canonicalizes to `CARGO_BIN_EXE_fake-openconnect`                                                                                                                                                                                                                                                                         |
| r1 F2 [process] Test table names            | confirmed                                                     | Plan rows T45 (two tests), T47, T57 and T58 now name `client_close_leaves_tunnel_running` / `killed_client_after_connecting_leaves_tunnel_running`, `sigterm_tears_down_before_exit_0`, `valid_connect_spawns_pinned_binary_with_005_argv` and `fake.rs` fixture; each exists (`grep -rn "fn <name>\b"`)                                                                                                                                                         |
| `flood_and_first_line_boundaries` failure   | pre-existing load-sensitive flake (task 005), not this task's | `crates/helper/src/platform/openconnect_tests.rs` is unchanged by the whole 006 diff. The failing assert is wall-clock (`start.elapsed() < 4 s`, line 338) under the parallel batch, and it passed alone. It is not a race test, and the code it exercises (`verify_with` / `--version` reader) is unchanged (006 only adds the cfg-gated `verify_in` wrapper). It is not in `known-failures.md`: per _Known flakes_ it needs its own follow-up task             |

## Class sweep (siblings)

| shape (F1 class: semgrep-flagged API in scanned code)                                                          | result                              |
| -------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| `fake-openconnect.rs` `current_exe` (tmp_root)                                                                 | suppressed with reason              |
| `fake-openconnect.rs` `args_os`                                                                                | suppressed with reason              |
| `fake-openconnect.rs` `current_exe` (exe record)                                                               | suppressed with reason              |
| `fake.rs` `current_exe` (`fake_bin`)                                                                           | suppressed with reason              |
| `fake-openconnect.rs` `vars_os`, `core/tests/boundaries.rs` `env::var`, `agent/src/platform/macos.rs` `var_os` | not flagged (whole-repo scan clean) |
| `.semgrepignore` widened instead                                                                               | no (unchanged)                      |

| shape (orphan class: a test leaves a fake child)                 | end check                                   |
| ---------------------------------------------------------------- | ------------------------------------------- |
| unit tests leaving the Tunnel `Running` (T20, T21, T22, T33)     | `finish()`: shutdown tears down, pids gone  |
| unit tests whose child exits or is torn down (T23–T29, T32, T34) | `finish()`                                  |
| unit tests that spawn nothing (T30, T35)                         | `finish()` + `spawned() == []`              |
| e2e tests leaving `Running` (T42, T43, T45a/b, T48) and T44      | `stop()`: Helper SIGTERM, exit 0, pids gone |
| e2e T46/T47                                                      | own `!alive(pid)` after the Helper exit     |
| e2e refusal tests (T41, T49, T50, T51, T54)                      | `spawned() == []`                           |
| `platform/process.rs` T31 sentinel                               | SIGKILL + `wait()` reaps it                 |

## Notes (non-blocking)

- N1 (defer: a test-support hygiene task; round 1 missed it): the end checks run only when a test reaches its
  last line. A test that panics earlier still drops its `H` / `Helper` (SIGKILL fallback in `Helper::drop`)
  with `kill_on_drop(false)`, so a failing test can still orphan its fake. A `Drop` on `FakeDir` that
  SIGKILLs every pid under `records/` would close the failure path too.
- N2 (defer: follow-up flake task): `platform::openconnect::tests::flood_and_first_line_boundaries` (005) times
  out its 4 s wall-clock assert under batch load. Add a `known-failures.md` / flake row and its own task.
- N3 (accept, wording): the plan's T58 row says "test at `fake.rs:247`"; after round 2 the doc comment is at
  `crates/test-support/src/fake.rs:249`.

## Not reviewed (scoped)

Everything outside the r2 scope. Round 1 (`006-log-rev-r1.md`) covered the rest of the task; no code outside
`crates/test-support/` and the two helper test files changed since 0d624b9.

## Commands run

| command                                                                                        | exit                      |
| ---------------------------------------------------------------------------------------------- | ------------------------- |
| `git fetch origin`                                                                             | 0                         |
| `git diff 0d624b9..HEAD` (stat, code, task doc, plan)                                          | 0                         |
| `make security`                                                                                | 0 ("all scanners passed") |
| `git diff origin/dev...HEAD -- .semgrepignore scripts/app-security.sh`                         | 0 (empty)                 |
| `python3 -I -` parse of each test body in `tunnel/tests.rs`, `tunnel_e2e.rs` for its end check | 0                         |
| `pgrep -fl pins/openconnect`                                                                   | 1 (none running)          |
| `grep -rn "fn <name>\b" crates` for the renamed Test table rows                                | 0                         |
