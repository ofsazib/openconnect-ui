# 007 — implementation log, round 1

run: quick · mode: build · plan review: passed (`007-log-rev-r1-plan2.md`) · branch `task/007-parse-openconnect-output-into-connection-state-events`

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 6d0a92b |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace -E 'package(ocui-core) \| package(helper) \| package(ocui-test-support)'"` (326 tests, 326 passed; clean tree) | 0 | db1c1f3 |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(disconnect_during_drain_grace_is_clean)'"` (red before the fix: a later teardown stage than `Clean`) | 100 | 6d0a92b + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`merge-dev`) | 6d0a92b |
| `node scripts/claims-scan.mjs` | 0 (82 lines) | db1c1f3 |

| files edited |
| --- |
| `crates/core/src/openconnect/{parser.rs (new), mod.rs}`, `crates/core/tests/{openconnect_output.rs, fixtures/openconnect-9.21.txt}` (new) |
| `crates/core/src/ipc/{tunnel.rs, message.rs, mod.rs, session.rs}`, `crates/core/src/tunnel.rs`, `crates/core/src/profile/options.rs`, `crates/core/src/lib.rs`, `crates/core/Cargo.toml` |
| `crates/helper/src/platform/process.rs`, `crates/helper/src/tunnel/{mod.rs, start.rs, tests.rs}`, `crates/helper/src/server/{connection.rs, mod.rs}`, `crates/helper/src/lib.rs` |
| `crates/helper/tests/{subscribe_e2e.rs (new), hostile.rs, tunnel_e2e.rs}` |
| `crates/test-support/src/bin/fake-openconnect.rs`, `crates/test-support/src/fake.rs`, `crates/test-support/tests/fake_bin.rs`, `crates/test-support/Cargo.toml` (dev-dep `nix`, workspace), `Cargo.lock` |
| `README.md:4`, `docs/01-technical-specs/07-coding-standards/app.md:109-112`, `007-log-plan.md` (Test table status, T25/T23 wording, T42 row) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final writing run (`make test`, evidence report) | `merge-recheck --pre-review` → `merge-dev` (origin/dev moved: `.gitignore`, `scripts/test-evidence.mjs`, `scripts/tests/run-level.test.mjs`, `scripts/worktree-env.sh`); a _Final runs_ spawn runs it on the merged HEAD |
| `make security` | not in the quick run list; no new crate (only `nix` as a test-support dev-dependency, already a workspace dependency) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| A `Disconnect` / shutdown arriving after the child's reap but before its exit is fed (drain grace) armed the teardown timer, so the reply could become `Terminated` / `Killed` | an actor effect acting on a child that is already reaped | `Effect::Signal` (already `NoChild` when `child` is `None`), `Effect::SetTimer` (fixed: no timer while `exit_pending`), `Effect::WarnKilled` (only after a `Deadline`, which no longer fires), `Effect::Start` (machine refuses `Connect` until the exit is fed) | T42 `disconnect_during_drain_grace_is_clean` (red → green); shutdown uses the same `SetTimer` arm |
| Log sites formatting a state holding the IP / pin | `?state` Debug at a log site | `grep -rn "state = ?\|?state\|?signal\|?reason" crates/helper/src` → none left; `connection.rs` `log_reply`, actor `Publish`, drains use `kind()`; `Debug` of `Signal`, `ExitReason`, `TunnelState` redacts by construction | T09, T21, T28, T38 |
| A parser shape accepted on the wrong stream (plan review F1) | classifier ignoring the stream | every shape P1–P6 × both streams | T02, T04 (wrong-stream rows), T29 (stderr `Configured as` / `Connected as` at actor level) |
| Frames after `Subscribe` | session input after a mode switch | every request kind (6), every `IpcError` decode code, test-defined command, garbage, oversize, zero length | T18, T36 |

## Notes

| line | cleared by |
| --- | --- |
| `app.md:111` "one more than 64 events behind gets `Lagged`; any frame after it is refused and the connection closed" | T25 (64 / 65 boundary), T34 (socket level), T18 + T36 (every frame shape after `Subscribe` → error + EOF) |
| `parser.rs` module doc closed shape list per stream, "Nothing here logs" | T01–T04, T08; no `tracing` import in `parser.rs` |
| `process.rs` module doc "logs only the signal kind and ... its stream and unrecognized-line count; never line text" | the two `tracing::debug!` sites in `drain` / `forward` (fields `stream`, `signal = kind()`, `unrecognized_lines`); T28, T38 |
| `connection.rs` `serve_subscriber` doc (deadline, Lagged, any byte → frame → session error, EOF closes) | T34, T35, T36, T37 |
| `tunnel/mod.rs` module doc (exit fed after drains or `DRAIN_GRACE`; `TooManySubscribers` at 4) | T23 (×10), T24, T42, T26, T33 |
| `core/tunnel.rs` module doc (only `Running` takes signals; one `Publish` per change, last) | T11 (every phase × signal), T15 (proptest) |
| `ipc/tunnel.rs` "`Debug` prints neither it nor the assigned IP" | T21 |
| remaining claims-scan lines | all in `docs/03-backlog/tasks/p01-mvp/007-*` (task doc rows the orchestrator applied, plan, review logs): cleared by the Test table rows they name |

| note for the orchestrator |
| --- |
| `result: partial`, `reason: origin/dev moved` — merge `origin/dev`, then a _Final runs_ spawn runs the writing run. All 326 tests of the touched packages passed at db1c1f3 on a clean tree. |
| Deviation from the plan, T25: `Status` is polled until the last address is reported instead of a reading control subscriber (on the test's current-thread runtime a reading subscriber can itself fall more than 64 behind). Plan row reworded. |
| T23 has 7 rows (adds a mismatch line with a `$(…)` pin), 10 runs each; it takes ~30–70 s under parallel load (each run verifies and spawns the fake). |
| New fake mode `output-paced` (stdout one line per 1 ms) beyond the plan's three: T34/T35 need a burst a reading subscriber can follow while a stalled one fills its socket (macOS `net.local.stream.sendspace` / `recvspace` = 8192). |
| New test T42 + fix (Class sweep row 1), found by the self-review hostile-reviewer probe. |
| Top-3 hostile findings probed: (1) teardown timer after the reap → fixed (T42); (2) IP / pin through any `?` log → none (Debug redacted, T21, T28, T38); (3) a subscriber task stuck in `write_all` holding a slot → closed by the write deadline (T35). |

## Fix note: final-run failure at fb1e773 (resumed, round 1)

### Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo nextest run -p helper -E 'test(/platform::openconnect::tests::\|platform::process::tests::/)'"` | 0 (17/17) | 5fc6171 + uncommitted (pre-commit) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, origin/dev not moved) | 240b2bd |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace -E 'package(ocui-core) \| package(helper) \| package(ocui-test-support)'"` | 0 (326/326) | 240b2bd (clean tree) |

