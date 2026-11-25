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
