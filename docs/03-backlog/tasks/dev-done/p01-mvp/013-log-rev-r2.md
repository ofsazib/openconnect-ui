# 013 — review, round 2

verdict: PASS
mode: normal
pass_sha: a950d5a4323741749e04311d768a412a30e13fb9

run: quick · round 2 · security_sensitive: true · approach: change (impl log `013-log-imp-r2.md`, plan `## Fix Round 2`)

Full gate not run, by policy; at run level quick no preflight, baseline or test-related. Tests run by name filter only (round-2 rows, merge rows), plus temporary probes (deleted).

## 4.0 reuse check (app)

| line    | value                                                   |
| ------- | ------------------------------------------------------- |
| reuse   | no                                                      |
| reason  | no report: .test-evidence.json is missing (condition 1) |
| retried | (empty)                                                 |

## New and changed tests (4.1)

| filter                                                                                                                                                          | result               |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| core `trust_model::tests` (T13b `pin_is_paired_with_its_presenter`, `resent_exit_keeps_the_next_frame`, …)                                                      | 11 passed            |
| agent lib `trust_view` (T52b both), `connect_frame` (T61), `probe::` (T35), `attempt_secret` (T64) + `trust_flow` binary (T48b, T48c, T55, T16/T41/T42 changed) | 27 passed            |
| core `probe_and_suspend_share_the_slot`, `suspend_and_kick_state_matrix`, `busy_and_probe_failure_wire_names` (014 merge)                                       | 3 passed             |
| agent `wake_resume_needs_a_stored_pin` (reconnect_flow), `prompt_connect_from_suspended` (password_prompt_flow)                                                 | 2 passed             |
| fmt --check, clippy -D warnings (core, agent, helper, all targets)                                                                                              | exit 0               |
| 4.2 test-related                                                                                                                                                | not run (run: quick) |

## Earlier findings

