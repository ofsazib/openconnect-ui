# 014 — review round 1

verdict: FAIL
mode: normal
pass_sha: 646945500acd2d1510798347e72b254aec0dedd5

run: quick. Full gate not run, by policy. `test-related` and preflight were not run either (run: quick forbids them). I ran the new and changed tests directly, plus lint and types.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

- `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -D warnings`: clean.
- `cargo nextest run` with the implementer's filter, widened to `password_prompt::`, `ui::controller` and `password_prompt_flow`: 355 run, 353 passed, 2 failed.
  - The failures were `helper::hostile other_uid_subscribe_is_peer_rejected` and `other_uid_cookie_connect_is_peer_rejected`, both `BrokenPipe` at `common/mod.rs:260`.
  - 4.3: rerun alone once, both pass.
  - Both tests predate this task and the diff doesn't change them (note N1).
- `disconnect_while_connect_pending` passed in this run.
- 4.2 was not run (run: quick).

## Plan-review findings (by id)

| id                                                                                           | result                                                                                                                                                                              |
| -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1: a late or duplicate `State(Suspended)` undoes a user Cancel/Disconnect or restarts a run | Fixed. `suspend_handled` and `suspend_cancelled` are checked first in `on_suspended` (`reconnect/mod.rs`). T-G1a–e exist and pass. My probes c1–c8 also hold (table below)          |
| G2: the observer test needs `unsafe`                                                         | Fixed. The test is `platform/power.rs::tests::observer_forwards_will_sleep_and_did_wake`, with one-call `unsafe` and `// SAFETY:`. There is no `tests/power_observer.rs`. It passed |
| G3 [wording]                                                                                 | Applied (task doc KL 4–13)                                                                                                                                                          |

## Post-merge fix (789e27d) and merge resolutions

- `begin_prompt_connect` from `Suspended`: consistent. The menu `Connect` is enabled there, and the Helper accepts `Connect` from `Suspended` (probe H13/H3 cells).
- The prompt and attempt rows for `Suspended` match the impl log's decision table.
- `controller.rs`: monitors start in `new` and are dropped first in `shutdown`; prompt fields kept. OK.

## Findings (most severe first)

### F1: A wake run's give-up is hidden behind "Paused for sleep" while the Helper stays `Suspended` (FR-RECON-004 "notify")

- **Where:** `crates/core/src/ui_model/mod.rs` `icon_and_status`. The `TunnelState::Suspended` row wins whenever the policy view is `GaveUp`; only `Idle`/`Exited` show the give-up text.
- **How it happens:** a wake run whose attempt never sends `Connect` (`KeychainLocked`, `KeychainDenied`, `NoPassword`) gives up with the Helper still `Suspended`, and `Suspended` is not read-once. The menu then reads `Paused for sleep — Work` with the Disconnected icon, on an awake Mac, indefinitely. The user never sees why reconnecting stopped. A Keychain locked on wake is a realistic trigger.
- **Reproduced:** temporary probe (core integration test, deleted). Policy `woke()`, then `Outcome(KeychainLocked)`, then view `GaveUp{KeychainLocked, 1}`. `UiModel` with Tunnel `Suspended`:
  - `status="Paused for sleep — Work" icon=Disconnected`.
  - Same with `NoPassword`.
  - Control with Tunnel `Exited`: `"Error: no saved password — gave up after 1 attempt"`.
- **Class:** the precedence of a new Tunnel state over the policy's give-up row (§9b 009 view model × 010 give-up).
- **Fixed looks like:** a Tunnel `Suspended` with reconnect `GaveUp` shows the give-up row, exactly as `Idle`/`Exited` do. Add a test row in `ui_model/prompt_tests.rs` or `reconnect_tests.rs` (`GaveUp{KeychainLocked|NoPassword}` × Tunnel `Suspended` → `Error: … gave up after 1 attempt`). Add a §2/§4c doc line: "`Paused for sleep` unless the policy gave up".
- **Clarification for the orchestrator:** task §2 says Tunnel `Suspended` → `Paused for sleep`; FR-RECON-004 says give up "and notify". If the domain decides the current precedence is intended, this becomes a doc line plus an accept.
- `needs permanent test`.

| shape                                                    | result                                               |
| -------------------------------------------------------- | ---------------------------------------------------- |
| wake run `KeychainLocked`, Helper `Suspended`            | `Paused for sleep — Work` (give-up hidden)           |
| wake run `NoPassword`, Helper `Suspended`                | `Paused for sleep — Work` (give-up hidden)           |
| wake run `KeychainDenied`                                | same code path (`give_up`), hidden                   |
| same give-up, Tunnel `Exited` (control)                  | `Error: no saved password — gave up after 1 attempt` |
| `Resuming` budget give-up (KL13), Tunnel `Disconnecting` | `Disconnecting…` (give-up also hidden; KL13 path)    |

Probe code (core `tests/`):

