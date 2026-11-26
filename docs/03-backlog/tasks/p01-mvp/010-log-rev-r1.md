verdict: FAIL
mode: normal
pass_sha: 9dfb3e1

# 010 review, round 1 (normal)

Full gate not run, by policy. `run: quick`: no preflight, baseline or `test-related` (4.2 skipped by the spawn rule). Scoped to the diff `origin/dev...9dfb3e1`.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## 4.1 New and changed tests (run on the branch's working tree)

| run                                                                    | result                                                                                |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `cargo fmt --all -- --check`                                           | 0                                                                                     |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0                                                                                     |
| core: `reconnect`, `tunnel`, `ipc::`, `ui_model::` filter              | 87 passed                                                                             |
| helper: `test(tunnel) \| binary(subscribe_e2e)`                        | 46 passed                                                                             |
| agent: `--lib --test menu_flow --test reconnect_flow`                  | 71 passed                                                                             |
| `make security`                                                        | 0, all scanners passed                                                                |
| `node scripts/claims-scan.mjs`                                         | 74 lines, all under `docs/03-backlog/` (plan/log prose, cleared as the impl log says) |

4.2 `test-related`: not run (`run: quick`).

Plan check: steps 1–8 built; types, transition table, R1–R10, G1–G4 match the code. The plan2 note holds: `on_tick` computes `wall.saturating_sub(self.dropped_at)` (reconnect/mod.rs `on_tick`); `start` and `fail` saturate too. G2: `Attempting + Exited` and `on_outcome` use inner matches without `_`. Deviations: T13b rows are in a new `ui_model/reconnect_tests.rs`, not in 009's table tests (documented; accepted below). The controller sends `DriverMsg::Quit` only on `Exit`, not when the Quit wait starts. That has the same effect, because `Disconnect and Quit` while busy emits `Disconnect` → `UserDisconnect` (checked in `on_quit_answer`).

## Findings

### F1 (medium) A `Cancel reconnect` is undone by an Agent restart within 10 minutes: the policy resumes against the user's Cancel (AC6, G1)

