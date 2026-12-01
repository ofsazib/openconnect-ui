verdict: PASS
mode: normal
pass_sha: 86a9bd890cd80e8f7a96be64eb0705e29397c2bc

# 037 — review round 2 (normal)

run: quick. Full gate not run, by policy; test-related not run (run level quick); scoped to the diff's new and changed tests. Whole task reviewed from scratch, plus every round 1 finding (normal F1, F2; security F1) re-checked.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## 4.1 new tests / lint / types

- `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -D warnings`: exit 0.
- ocui-core `control::`, `instance::`, `ui_model::`: 152 passed (incl. `only_the_canonical_form_decodes`, `canonical_refuses_every_other_encoding`, `activate_shapes` +11, `hostile_request_bodies_are_refused` +4).
- agent/cli `control_socket`, `control_flow`, `control_accept`, `menu_flow`, `single_instance`, `tray_quit`, `profiles_startup`, `run_table`: 110 passed (incl. `hand_over_during_the_quit_wait_is_not_acked`, `hand_over_closes_with_every_quit_choice`, `activate_after_the_gate_closes_gets_no_reply`, `activate_gate_forwards_only_while_open` (race test), `activate_as_a_command_after_quit_is_refused`, `two_agents_launched_together_one_runs_20_times`).
- agent lib (`profiles::|cli::tests|codesign|reopen|tray::tests|runtime::control|handover`): 26 passed.
- 4.2 test-related: not run (run level quick).
- `make security`: exit 0, all scanners passed.

## Round 1 findings re-checked

| finding | status | evidence |
| --- | --- | --- |
| normal F1 (Activate acked during the Disconnect-and-Quit wait) | fixed | `ActivateGate` closed in `ask_quit` (every answer but Cancel), `Effect::Exit`, `shutdown`; check and send under one lock. The r1 probe is now the permanent test `hand_over_during_the_quit_wait_is_not_acked` (`Err(Closed)`, no `UiMsg::Activate`, then `Absent` after exit). Every exit path (`finish` ← `Control::Exit`, `tray_failed`, perf deadline, end of `run_app`) goes through `shutdown`. The window left (acked before the Quit is chosen) is Known limit 12 and H8 |
| normal F2 / security F1 (G2 map-form bypass) | fixed (class) | `control::canonical` backs both `decode_request` and `decode_reply`; real-process probes below |
| 036 `Target` map-form sibling | fixed in the same change | `{"Default":null}`, `{"Default":{}}` → `Malformed` (test and real socket) |

## Findings

None blocking.

## Probes (new or differing from the impl log)

| probe | result |
| --- | --- |
| real `agent` (debug, temp HOME, absent mach service) socket: `what` `{"Menu":null}`, `{"Settings":null}`, `{"Menu":{}}`, `{"Settings":{}}` | Malformed ×4 (r1 bypass closed) |
| real socket: `Connect` `profile` `{"Default":null}`, `{"Default":{}}`, `{"Name":{"x":null}}` | Malformed ×3 |
| real socket: `Disconnect` with `"x":null`, `List` with `"zz":{}`, duplicate `what` | Malformed ×3 |
| real socket: `Hello` `version` `1.0`, `"1"`, `{"1":null}`, duplicate `version` | Malformed ×4 |
| real socket: reordered keys (`{"what":"Menu","type":"Activate"}`, `{"version":1,"type":"Hello"}`), whitespace + `u` escape in `"Menu"` | accepted (value equality, not bytes; legitimate encodings keep working) |
| real processes: first Agent `--perf-quit-after-secs 3`, second launched at 2.80–3.10 s (6 offsets) | each run: either handed over and the menu shown (`activate what="menu"`) before the first quit, or the second took the lock (`instance_lock_taken` ×2); never a hand-over acked and then dropped |
| in-process Quit-choice matrix (Idle → Quit, KeepRunning, DisconnectAndQuit, Cancel) with a Hello'd connection open before the Quit | `hand_over_closes_with_every_quit_choice`: no reply for the three quits; Cancel → `Activated` and the menu opens (ran, passes) |
| gate close vs forward race (4 threads × 50 × 50) | `activate_gate_forwards_only_while_open` passes: no send after `close` returned |

## Notes (non-blocking)

- accept: app.md:173 and task §8b say "only the exact JSON the decoded message encodes to". The check compares JSON values, so key order, whitespace and escapes may differ (probed above). This is the intended meaning (RFC 8259 objects are unordered), and `canonical`'s doc comment says "objects compared as maps".
- accept: on the non-user exit paths (`--perf-quit-after-secs` deadline, `tray_failed`), the gate closes in `shutdown` and not when the exit decision is made. An `Activate` acked in the few microseconds between the two can be dropped. These paths are for perf, test or error cases only, and the result is the same as Known limit 12. No guard, lock or secret is weakened. The gate's `Mutex` is held only around a non-blocking proxy send.
- accept: Known limit 12 (an Activate acked while the Quit question is open, then Quit chosen → no Agent) is a stated residual of design D2 (the runtime sends the ack). Closing it would mean acking from the main thread.
- deferred (orchestrator, not re-raised): the Helper IPC decoder's possible map-form gap.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc …037-….md` | 1 (reuse: no) |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/^control::/) \| test(/^instance::/) \| test(/^ui_model::/)'"` | 0 (152) |
| `make x CMD="cargo nextest run -p agent -p cli --test control_socket --test control_flow --test control_accept --test menu_flow --test single_instance --test tray_quit --test profiles_startup --test run_table"` | 0 (110) |
| `make x CMD="cargo nextest run -p agent --lib -E 'test(/profiles::\|cli::tests\|codesign\|reopen\|tray::tests\|runtime::control\|handover/)'"` | 0 (26) |
| `make x CMD="cargo build -p agent"` | 0 |
| real-process socket probe (python3 client, temp HOME; deleted) | 0 |
| real-process quit-deadline timing probe × 6 (temp HOME; deleted) | 0 |
| `node scripts/claims-scan.mjs` | 0 |
| `make security` | 0 |