```rust
let mut r = woke(); // Connected, Sleep, Disconnecting, Suspended{p,at}, Wake → Attempting
let id = cur(&r);
r.feed(Input::Outcome { id, outcome: AttemptOutcome::KeychainLocked });
let mut m = UiModel::new(vec![ProfileEntry { id: p(), name: ProfileName::try_from("Work").unwrap() }], false, t0);
m.on_state(TunnelState::Suspended { profile_id: p(), at: W }, t0, W);
m.on_reconnect(r.pol.view());
assert!(m.view(t0).status.contains("gave up")); // fails: "Paused for sleep — Work"
```

## Probes (4b)

| probe                                                                                 | result                                                                                            |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| c1: Cancel in a wake run's `Attempting`, then `Suspended{p,at}` redelivered `first`   | 0 attempts, `Idle`                                                                                |
| c2: `Resuming` + `Quit`, then late `Suspended`                                        | 0, `Idle`                                                                                         |
| c3: `Resuming` + `ProfileGone`, late `Suspended` (unknown)                            | 0, `Idle`                                                                                         |
| c4: `GaveUp` from a wake run, then `Sleep`/`Wake` again with Helper still `Suspended` | 0, `GaveUp` kept                                                                                  |
| c5: wake offline → `Offline{p,1}` + Cancel, then `NetworkBack`                        | 0, `Idle`                                                                                         |
| c6: `UserDisconnect` while asleep before the Helper state, then `Suspended`, `Wake`   | 0, `Idle`                                                                                         |
| c7: Cancel in `Resuming`, late `Suspended` consumed, user reconnects, new sleep cycle | 1 attempt (the flag doesn't leak)                                                                 |
| c8: Cancel in a normal `Waiting` run, peer reconnects, sleep cycle                    | 1 attempt (the flag doesn't leak)                                                                 |
| H1–H3: real Helper, `ignore-hup`, during `Stopping{Hup}`: Status / Kick / Connect     | `Disconnecting` / `Refused{NotConnected}` / `Refused{AlreadyConnected}`                           |
| H4: two overlapping `Suspend`s on two connections (Barrier)                           | both `Suspended{Terminated}`; fake saw one `HUP`                                                  |
| H7/H8: Kick / Suspend in `Suspended`                                                  | `Refused{NotConnected}` both                                                                      |
| H9–H12: `"suspend"` lowercase, duplicate `type`, `"pid":null`, array body             | `UnknownCommand`, `Malformed`, `Malformed`, `Malformed`                                           |
| H13/H14: Disconnect in `Suspended`                                                    | `Disconnected{Clean}`, then `Idle`; one spawn total                                               |
| UI: Tunnel `Suspended` menu items                                                     | no `Disconnect` item (`active()` = None); Quit exits without asking (`tunnel_up` false) (note N2) |

## Non-blocking notes

- **N1 (defer: helper test-harness task).** These are pre-existing, timing-dependent failures in helper e2e tests: `other_uid_*` (reproduced here, `BrokenPipe` on the request write after the Helper rejected the peer and closed) and `disconnect_while_connect_pending` (implementer). Neither test is changed by 014, and `common/mod.rs` is untouched. Each passes alone. The fix is in the harness: tolerate `EPIPE` on the write, then read the reply.
- **N2 (accept with a flag, or defer to a menu task).** While the Tunnel is `Suspended` the menu has no `Disconnect`. After a Cancel or a give-up, the only exit from `Suspended` is a `Connect`, and the cookie stays. A relaunched Agent then resumes at once from the first `Suspended` state, with no age check on `at` (planned "Agent started while Helper Suspended", KL10). D5 is only reachable by a raw peer.
- **N3 (process).** The plan's Test Table still names pre-rename tests (`sleep_wake_flow.rs::*`, `suspend_with_hup_exiting_child_is_hangup`, `hundred_kicks_in_a_second_signal_once`, `quit_in_suspended_goes_idle`). The impl log Notes map them; I checked that the replacements exist.
- **N4 ([wording], optional).** Task §8 KL7 and plan KL7: "Only a primary named `en<digits>` counts" → "Only a primary named `en` + 1 to 3 digits counts". The code is `en` + 1..=3 digits.
- **Owner Q (status after give-up), judged:** a real finding (F1).
- **Owner Q (flaky `disconnect_while_connect_pending`), judged:** pre-existing harness flake (N1), not caused by 014.

## Commands run

| command                                                                                                                           | exit                           |
| --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| `git fetch origin`                                                                                                                | 0                              |
| `node scripts/test-evidence.mjs check --app app --task-doc <014 task doc>`                                                        | 1 (reuse: no)                  |
| `make tools-up`                                                                                                                   | 0                              |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"`           | 0                              |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E '<014 filter + password_prompt, controller, password_prompt_flow>'"` | 100 (2 pre-existing flakes)    |
| `make x CMD="cargo nextest run -p helper --test hostile -E 'test(/other_uid_subscribe…                                            | other_uid_cookie_connect…/)'"` | 0   |
| `make x CMD="cargo test -p ocui-core --test zz_probe_rev014_r1 -- --nocapture"` (probe, deleted)                                  | 0                              |
| `make x CMD="cargo test -p helper --test zz_probe_rev014_r1 -- --nocapture"` (probe, deleted)                                     | 0                              |
| `make security`                                                                                                                   | 0                              |
| `node scripts/claims-scan.mjs`                                                                                                    | 0                              |