| files edited |
| --- |
| `crates/helper/src/platform/openconnect.rs` (test-only `NO_LOAD_DEADLINE`, `verify_in_unhurried`; `verify_in` shares `verify_in_within`; production `verify` / `verify_in` keep `VERSION_DEADLINE`) |
| `crates/helper/src/platform/openconnect_tests.rs` |
| `crates/helper/src/platform/process.rs` (tests module) |
| `crates/helper/src/tunnel/tests.rs` |

### Not run

| what | why |
| --- | --- |
| `make test` (writing run, evidence report) | blocked by the run-level guard at `quick` (expected) |
| preflight, test-related | run level quick |

### Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `flood_and_first_line_boundaries` failed at fb1e773: junit `openconnect_tests.rs:338` "8 KiB, no newline: slow" — result correct (`VersionUnsupported`), row took ≥ 4 s. Root cause: a wall-clock bound on a fake spawn; a freshly written fake takes up to ~3 s to start on this host (`v9_fake_returns_the_handle`, one spawn: 2.87 s / 2.97 s), so 7 rows cannot fit 4 s each under load (the test took 11.2 s and 19.1 s after the fix). Not a code defect: `read_capped` / `wait_and_read` unchanged | a test outcome decided by host speed instead of the code | every `elapsed()` / `Duration` bound and every `verify_in` / `verify_with(…, VERSION_DEADLINE)` use in `crates/` (`grep -rn 'elapsed()\|< Duration\|verify_in\|VERSION_DEADLINE' crates`) | fixed: the 4 s per-row bound removed (a blocked child still ends in `VersionTimeout`, which no row expects); every result-asserting verify in `openconnect_tests.rs`, `process.rs` tests and `tunnel/tests.rs` uses `NO_LOAD_DEADLINE` (60 s), so the 5 s deadline can't decide their result; the two timeout tests use `verify_timed()` (5 s), their fakes hold stdout `HOLD_SECS` = 300 s (was 10) and the upper bound is 30 s (was 7 s): it still separates the deadline from waiting out the child; `exited_parent_…` gains the `≥ VERSION_DEADLINE` lower bound |
| same | same | `tunnel/tests.rs:242/260` (lower bounds: deterministic); `tunnel/tests.rs:287` `< sigint_wait` (implied by the asserted `Clean` reply; kept); `tests/install_script.rs:1420` `< 8 s` (task 004 test, outside 007's scope; not touched); `--test-openconnect-dir` e2e path (binary keeps the 5 s production deadline) | recorded, not changed |

### Notes

| line | cleared by |
| --- | --- |
| `openconnect.rs` `NO_LOAD_DEADLINE` doc "60 s, 20 times the slowest fake spawn seen (2.9 s) … a fake that blocks still ends in `VersionTimeout`" | the constant; `flood_and_first_line_boundaries` (1 MiB tail row needs the drain, else timeout) |
| `openconnect_tests.rs` `HOLD_SECS` doc, timeout-test docs ("refused at the 5 s deadline", "upper bound tells the deadline from the sleep") | `slow_version_times_out_and_is_killed`, `exited_parent_with_a_child_holding_stdout_times_out` (`≥ VERSION_DEADLINE`, `< 30 s`, both pids gone) |

| note for the orchestrator |
| --- |
| The failing test and its timeout siblings come from task 005 (`openconnect_tests.rs`); changed here because they block 007's gate. Production code paths unchanged. |
| No new Test-table rows; plan Test table unchanged (all `pass`). |
| Final run at 240b2bd: 326/326; `make test` evidence run still needs a non-quick run level. |
