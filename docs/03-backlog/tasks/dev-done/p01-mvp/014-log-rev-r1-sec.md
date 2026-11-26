verdict: FAIL
mode: security
pass_sha: 646945500acd2d1510798347e72b254aec0dedd5

# Task 014 — security pass, round 1

Scope: the diff's security surface only (Helper `Suspend` / `Kick`, the peer check, signal
targeting, the Kick rate limit, `unsafe` in `platform/power.rs` (ADR 0007), `netwatch::plist_top_string`,
the new dependencies, the §8b shapes). Steps 1–2, 4b, checks h, i, k. Skipped 4.0–4.2 and checks a–g
(by the security-pass rule; run: quick). Full gate not run, by policy.

## Findings

### F1 [wording] `TunnelError::Busy` says Busy only follows a SIGUSR2; it also follows a `Kick` that sent none

- `crates/core/src/ipc/tunnel.rs:235`. `Machine` sets `last_kick` whenever it emits `Effect::Kick`
  (`crates/core/src/tunnel.rs`, the `Kick` arm). The actor can then find no unreaped child and answer
  `Refused{NotConnected}` without sending SIGUSR2 (`helper/src/tunnel/mod.rs`, `Effect::Kick` arm;
  `kick_after_reap_sends_nothing` passes). A `Kick` within 2 s of that one is still `Busy`, even across
  a new run (probe P2 row "new run keeps the limit"). The code is safe: it is stricter than the
  claim, not weaker. Only the wire doc is wrong.
- Fix: `crates/core/src/ipc/tunnel.rs:235`
  old: `/// A \`Kick\` came within [\`crate::tunnel::KICK_INTERVAL\`] of the last SIGUSR2 (task 014).`new:`/// A \`Kick\` came within [\`crate::tunnel::KICK_INTERVAL\`] of the last one the Helper acted on (sent SIGUSR2, or found its child already reaped) (task 014).`(Another fix that also works: set`last_kick`only when the send happened. That is a code change, so it would not be`[wording]`.)
- Class: a rate-limit doc that names the signal and not the input that arms the limit.

| shape                                                                                   | result                                   |
| --------------------------------------------------------------------------------------- | ---------------------------------------- |
| Kick at t0 → Kick at t0+1.999 s                                                         | Busy (as documented)                     |
| Kick at t0 → Kick at t0+2.000 s                                                         | Kicked (Busy does not extend the window) |
| Kick at t0, clock earlier than t0                                                       | Busy (saturating)                        |
| Kick at t0 → Disconnect → new run → Kick at t0+2.5 s, after a Busy at 2.0 s re-armed it | Busy: Helper-wide, as KL9 says           |
| Kick at t0 with the child reaped (NotConnected, no SIGUSR2) → Kick < 2 s later          | Busy: breaks the claim at :235           |

## Probes (4b)

