# 010 — implementation log, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all -- --check"` | 0 | d06e592 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | d06e592 |
| `make x CMD="cargo nextest run -p ocui-core reconnect:: tunnel:: ipc:: ui_model::"` (57 + 42 tests over two runs) | 0 | d06e592 |
| `make x CMD="cargo build -p ocui-test-support --bins"` + `cargo build -p agent --bins` (fake-openconnect for helper tests) | 0 | 124dda3 |
| `make x CMD="cargo nextest run -p helper --no-fail-fast -E 'test(tunnel) \| binary(subscribe_e2e)'"` (45 tests) | 0 | 124dda3 |
| `make x CMD="cargo nextest run -p agent --lib --test menu_flow --test reconnect_flow --no-fail-fast"` (71 tests) | 0 | d06e592 |
| `make x CMD="cargo nextest run -p agent --test tray_quit --test off_main_thread"` | 0 | d06e592 |
| mutation probes M1–M4 (see _Notes_), each reverted | — (red as expected) | d06e592 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 → `merge-dev` | d06e592 |
| `node scripts/claims-scan.mjs` | 0 (61 lines, all under `docs/03-backlog/`) | d06e592 |

Files edited: `crates/core/src/{lib.rs,tunnel.rs,ipc/tunnel.rs,ipc/message.rs}`, `crates/core/Cargo.toml`, `crates/core/src/reconnect/{mod.rs,tests.rs}` (new), `crates/core/src/ui_model/{mod.rs,view.rs,tests.rs,reconnect_tests.rs}` (last new), `crates/helper/src/tunnel/{mod.rs,tests.rs}`, `crates/helper/tests/subscribe_e2e.rs`, `crates/agent/src/{lib.rs,runtime/mod.rs,runtime/cookies.rs,runtime/helper_client_tests.rs,ui/controller.rs,ui/tray.rs}`, `crates/agent/src/runtime/{reconnect.rs,reconnect_tests.rs}` (new), `crates/agent/tests/{menu_flow.rs,reconnect_flow.rs}` (last new), `010-log-plan.md` (status column).

## Not run

| what | why |
| --- | --- |
| final writing runs, `make security` | `merge-recheck --pre-review` → `merge-dev` (origin/dev moved: `crates/helper/src/cli.rs`, `crates/helper/src/lib.rs`, `crates/helper/src/platform/openconnect.rs`, `crates/helper/tests/common/mod.rs`, `crates/helper/tests/install_script.rs`, `crates/helper/tests/tunnel_e2e.rs`, `crates/test-support/src/bin/fake-openconnect.rs`, `packaging/helper-install.sh`, `scripts/app-security.sh`, `scripts/tests/app-security.test.mjs`); a _Final runs_ spawn runs them on the merged HEAD |
| preflight, `test-related`, `check`, whole-suite runs | `run: quick` |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `Exited` gains `at`, `was_connected` | every constructor / pattern of `TunnelState::Exited` and `Input::ChildExited` | `grep -rn 'Exited {\|ChildExited' crates`: core tunnel (2 transitions + `state_of`), ipc tunnel `Debug`, message wire tests + proptest, helper actor `finish_exit`, helper tunnel tests, subscribe_e2e, cookies `keeper_msg` (+ `..`), helper_client_tests, ui_model tests, menu_flow | all updated; T12a/T12b/T12c |
| `wall − x` (R6) | wall-time subtraction | `grep -n 'wall' crates/core/src/reconnect/mod.rs`: trigger age, `start` age, `on_tick` age, `fail` budget | all `saturating_sub`; T5, T9 (future `at`, wall set back); probe M3 |
| give-up classification (G2) | `match` over `ExitReason` / `AttemptOutcome` / `CredentialError` / reply | `reconnect/mod.rs` `on_state` Attempting+Exited arm, `start`, `on_outcome`; `runtime/reconnect.rs` `outcome_of_read`, `outcome_of_reply` | inner matches have no `_` arm (reply map's `_` is the documented "any other reply" row); T4, T10, T25 |
| race in 009's `disconnect_then_connect_stores_next_cookie` (pumped the state only; the click's `DisconnectDone` could arrive later and keep the click pending) | test waits on one of two unordered results | `grep -n 'pump_until(|m| \*m == UiMsg::State' crates/agent/tests/menu_flow.rs`: other sites wait for a state that is not paired with a pending click result | fixed (waits for both); 3 isolated reruns + full file pass |

## Notes

| line | cleared by |
| --- | --- |
| `010-log-plan.md` lines (R1–R10, transition table, guards, Test table, Siblings, Self-review) | each names its test row (now `pass`) or a Known limit |
| task doc lines 45–46 (orchestrator-applied D10/D11) | T9, T19 (resume kinds), T12b (`was_connected`) |
| `010-log-orch.md`, `010-log-rev-r1-plan*.md` lines | reviewer/orchestrator prose, not this diff's claims |
| `controller.rs` "Sends to the driver never wait" | by construction: `tokio::sync::mpsc::unbounded_channel` `send` |
| `reconnect/mod.rs` `AttemptId` "Only `Policy` makes one" | by construction: private field, no constructor |
| `runtime/reconnect.rs` module table | T25 rows per outcome |

| probe | change | result |
| --- | --- | --- |
| M1 | trigger without `was_connected` | 3 core tests fail (T8, T9, T27) |
| M2 | last delay 64 s | 2 core tests fail (T1, T2) |
| M3 | `on_tick` age without `saturating_sub` | 2 core tests fail (T5 panics on underflow) |
| M4 | no cancel check before the socket | T17b fails |

| note for the orchestrator | |
| --- | --- |
| deviation | T13b: reconnect view rows in a new `ui_model/reconnect_tests.rs` instead of rows inside 009's table tests |
| `AttemptOutcome` for an encode error | `Failed(Unreachable)` (module table in `runtime/reconnect.rs`); unreachable in practice |
| merge | origin/dev moved in helper/test-support/packaging/scripts paths; this branch touches `crates/helper/src/tunnel/*` and `crates/helper/tests/subscribe_e2e.rs` only — `git grep 'Exited {\|ChildExited' origin/dev` in the moved paths finds no new constructor (only `crates/helper/src/tunnel/*`, which this branch already changed), so no new-field fixups are expected |

## Final runs (merged HEAD 9679ff2)

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (continue) | 9679ff2 |
| fmt check + clippy -D warnings | 0 | 9679ff2 |
| nextest core (85), helper (46), agent (73) as above | 0 | 9679ff2 |
| `make security` | 0 | 9679ff2 |
| `node scripts/claims-scan.mjs` | 0 (69 lines, all under docs/03-backlog) | 9679ff2 |