| finding               | status                                                                                                                                                                                                                                                                                                                                                  | evidence                                                                                                                                                                                                                                                                   |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1 probe path      | fixed by construction: `Subject::presented_by` is the only `Subject` constructor (`trust_model/mod.rs:259`); `ProbePin` carries the probed server                                                                                                                                                                                                       | T13b rows 1–5, T48b (the review's permanent probe), my sibling probes below                                                                                                                                                                                                |
| r1 F1 `Exited` path   | closed list: presenter = the one server of `ConnectBuilt` frames since the last `Exited`/`Suspended`/user `Disconnect`; `connect_frame` is the only `Request::Connect` builder in agent src (grep), announces before return; both callers pass the one `ProxySink` (Mutex over the event-loop proxy, FIFO), the same sink the subscription's states use | T13b rows 6–17, T48c (5 rows × 2 reasons), my probes                                                                                                                                                                                                                       |
| r1 F2 modified Return | fixed by construction: `take_default_keys` drops every `Event::Key{Enter                                                                                                                                                                                                                                                                                | Escape}`before any widget; egui 0.37 fake click reads`key_pressed(Enter)`over the same`viewport.input.events` (`context.rs:1758-1764`); NumpadEnter maps to `Key::Enter`(egui-winit`lib.rs:1690`); multipass passes get empty input (`context.rs:1111` `new_input.take()`) | T52b 9 modifier sets × 2 keys × 3 focus, repeat, release, raw filter |
| r1 sibling rows       | every row of both r1 sibling tables has a test (T48/T48b/T48c/T13b row 8 pinless-untrusted; T52b)                                                                                                                                                                                                                                                       | run above                                                                                                                                                                                                                                                                  |

## Findings

None blocking.

## Probes (new)

| #   | probe                                                                                                         | result                                                                                            |
| --- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| P1  | probe in flight, server edited to `vpn.example.com:8443` (port only) → release pin                            | no view, `PinNotSaved`, nothing stored, no `Connect`                                              |
| P2  | same, path only `vpn.example.com/other`                                                                       | same (refused)                                                                                    |
| P3  | same, `https://other.example.com`                                                                             | same                                                                                              |
| P4  | same, `[::1]`                                                                                                 | same                                                                                              |
| P5  | same, `10.0.0.1`                                                                                              | same                                                                                              |
| P6  | probe in flight, edited away and back                                                                         | FirstUse for `vpn.example.com` (correct presenter)                                                |
| P7  | connected to A, edited to B, `CertMismatch` at t, `Idle`, second `CertMismatch` at t+1 (no new frame)         | no alert, pin unchanged                                                                           |
| P8  | then Connect (frame B) and `CertMismatch`                                                                     | one alert (B's own frame pairs)                                                                   |
| P9  | frame A refused `Busy`, edit to B, frame B, `CertMismatch`                                                    | no alert, pin unchanged (fails closed; note N1)                                                   |
| P10 | `ServerUrl` equality                                                                                          | strict string equality over the stored form (host includes port), so no two servers compare equal |
| P11 | menu Connect while Helper is `Connecting`/`Connected` (a frame for an un-noted Tunnel after an Agent restart) | not reachable: Connect enabled only in `Idle`/`Exited` (`ui_model/mod.rs:55`)                     |
| P12 | NSAlert mismatch alert buttons                                                                                | `Cancel` first (Return), `Show Details…` second; no trust in the alert (unchanged)                |

Merges: 012 (T55: prompt `Connect` of a pinless Profile probes, typed password unsent, no Keychain call) and 014 (`Busy` two causes, `Probe` from `Suspended`, wake attempt through `start_attempt`/`connect_frame` → `NoFingerprint` when pinless, `Suspended` ends the presenter record) keep both tasks' behaviour by the tests above.

## Checks

- h: `make security` exit 0 at a950d5a; no secret in the new `ConnectBuilt`/`ProbeOutcome::Pin` (ids, server URL, pin only; the pin is not a secret, §4c).
- i: claims-scan 138 lines; round-2 lines (module docs of `trust_model`, `trust_view`, `connect`, `probe`, `controller`; task doc §2, §4c, Known limits 7, 9, 17–19) cleared by the tests named in the impl log and the probes above.

## Notes (non-blocking)

- N1 defer (wording, 013 follow-up or next touch of the doc): a refused or unsent frame (`Busy`, `AlreadyConnected`, write error) also stays noted, so after a server edit the next certificate exit opens nothing (P9). Fails closed. Reachable only through another same-uid client or a race. Known limit 18 names only the Helper restart; add "or a frame the Helper refused".
- N2 accept: T13b row "probe: server edited, then back" has the same inputs as row 1 at the model level. The agent-level shape held in P6. A permanent agent-level row would be nice; not required (r1 tables are covered).

## Commands run

| command                                                                                                                                    | exit                          |
| ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------- |
| `git fetch origin`                                                                                                                         | 0                             |
| `git diff --stat origin/dev...HEAD`, `git diff d3bd229 HEAD --stat`                                                                        | 0                             |
| `node scripts/test-evidence.mjs check --app app --task-doc …013-….md`                                                                      | 1 (reuse: no)                 |
| `make tools-up`                                                                                                                            | 0                             |
| `make x CMD="cargo nextest run -p ocui-core --lib -E 'test(/trust_model::tests/)'"`                                                        | 0                             |
| `make x CMD="cargo nextest run -p agent --lib --test trust_flow -E '…trust_view                                                            | connect_frame                 | probe::                                | attempt_secret… or binary(trust_flow)'"` | 0   |
| `make x CMD="cargo nextest run -p ocui-core --lib -E 'test(/probe_and_suspend_share_the_slot                                               | suspend_and_kick_state_matrix | busy_and_probe_failure_wire_names/)'"` | 0                                        |
| `make x CMD="cargo nextest run -p agent --test reconnect_flow --test password_prompt_flow -E 'test(/wake_resume_needs_a_stored_pin         | prompt/)'"`                   | 0                                      |
| `make x CMD="cargo nextest run -p agent --test zz_rev013_r2 --no-capture"` (temporary probes P1–P9, deleted)                               | 0                             |
| `make security`                                                                                                                            | 0                             |
| `make x CMD="sh -c 'cargo fmt --all --check && cargo clippy -p ocui-core -p agent -p helper --all-targets --all-features -- -D warnings'"` | 0                             |
| `node scripts/claims-scan.mjs`                                                                                                             | 0                             |