| probe                                                                                                                                                                                                                                                                                                                                                                                                              | result                                                                                                                                                                                                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1 decode: `Kick` + `pid:null`, `"":1`, duplicate `type` (Kick/Suspend, Suspend/Suspend), two objects in one frame, `type` as array, top-level array, `Suspend` + `signal`+`pid`, `Suspend` + `how`                                                                                                                                                                                                                | all `Malformed`                                                                                                                                                                                          |
| P1 decode: `KICK`, `Kick\u0000`                                                                                                                                                                                                                                                                                                                                                                                    | `UnknownCommand`                                                                                                                                                                                         |
| P1 decode: `{"type":"Kick"} ` (trailing space)                                                                                                                                                                                                                                                                                                                                                                     | `Kick` (JSON whitespace, fine)                                                                                                                                                                           |
| P2 Kick rate limit boundaries (machine, injected `now`)                                                                                                                                                                                                                                                                                                                                                            | see F1 table; no shape sends twice within 2 s                                                                                                                                                            |
| P3 Kick in Starting / Running without an address / Stopping{Hup} / Suspended                                                                                                                                                                                                                                                                                                                                       | `NotConnected`, no `Kick` or `Signal` effect                                                                                                                                                             |
| P3 Suspend while suspending (joins), in Suspended, in a Disconnect teardown, in a Shutdown teardown                                                                                                                                                                                                                                                                                                                | join: no second signal; others `NotConnected`, no signal                                                                                                                                                 |
| P3 Suspend parked in Starting → SpawnFailed / Started                                                                                                                                                                                                                                                                                                                                                              | refused, no signal / SIGHUP (not SIGINT)                                                                                                                                                                 |
| P3 stale `Deadline(Hup)` while at stage Int (machine only)                                                                                                                                                                                                                                                                                                                                                         | `Signal(Term)`. Can't happen through the actor: it holds one timer and `SetTimer(Int)` replaces the Hup timer. See note N1                                                                               |
| P4 `plist_top_string`: comment between key and value; `<dict/>`, `<array/>`, `<string/>`, `<data>` values; nested-only key; duplicate top-level key; tag inside key; key with trailing space; `<dict >` with a space; `<<<<`; `<`; multibyte around `<`; empty                                                                                                                                                     | value only for the comment and duplicate cases (first wins); otherwise `None`; no panic                                                                                                                  |
| P4 200 000 random short documents (alphabet with multibyte, `<`, `>`, tags) + 9 000-deep nesting                                                                                                                                                                                                                                                                                                                   | no panic, no recursion                                                                                                                                                                                   |
| P4 escaped or odd primaries `en0&#10;`, `en0 `, `en0\t`, `en0%utun0`, `en9999`, `EN0`                                                                                                                                                                                                                                                                                                                              | never `Physical` (Invalid / Ignored)                                                                                                                                                                     |
| E2E: Suspend and a 20-Kick flood on two real overlapping connections, 5 rounds (fake `ignore-hup usr2 slow-term`)                                                                                                                                                                                                                                                                                                  | never a SIGUSR2 after the SIGHUP (2 rounds `USR2,HUP,TERM`; 3 rounds `HUP,TERM`); every Kick `Kicked`/`Busy`/`NotConnected`; then in Suspended, Kick and Suspend `NotConnected` and nothing new recorded |
| E2E: Kick while Connecting (no address)                                                                                                                                                                                                                                                                                                                                                                            | `NotConnected`, fake recorded no signal                                                                                                                                                                  |
| Implementer's security tests run as evidence: `wrong_peer_sends_nothing_for_each_new_command`, `oversize_new_commands_are_refused`, `suspend_and_kick_hostile_shapes`, `kick_flood_over_four_connections`, `kick_after_reap_sends_nothing`, `reaped_child_gets_no_signal`, `unknown_version_then_new_commands_start_nothing`, `concurrent_suspend_and_disconnect_end_idle`, `kick_sends_sigusr2_once_per_interval` | 9/9 pass                                                                                                                                                                                                 |
| `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep)                                                                                                                                                                                                                                                                                                                                          | pass, exit 0                                                                                                                                                                                             |

## Checks

- h. The peer check comes before any read and does not depend on state (wrong peer refused for `Suspend`/`Kick`).
  Neither command takes a field; signals go only to `RunningChild`'s unreaped child (`child.id()`, `None` after reap). The new
  log lines (`suspended{how}`, `kicked`, `kick_signal{profile_id}`, `network_sample{kind}`, `system_event{kind}`) carry
  ids and kinds only. `PathSample`/`Primary` `Debug` print no name or address. No new secret and no new stored data.
  `unsafe` stays in `platform/power.rs` with function-level `allow`s (crate `deny`, `network` is `forbid`).
  Each block has a `SAFETY:` comment that matches objc2's stated requirements (block sendable: it captures
  only `SystemSink` + `SystemEvent`; the token comes from the same center). Supply chain: `system-configuration` 0.8.0 (+`-sys`
  0.6.0, MIT/Apache, maintained) is named by the spec. `block2` 0.6.2 was already in the tree. Both are pinned in
  Cargo.lock, and cargo deny passes.
- i. Security claims checked: process.rs "reach only this child, only while unreaped" (held, probed);
  tunnel.rs module doc "Kick … at least KICK_INTERVAL after the last one" (held); KL9 (held).
  `ipc/tunnel.rs:235` breaks (F1).
- k. Guard 1 (security guard): closed request list with `EmptyBody` (by construction). The state × command table
  refuses by default (`(p, Kick)` → `NotConnected`). No bypass found.

## Notes (non-blocking)

- N1 accept: `Machine` matches `Stage::Int | Stage::Hup` × `Deadline(Int | Hup)`, so a stale `Deadline(Hup)` at stage Int
  would advance to SIGTERM. The actor can't produce it (one timer, replaced by `SetTimer`). Flag: teardown timer. Keep
  the exact-pair match if this is touched again.
- N2 accept: a `Suspend` joining a child already reaped (exit pending in drain grace) ends as `Suspended{Hangup}`.
  The run's own failure reason (e.g. `CookieRejected`) is lost, so the cookie is kept and costs one wake attempt.
  008 KL1 / task KL2 already cover that outcome.

## Commands run

| command                                                                                                  | exit |
| -------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                       | 0    |
| `git diff origin/dev...HEAD` (stat; helper, core ipc, core tunnel, agent platform/runtime, Cargo)        | 0    |
| `make security`                                                                                          | 0    |
| `make x CMD="cargo test -p ocui-core --test zz_probe_014_sec -- --nocapture"` (temporary probe, deleted) | 0    |
| `make x CMD="cargo test -p helper --test zz_probe_014_sec -- --nocapture"` (temporary probe, deleted)    | 0    |
| `make x CMD="cargo nextest run -p helper -E '<9 security tests>'"`                                       | 0    |
| `node scripts/claims-scan.mjs`                                                                           | 0    |