- Where: `crates/core/src/reconnect/mod.rs` `on_state` trigger arm (`Idle | GaveUp` + `Exited{was_connected: true}`). The Helper's `Exited` is left as it is after `Cancel`, and nothing records the Cancel across runs.
- Repro (core probe, run): Connected → `Exited{net, at: W, true}` → `Waiting` → `Cancel` → `Idle`. A fresh `Policy` (Agent restart) gets that same state as `first` at wall W+60 → `Waiting`, and an attempt follows 2 s later. Same result for Cancel while `Attempting` (frame not yet sent) and a restart at W+120.
- Why it matters: AC6 says "Cancel reconnect stops the policy; no attempt follows". G1's threat line excludes only the Disconnect race across a restart (Known limit 9). Cancel is a deliberate user stop that the docs don't list. It happens without any race (Cancel, then quit and reopen the app, or log out and back in, within 10 minutes), and the app then reconnects the VPN on its own.
- Class: a user stop intent that the Helper's state doesn't carry, seen by resume after an Agent restart.
- Fixed looks like one of these. (a) Document it: add Known limit 10 to task doc §8 and plan _Known limits_, and add it to G1's threat line: "10. `Cancel reconnect` (while `Waiting`, or `Attempting` before the frame is sent) leaves the Helper's `Exited{was_connected: true}`; an Agent restart within 10 minutes of the drop resumes the policy (the Helper's state carries no record of the Cancel). Within one Agent run the Cancel holds." The orchestrator decides whether this is acceptable. (b) A code fix that makes Cancel last across a restart. That needs a design choice and is not in the plan.

| shape                                                                    | result                              |
| ------------------------------------------------------------------------ | ----------------------------------- |
| Cancel while `Waiting`, then restart at +60 s                            | resumes → FAIL                      |
| Cancel while `Attempting` (unsent), then restart at +120 s               | resumes → FAIL                      |
| user Disconnect racing the drop, then restart                            | resumes, documented (Known limit 9) |
| Cancel while `Waiting`, then the same state re-sent in the same run      | ignored (pass)                      |
| Cancel, then Helper-link resubscription in the same run (equal `Exited`) | ignored by `last` (pass)            |
| Quit while `Waiting`, then restart                                       | resumes, intended (§4c OS states)   |

## Probes (new or differing from the impl log)

| probe                                                                                         | result                                                                      |
| --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Plan matrix rows (T17b, T17, T18, T8, T10, T5/T6, T27, T25, T11/T22, T9/T19, T16)             | the named tests ran green in 4.1                                            |
| P-A Cancel + restart (2 shapes)                                                               | resumes: F1                                                                 |
| P-B resume with 1 s of budget left                                                            | deadline = now + 1 s; Tick → `GaveUp(BudgetExceeded, 0)`, no attempt (pass) |
| P-C wall clock set to 0 at Tick and at `fail`                                                 | no underflow; attempt at monotonic `until` (pass)                           |
| P-D `GaveUp(AuthFailed)` at drop, re-sent, then Connected, then new drop                      | ignored, then `Idle`, then `Waiting` (pass)                                 |
| P-E `Attempting`, `Connected` lost, `Exited{was_connected: true}`                             | counted as a failure → `Waiting{2}` (note N3)                               |
| P-F user Disconnect, then lag loses an external client's `Connecting`, then that tunnel drops | `Idle`, no reconnect (note N3)                                              |
| P-G 8 mixed failures (CookieRejected on Password, Idle after Sent, SpawnFailed)               | `GaveUp(TooManyFailures, 8)` (pass)                                         |
| `on_quit_answer` while `Attempting` + `Connecting`                                            | `Disconnect` → `UserDisconnect` stops the policy (pass, read and traced)    |

## Notes (non-blocking)

- N1 accept: T13b deviation. The reconnect view rows are in `core/src/ui_model/reconnect_tests.rs` rather than in 009's `view_table_every_state` / `menu_spec_*`. Behaviour is covered (T13, T14), and 009's tests are unchanged and green.
- N2 accept: the race fix in 009's `menu_flow::disconnect_then_connect_stores_next_cookie` (waits for both `DisconnectDone` and `Idle`) is sound and test-only.
- N3 accept: P-E and P-F come from a `Lagged` resubscription losing a state, the same class as Known limit 6.
- N4 accept: an Agent restart while an attempt's Tunnel is `Connecting` doesn't resume if that attempt then fails (first state `Connecting`, then `Exited{was_connected: false}`). This is in the Known limit 1 class.
- N5 accept: at `until` the status reads `… in 0 s…` until the driver's `Attempting` view arrives (sub-second).

## Commands run

| command                                                                                                                              | exit                                          |
| ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------- |
| `git fetch origin`                                                                                                                   | 0                                             |
| `git diff --stat origin/dev...HEAD` / `git diff origin/dev...HEAD -- <paths>`                                                        | 0                                             |
| `node scripts/test-evidence.mjs check --app app --task-doc <010 doc>`                                                                | 1 (reuse: no)                                 |
| `make x CMD="cargo fmt --all -- --check"`                                                                                            | 0                                             |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"`                                                  | 0                                             |
| `make x CMD="cargo nextest run -p ocui-core --no-fail-fast -E 'test(reconnect) \| test(tunnel) \| test(ipc::) \| test(ui_model::)'"` | 0                                             |
| `make x CMD="cargo build -p ocui-test-support --bins"` + `cargo nextest run -p helper -E 'test(tunnel) \| binary(subscribe_e2e)'`    | 0                                             |
| `make x CMD="cargo nextest run -p agent --no-fail-fast --lib --test menu_flow --test reconnect_flow"`                                | 0                                             |
| `make x CMD="cargo test -p ocui-core --test zz_probe_010"` (temporary probe file, deleted)                                           | 101 then 0 (one probe-code bug in P-C, fixed) |
| `make security`                                                                                                                      | 0                                             |
| `node scripts/claims-scan.mjs`                                                                                                       | 0                                             |
