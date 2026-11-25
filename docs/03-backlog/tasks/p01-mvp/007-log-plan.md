# 007 — development plan

run: quick · round 1 · mode: build · plan review: yes · branch `task/007-parse-openconnect-output-into-connection-state-events`

No new crate, no new dependency feature (the workspace `tokio` already has `sync`, `io-util`,
`process`, `time`). No `unsafe`. No ADR: the change follows ADR 0001 (core holds the parser and
the state machine, the Helper owns the Tunnel).

Message strings were read from openconnect **v9.21** source (`main.c`, `gnutls.c`, `openssl.c`,
tag `v9.21` on gitlab.com/openconnect/openconnect). Facts the design rests on:

| String (v9.21) | Where | Stream |
| --- | --- | --- |
| `Configured as %s%s%s, with SSL%s%s %s and %s%s%s %s` (addr, `" + "`, `netmask6` (`addr/prefix`) or `addr6`) | `main.c:1660`, `vpn_progress(PRG_INFO)` | stdout (`write_progress`: level ≠ `PRG_ERR` → stdout; default verbosity `PRG_INFO`, 005's argv has no `-q`) |
| `Server certificate verify failed: %s` | `gnutls.c:2216`, `openssl.c:1562/1714`, `PRG_INFO` | **stdout** |
| `\nCertificate from VPN server "%s" failed verification.` / `Reason: %s` / `To trust this server in future, perhaps add this to your command line:` / `    --servercert %s` | `main.c:2622-2626`, `fprintf(stderr)` | stderr, in this order |
| `None of the %d fingerprint(s) specified via --servercert match server's certificate: %s` | `main.c:2613`, `PRG_ERR` | stderr |
| `Failed to complete authentication` | `main.c:2399`, `fprintf(stderr)`, then `exit(1)` | stderr |
| server form error, e.g. ocserv's `Login failed.` | `main.c:2842`, `fprintf(stderr, "%s\n", form->error)` | stderr |
| `Cookie was rejected by server; exiting.` | `main.c:2482`, `PRG_ERR`, exit 2 | stderr |
| `Connected as %s%s%s, using SSL…` | openconnect ≤ 8.x (absent in 9.21) | stdout |

## Design rulings (for the plan review)

Each is a choice the task doc leaves open or words differently; each has a _Doc fixes_ row.

| # | Ruling | Why |
| --- | --- | --- |
| R1 | The `CertUntrusted` two-line shape is anchored on the **stderr** line `To trust this server in future, perhaps add this to your command line:` **immediately** followed (same stream) by `    --servercert <pin>`; not on `Server certificate verify failed…`. | In 9.21 the verify-failed line is `PRG_INFO` on stdout and the suggestion is on stderr; two pipes read by two tasks keep no order between them, so a cross-stream anchor would race. The stderr pair is written back to back by one `fprintf` sequence. |
| R2 | `Status` keeps 006's read-once `Exited` (→ `Idle`); the `Exited → Idle` change is published to subscribers like any other change. | 006 behaviour unchanged (§9b); one rule "every visible change is published". |
| R3 | `Subscribe` never consumes `Exited`: its first event is the state as is. | §8 "Subscriber connects while `Exited` → gets `Exited` first"; only `Status` is read-once. |
| R4 | The first failure signal of a child run (`AuthFailed`, `CertUntrusted`, `CertMismatch`, `CookieRejected`) is kept; a later one is ignored and counted. A teardown (`Disconnect`, shutdown) ends in `Idle` whatever was recorded. | Deterministic reason; openconnect prints a server form error (`Login failed.`) before `Failed to complete authentication`, both map to `AuthFailed`. |
| R5 | Signals apply only in the internal `Running` phase (openconnect spawned and the password written: wire state `Connecting` or `Connected`). In `Starting` (before the stdin write), `Stopping`, `Idle`, `Exited` every signal is ignored and counted. | §8 "`Configured as` before any auth → applied only in `Connecting`"; `Starting` is before auth. |
| R6 | Wire `Disconnecting {}` carries no field, as §2 writes it. | §2. |
| R7 | `TooManySubscribers` and `Lagged` are `IpcError` codes sent as `Error { code }`, after which the connection closes (like every `IpcError`). | Both end the connection; `Refused` (`TunnelError`) keeps it open. |
| R8 | After `Subscribe`, any byte from the peer starts a frame read; the frame goes through `ServerSession` in its new `Subscribed` state: a decoded request → `Error { Malformed }`, a decode error → that code (e.g. `FrameTooLarge`); then close. EOF → close silently. | §8b Guard 2 "command after `Subscribe` → closed, `Malformed`"; the hostile frame table keeps one decoding path. |
| R9 | Each event write to a subscriber has a deadline = `Settings.read_timeout` (5 s; `--read-timeout-ms` in tests); a write past it closes the connection without a reply. The header read of a subscribed connection has no deadline (a subscriber only listens). | A peer that never reads would otherwise block its task forever in `write_all` and keep its slot; it can't be sent `Lagged` (its socket is full). |
| R10 | The actor feeds `ChildExited` only after both output drains reached EOF (all signals delivered), or after `DRAIN_GRACE` (1 s) from the reap; the teardown timer is disarmed at the reap. | Without it the exit can overtake `Failed to complete authentication` (two tasks) and the reason would be `Exited { code }`. A grandchild (vpnc-script) holding the pipes is bounded by the grace. |
| R11 | A table line whose typed field fails (bad IP, bad pin, bad count) is unrecognized: dropped and counted. The hint line of R1 counts as recognized. | One counter rule: recognized = yielded a `Signal` or armed R1. |
| R12 | `Connected { ip }` takes the first address of the line: the IPv4 address when present, else the IPv6 one, whose optional `/<prefix>` (0..=128, 1-3 digits) is dropped. | 9.21 prints `netmask6` (`addr/prefix`) for IPv6; one IP per §2. |
| R13 | "64 events behind" counts events queued in the Helper (tokio `broadcast`, capacity 64); the socket's kernel buffers hold more before the Helper's write blocks. | Socket-level stalls end through R9 or, once the peer reads again, `Lagged`. |

## Architecture & Design

### Pieces and where they live

| Piece | File | Layer / thread | Role |
| --- | --- | --- | --- |
| `LineReader` | `crates/core/src/openconnect/parser.rs` (new) | core, pure | Reassembles lines from read chunks; lines cut at `MAX_LINE` = 4096 bytes (the cut prefix is emitted at once, the rest dropped until the next `\n`); `finish()` emits a pending partial line at EOF. Buffer `Vec::with_capacity(4096)`, never pushed past 4096 (by construction: slice length clamped before `extend_from_slice`). |
| `Parser` | same | core, pure | `line(&[u8]) -> Option<Signal>`: closed shape table below; state = `hint: bool` (R1) and `unrecognized_lines: u64` (saturating). No collection field. |
| `OutputParser` | same | core, pure | `LineReader` + `Parser`: `feed(&[u8]) -> Vec<Signal>` (empty `Vec` allocates nothing), `finish() -> Option<Signal>`, `unrecognized_lines()`. |
| `Signal` | same | core | `Connected { ip: IpAddr }`, `CertUntrusted { pin: Fingerprint }`, `CertMismatch { pin: Fingerprint }`, `AuthFailed`, `CookieRejected` (closed). `kind() -> &'static str`. Hand-written `Debug`: ip / pin print `[redacted]`. |
| Fixture | `crates/core/tests/fixtures/openconnect-9.21.txt` (new) + `crates/core/tests/openconnect_output.rs` (new) | core tests | `<expect>\t<line>` rows fed as one stream, in order. |
| `TunnelState`, `ExitReason` | `crates/core/src/ipc/tunnel.rs` | core wire | `Idle {} \| Connecting { profile_id } \| Connected { profile_id, ip, since } \| Disconnecting {} \| Exited { profile_id, reason }`; `ExitReason = AuthFailed \| CertUntrusted { pin } \| CertMismatch { pin } \| CookieRejected \| Exited { code_or_signal }`. `Clone` (no longer `Copy`), `deny_unknown_fields`, hand-written `Debug` (ip / pin `[redacted]`), `kind()`. |
| `Fingerprint` serde | `crates/core/src/profile/options.rs` | core | `Serialize` as its string; `Deserialize` through `TryFrom<&str>` (001's rule), so a wire pin is validated on decode. |
| `Request::Subscribe {}`, `Reply::StateChanged { state }`, `IpcError::{TooManySubscribers, Lagged}` | `crates/core/src/ipc/message.rs`, `ipc/mod.rs` | core wire | `KNOWN_REQUESTS` gains `Subscribe`; `IpcError::ALL` = 8. Consts `MAX_SUBSCRIBERS = 4`, `SUBSCRIBER_QUEUE = 64` in `ipc/mod.rs`. |
| `ServerSession` | `crates/core/src/ipc/session.rs` | core, sans-IO | New state `Subscribed`, new `Step::Subscribe`. |
| `Machine` | `crates/core/src/tunnel.rs` | core, pure | Phases below; `Input::Signal { signal, at }`; `Effect::Publish(TunnelState)`; `ignored_signals()`. |
| drains | `crates/helper/src/platform/process.rs` | Helper tokio tasks (one per stream) | Read 8 KiB chunks → `OutputParser` → `mpsc::Sender<Signal>` (capacity `SIGNAL_QUEUE` = 16, `send().await`); after the receiver is gone, keep reading and discard. At EOF: `debug!(event="output_closed", stream, unrecognized_lines)`. Never log line text. `spawn` returns `Spawned { child, stdin, signals }`. |
| Actor | `crates/helper/src/tunnel/mod.rs`, `start.rs` | Helper tokio task | Owns the machine, the child, the `signals` receiver, `exit_pending`, `grace` timer, `broadcast::Sender<TunnelState>` (capacity 64). `Effect::Publish` → `info!(event="state_changed", state=kind)` + `send`. `Envelope::Subscribe` → snapshot + `subscribe()` in one actor step, or `TooManySubscribers` when `receiver_count() >= 4`. `TunnelConfig.drain_grace` (prod `DRAIN_GRACE` = 1 s). |
| Connection | `crates/helper/src/server/connection.rs` | Helper tokio task per connection | `Step::Subscribe` → `tunnel.subscribe()` → `serve_subscriber` (below). `log_reply` logs `state.kind()`, never `?state`. |
| Fake openconnect | `crates/test-support/src/bin/fake-openconnect.rs`, `src/fake.rs` | test-only | New modes (closed list grows): `output` (after `ready`: write `<tmp>/out-stdout` to stdout, flush, then `<tmp>/out-stderr` to stderr, flush, record `printed`), `output-gate` (same, after `<tmp>/output-gate` exists, bounded by `FAKE_WAIT`), `orphan` (before `exit=`: spawn `/bin/sleep 30` inheriting stdout/stderr, record its pid in `orphan`). `FakeDir::set_output(stdout, stderr)`, `open_output_gate()`, `orphan_pid(pid)`. |

### Parser shape table (closed list; everything else → `None`, `unrecognized_lines += 1`)

Input line = bytes before `\n` (≤ 4096), `String::from_utf8_lossy`. No trimming, no `\r` strip.

| # | Shape (exact) | Signal |
| --- | --- | --- |
| P1 | starts with `Configured as ` or `Connected as `; token = text after it up to the first `,` / ` ` / end; token is `IpAddr` (std parser: no scope id, no leading zeros, no `999`), or `<Ipv6Addr>/<1-3 digits ≤ 128>` | `Connected { ip }` (R12) |
| P2 | equals `To trust this server in future, perhaps add this to your command line:` | none; sets `hint` (recognized) |
| P3 | `hint` set by the **previous** line, and the line is `    --servercert ` (4 spaces) + a rest that `Fingerprint::try_from` accepts whole | `CertUntrusted { pin }` |
| P4 | `None of the ` + 1..=10 ASCII digits + ` fingerprint(s) specified via --servercert match server's certificate: ` + a rest `Fingerprint::try_from` accepts whole | `CertMismatch { pin }` |
| P5 | equals `Failed to complete authentication`, `Login failed` or `Login failed.` | `AuthFailed` |
| P6 | equals `Cookie was rejected by server; exiting.` | `CookieRejected` |

`hint` is cleared by every line (set again only by P2). The match is fixed-prefix / exact compare plus
std / 001 parsers; no regex.

### Tunnel machine (`ocui_core::tunnel`)

Internal phases: `Idle`; `Starting { profile_id, connector, waiters, shutdown, failed }` (006);
`Running { profile_id, link: Option<(IpAddr, u64)>, failure: Option<ExitReason> }`;
`Stopping { profile_id, stage, waiters, shutdown }`; `Exited { profile_id, reason }`.
`StartResult::Started` loses `since` (spawn time is no longer reported).

Wire mapping (`state_of`): `Idle → Idle`; `Starting → Connecting`; `Running{link: None} → Connecting`;
`Running{link: Some(ip, at)} → Connected{ip, since: at}`; `Stopping → Disconnecting`;
`Exited → Exited{reason}`.

Signal rows (all others ignored, `ignored_signals += 1`, no effect):

| Phase | Signal | Next |
| --- | --- | --- |
| `Running` | `Connected { ip }` at `at` | `link = Some((ip, at))` |
| `Running { failure: None }` | `AuthFailed` / `CookieRejected` / `CertUntrusted{pin}` / `CertMismatch{pin}` | `failure = Some(that reason)` (state unchanged on the wire) |
| `Running { failure: Some }` | a failure signal | ignored, counted (R4) |

Exit rows changed: `Running + ChildExited(k)` → `Exited { reason: failure.unwrap_or(Exited{k}) }`;
`Starting{failed} + ChildExited(k)` → `Exited { Exited{k} }`. All other 006 rows keep their effects.

Publish (by construction): `handle()` computes `state_of` before and after the transition and appends
`Effect::Publish(after)` last when they differ. So one input yields at most one `Publish`, and a
`Connected` with the same ip and the same `at` yields none (§8 "one `StateChanged` per change").

### Actor loop (Helper)

`select!` branches: command envelope; start task; `wait_child` → `child = None`, `timer = None`
(R10), `exit_pending = Some(kind)`, then `finish_exit()` if `signals` is `None`, else arm `grace`;
`signals.recv()` → `Some(sig)` → `feed(Input::Signal { sig, at: now_unix_secs() })`, `None` →
`signals = None`, `finish_exit()`; `grace` fires → `signals = None`, `finish_exit()`; teardown timer.
`finish_exit()` feeds `ChildExited(kind)` once. Signals are stamped with wall-clock seconds by the
actor only; the machine has no clock.

### Subscriber connection (`serve_subscriber`)

1. `write StateChanged { snapshot }` (deadline R9), else return.
2. loop `select!`: (a) `rx.recv()`: `Ok(state)` → write `StateChanged` (deadline) or return;
   `Err(Lagged(_))` → write `Error { Lagged }` (deadline), return; `Err(Closed)` → return.
   (b) `stream.read(&mut [0u8; 1])` (cancel-safe): `Ok(0)` / `Err` → return; `Ok(1)` → read the
   other 3 header bytes and the body with `read_timeout`, `decode_request`, `session.handle` →
   its `Error` reply, send, return.
The receiver is dropped on return, freeing the slot.

### IPC messages (protocol 2, unreleased: no bump)

| Message | Wire |
| --- | --- |
| `Subscribe {}` | `{"type":"Subscribe"}` |
| `StateChanged` | `{"type":"StateChanged","state":{"kind":"Connected","profile_id":"…","ip":"10.0.0.5","since":1764000000}}` |
| `Exited` reason | `{"kind":"Exited","profile_id":"…","reason":"AuthFailed"}`, `…"reason":{"CertUntrusted":{"pin":"pin-sha256:…="}}`, `…"reason":{"Exited":{"code_or_signal":{"Code":1}}}` |
| `Error` codes | `{"type":"Error","code":"TooManySubscribers"}`, `{"type":"Error","code":"Lagged"}` |

### Session transitions (`ServerSession`, closed list; 006 rows unchanged)

| State | Input | Step | Next |
| --- | --- | --- | --- |
| `Ready` | `Subscribe` | `Step::Subscribe` | `Subscribed` |
| `AwaitHello` | `Subscribe` | `Error{OutOfOrder}`, close | `Closed` |
| `Subscribed` | any decoded request (`Hello`, `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`) | `Error{Malformed}`, close | `Closed` |
| `Subscribed` | decode error `c` | `Error{c}`, close | `Closed` |
| `Closed` | `Subscribe` | `Error{OutOfOrder}`, close | `Closed` |

## Guards

| Guard | Mechanism | Invariant | Threat line | Allow-list (closed) | Default branch refuses at |
| --- | --- | --- | --- | --- | --- |
| G1 parser | By construction: a `Signal` holds only an `IpAddr` or a `Fingerprint`, built only by std's `IpAddr` parser / 001's `Fingerprint::try_from`; fixed-prefix and exact compares, no regex; per-stream buffer capped at 4096 bytes by a length clamp. | A line yields a `Signal` only when it is one of P1–P6 with a field its typed parser accepts. | Protects against gateway / MITM text faking a state, injecting a malformed pin or growing memory in the root Helper. Doesn't protect against a gateway line that is exactly a P1–P6 shape with valid fields (Known limit 3). | P1–P6. | `Parser::line`'s last arm: `None` + counter. Test T04 row "test-defined construct" (a line built in the test, `TestOnly-Configured as 1.2.3.4`). |
| G1b state | The machine's `(phase, Input::Signal)` match: only the `Running` rows apply. | Signals change nothing outside `Running`. | Banner-before-auth and stray lines during teardown. | The 3 `Running` rows above. | The catch-all `(p, Input::Signal{..})` arm → ignored, counted. Test T11 (exhaustive product). |
| G2 stream | The actor (single owner) checks `receiver_count() >= MAX_SUBSCRIBERS` before `subscribe()`; `broadcast` capacity 64 gives `Lagged`; per-write deadline R9; `ServerSession::Subscribed` refuses every input. | ≤ 4 live subscriptions; the Tunnel's `send` never waits on a subscriber; a subscribed connection accepts no command. | A local same-UID peer starving the root Helper or other subscribers. Doesn't protect against 4 idle subscribers that read every event (Known limit 5). | slots 1..=4; inputs after `Subscribe`: none. | Fifth → `Error{TooManySubscribers}`; `Subscribed` + any decoded request → `Error{Malformed}`, + a decode error → that code, then closed (T18; T36 sends a test-defined `{"type":"TestOnlyCommandXyz"}` → `UnknownCommand`, closed). |
| G3 privacy | By construction: `Signal`, `ExitReason`, `TunnelState` have hand-written `Debug` printing `[redacted]` for ip / pin (so `?x` in any log can't print them); the parser and drains have no log site with line text; log sites use `kind()`. | No line text, IP or pin in any log at any level. | Personal data (assigned IP) and the Server fingerprint reaching log files. Doesn't cover `Fingerprint`'s own `Debug` (001; prints the pin) — no new log site formats a `Fingerprint`. | Logged fields: `event`, `state`/`signal` kind, `stream`, `unrecognized_lines`, `profile_id`, `peer_uid`, `code`. | — (T09, T21 Debug tests; T28, T38 log scans at trace with a positive control). |

## Test Table

`status` is `planned` for every row (plan review: yes; nothing built).

| # | source | test | red → green assertion | status |
| --- | --- | --- | --- | --- |
| T01 | AC1, §13-1, §10 fixture | `crates/core/tests/openconnect_output.rs::fixture_lines_yield_their_signal` | each fixture row's `line()` result `== expect` (`-` = `None`); final `unrecognized_lines() ==` number of `-` rows not P2; P2 row present | planned |
| T02 | AC2, §8b IP shapes | `parser.rs::tests::connected_ip_shapes` | accepted: `Configured as 10.0.0.5, with SSL…` → `10.0.0.5`; `… 10.0.0.5 + 2001:db8::5/64, …` → `10.0.0.5`; `Configured as 2001:db8::5/64, …` → `2001:db8::5`; `/0`, `/128` ok; `Connected as 192.168.1.10, using SSL` ok; `Configured as 1.2.3.4` (banner) → `Connected`; refused (each `None`, counter +1): `999.1.1.1`, `fe80::1%en0`, `1.2.3.4/24`, `01.2.3.4`, `2001:db8::5/129`, `2001:db8::5/`, `2001:db8::5/0128`, empty token, `1.2.3.4\0`, `1.2.3.4\x1b[0m`, `\x1b[32mConfigured as 1.2.3.4`, `configured as 1.2.3.4`, ` Configured as 1.2.3.4` | planned |
| T03 | AC3, §8b pin shapes | `parser.rs::tests::pin_shapes` | hint + `    --servercert <valid>` → `CertUntrusted{pin}` (pin `as_str()` equal); mismatch line with `1` and `12` → `CertMismatch`; refused: 43 / 45 base64 chars, `$(touch /tmp/x)`, non-canonical 43rd char, missing `=`, trailing ` x`, pin split by `\n` (fed through `OutputParser`: two lines, neither yields), servercert with no hint, hint + other line + servercert, hint + servercert twice (second → `None`), 3 / 5 leading spaces, mismatch count empty / `-1` / 11 digits / `x`; each refused row: no signal, counter +1 | planned |
| T04 | AC1, Guards rule 5 | `parser.rs::tests::exact_lines_and_near_misses` | `Failed to complete authentication`, `Login failed`, `Login failed.` → `AuthFailed`; `Cookie was rejected by server; exiting.` → `CookieRejected`; `None`: `Login failed for x`, `Login failed..`, `login failed`, ` Login failed`, `Login failed\r`, `Cookie was rejected by server; exiting`, `Failed to complete authentication\0`, and a test-defined `TestOnly-Configured as 1.2.3.4` | planned |
| T05 | §8 split line | `parser.rs::tests::proptest_chunking_keeps_lines` | proptest: a byte stream (fixture lines + random bytes, lines ≤ 4096) split at random points gives the same lines and signals as one `feed` | planned |
| T06 | §8 1 MiB line, 4 KiB cut | `parser.rs::tests::line_cap_boundaries` | 4096-byte line → one 4096-byte line; 4097 → a 4096-byte prefix and the 4097th byte dropped; 1 MiB with no `\n` then `\nLogin failed\n` → lines: 4096 prefix, `Login failed` → `AuthFailed`; buffer `capacity() == 4096` after; a pin line cut by the cap → no signal | planned |
| T07 | §8b 100 000 lines | `parser.rs::tests::many_short_lines_grow_only_counters` | 100 000 `x\n` → `unrecognized_lines() == 100_000`, no signal, `capacity() == 4096` | planned |
| T08 | §8 non-UTF-8, §8b NUL/ANSI | `parser.rs::tests::control_and_invalid_bytes`, `proptest_any_bytes` | `\xff`-bearing, NUL, ANSI rows → `None`; proptest: arbitrary bytes never panic and `lines with a signal + hint lines + unrecognized == lines emitted` | planned |
| T09 | Guard 3 | `parser.rs::tests::signal_debug_redacts` | `format!("{s:?}")` / `{s:#?}` for each variant with planted `10.66.77.88`, `2001:db8::77`, pin → contains none, contains `[redacted]` | planned |
| T10 | §9b 006 machine rows, AC4 | `tunnel.rs::tests::machine_table` (updated) | every 006 row with new wire states (`Connecting`, `Disconnecting`, `Exited{reason: Exited{k}}`) and the `Publish` effects; read-once `Status` → `[Reply(Exited), Publish(Idle)]` | planned |
| T11 | AC4 "any other pair ignored and counted", §13-3 | `tunnel.rs::tests::every_phase_signal_pair` | for each phase in {Idle, Starting, Starting-failed, Running(no link), Running(link), Running(failure), Stopping(Int/Term/Kill), Exited(5 reasons)} × each signal kind: `Running` rows → the table's next state and `Publish` iff wire state changed; all others → no effect, `status()` unchanged, `ignored_signals()` +1 | planned |
| T12 | AC4, §8 two `Connected` | `tunnel.rs::tests::connect_signal_disconnect_sequence` | `Connect` → `Publish(Connecting)`; `Started` → none; `Connected(ip1, 5)` → `Publish(Connected{ip1, 5})`; same again → `[]`; `Connected(ip1, 6)` → publish since 6; `Connected(ip2, 6)` → publish; `Disconnect` → `[Signal Int, SetTimer, Publish(Disconnecting)]`; exit → `[CancelTimer, Reply Disconnected Clean, Publish(Idle)]` | planned |
| T13 | AC4 reasons, R4 | `tunnel.rs::tests::exit_reasons` | each failure signal then `ChildExited(Code(1))` → `Exited{reason}`; two failures → first kept, counter +1; none → `Exited{Exited{Code(1)}}`; failure then `Disconnect` + exit → `Idle`; `StdinFailed` path → `Exited{Exited{k}}` | planned |
| T14 | §8 / §8b banner before auth, R5 | `tunnel.rs::tests::connected_before_auth_is_ignored` | in `Starting`, `Connected(1.2.3.4)` → `[]`, status `Connecting`, counter 1; after `Started`, the same → `Connected` | planned |
| T15 | AC5 one event per change | `tunnel.rs::tests::proptest_publish_iff_changed` | proptest input sequences: each `handle` has `Publish(s)` iff `status()` changed, `s == status()`, at most one, last | planned |
| T16 | 006 T11/T12 | `idle_and_exited_never_signal`, `teardown_waits_are_10_and_5_seconds` (kept, inputs list gains signals) | unchanged | planned |
| T17 | AC8 decode | `message.rs::tests::decode_request_classifies_each_shape` (rows added) | `{"type":"Subscribe"}` → `Subscribe{}`; `{"type":"Subscribe","x":1}`, `{"type":"Subscribe","type":"Subscribe"}` → `Malformed`; `{"type":"subscribe"}`, `{"type":"SubscribeAll"}` → `UnknownCommand` | planned |
| T18 | AC8, §13-7, G2 | `session.rs::tests::server_session_table` (rows added) | rows of the session table above; `Subscribed` × each of 6 requests → `Error{Malformed}` close; × each `IpcError::ALL` → that code close | planned |
| T19 | wire contract | `message.rs::tests::subscribe_messages_have_their_documented_wire_shape` | exact JSON of the table above (each state, each reason, IPv4 and IPv6, both new codes); `decode_reply` → `Malformed` for: extra field in state / reason, pin 43 chars, pin `$(x)`, ip `fe80::1%en0`, ip `999.1.1.1`, `Disconnecting` with a field | planned |
| T20 | round trip | `proptest_request_round_trip`, `proptest_reply_round_trip` (strategies extended) | Subscribe, StateChanged with every state / reason, random IPv4/IPv6, valid pins | planned |
| T21 | Guard 3 | `ipc/tunnel.rs::tests::state_debug_redacts` | Debug / pretty Debug of `TunnelState::Connected`, each pin `ExitReason`, `Reply::StateChanged`, `Effect::Publish`, `Input::Signal` hold no planted ip / pin, hold `[redacted]`, still show `profile_id` and kind | planned |
| T22 | AC5, §13-4 (in-process) | `helper/src/tunnel/tests.rs::subscriber_sees_scripted_sequence` | subscribe at `Idle` → first `Idle`; Connect → `Connecting`; gate opens: stdout `Configured as 10.0.0.1…`, `Configured as 10.0.0.2…`, stderr `Cookie was rejected by server; exiting.`, `exit=2` → events `Connected(10.0.0.1)`, `Connected(10.0.0.2)` (since within the test's clock window), `Exited{CookieRejected}`; `Status` == `Exited{CookieRejected}`; next event `Idle` | planned |
| T23 | AC3, AC4 through the actor, R10 | `tunnel/tests.rs::each_failure_line_sets_the_exit_reason` | per row (`Failed to complete authentication` exit 1; `Login failed.` + `Failed…` exit 1; R1 pair exit 1; mismatch line exit 1; cookie line exit 2; hint + 43-char pin exit 1 → `Exited{Code(1)}`), 10 runs each, every run the stated reason | planned |
| T24 | R10 grace path | `tunnel/tests.rs::orphan_holding_pipes_ends_after_grace` | modes `output`, `orphan`, `exit=3`, stderr `Failed to complete authentication`; `drain_grace` 200 ms → `Exited{AuthFailed}` arrives while the orphan is alive; orphan killed at the end | planned |
| T25 | AC6 64 boundary | `tunnel/tests.rs::lagging_receiver_boundary` | control subscription reads all; idle receiver after 64 `Connected` events (distinct IPs) → 64 `Ok` in order then `Empty`; second run with 65 → first `recv` = `Lagged(1)` | planned |
| T26 | AC6 fifth subscriber (actor) | `tunnel/tests.rs::fifth_subscription_is_refused_until_one_drops` | 4 `subscribe()` ok, fifth `Err(TooManySubscribers)`; drop one → next ok | planned |
| T27 | §8 subscribe while `Exited`, R3 | `tunnel/tests.rs::subscribe_while_exited_gets_exited_first` | after exit: subscribe → first `Exited{…}`; a second subscribe → `Exited` again; `Status` → `Exited`; subscribers then get `Idle` | planned |
| T28 | AC7, §13-6 (in-process, trace) | `tunnel/tests.rs::no_line_ip_or_pin_in_logs` | `capture_logs()`; Profile username `planted-user-007`; fake prints `Login failed for planted-user-007`, `Configured as 10.66.77.88, …`, R1 pair with pin P, mismatch with pin Q, `Connected to HTTPS on vpn-planted.example` → logs contain none of `planted-user-007`, `10.66.77.88`, P, Q, `vpn-planted`, `Connected to HTTPS`; positive control: `state_changed` with `state="Connected"` and `output_closed` with `unrecognized_lines=` present | planned |
| T29 | §9b pipes never block; §8b 1 MiB / 100 000 lines (app) | `chatty_child_does_not_block` (kept) + `tunnel/tests.rs::hostile_output_keeps_connecting` | fake prints (stdout and stderr) 1 MiB no-newline then `\n`, 100 000 `x` lines, every T02/T03 refused shape, NUL/ANSI rows → state stays `Connecting` (Status), no `Connected` event, `exit=1` → `Exited{Exited{Code(1)}}`; logs carry `unrecognized_lines=` ≥ 100000 for one stream | planned |
| T30 | §9b 006 helper tests | `tunnel/tests.rs` T20–T35, `tests/tunnel_e2e.rs` (adapted names) | `Running` → `Connecting`; T20 drops the spawn-time `since` check; all else unchanged | planned |
| T31 | §8b "ignored outside Connecting" (app), R5 | `tunnel/tests.rs::connected_line_during_teardown_is_ignored` | modes `output-gate`, `slow-int`; subscribe; Connect; ready; `Disconnect` on a task; subscriber sees `Disconnecting`; gate opens (stdout `Configured as 1.2.3.4…`); reply `Disconnected{Clean}`; event sequence exactly `Idle, Connecting, Disconnecting, Idle` | planned |
| T32 | AC5, §13-4 (binary) | `crates/helper/tests/subscribe_e2e.rs::scripted_sequence_over_the_socket` | as T22 over the real socket; first frame `StateChanged{Idle}`; `Status` on a second connection matches the last event | planned |
| T33 | AC6, §13-5, concurrency | `subscribe_e2e.rs::five_concurrent_subscribers` | 5 threads, barrier, each `Hello` + `Subscribe` → exactly 4 `StateChanged`, 1 `Error{TooManySubscribers}` then EOF; one of the 4 closes → a new `Subscribe` succeeds (polled to `WAIT`) | planned |
| T34 | AC6, §13-5 slow subscriber | `subscribe_e2e.rs::slow_subscriber_lags_others_get_everything` | `--read-timeout-ms 30000`; fake prints 1000 distinct `Configured as` lines; reader gets 1000 `Connected` in order; `Status` on a third connection answers `Connected(last)` before the slow one reads; slow one then reads a strict prefix in order, `Error{Lagged}`, EOF | planned |
| T35 | R9 write deadline | `subscribe_e2e.rs::never_reading_subscribers_are_closed_after_the_deadline` | `--read-timeout-ms 500`; 4 subscribers never read; 1000 events; a fifth `Subscribe` is refused at first, succeeds within `WAIT` | planned |
| T36 | AC8, §13-7, Helper command set (malformed, oversize, version, peer), §9b 000.01 table | `crates/helper/tests/hostile.rs::subscribe_hostile_shapes` | before Hello → `OutOfOrder` + EOF; extra field → `Malformed`; `Hello{1}` then Subscribe → `UnsupportedVersion` + EOF; other-UID policy → `PeerRejected` before read; after Subscribe: `Status`, `Ping`, `Subscribe`, `Hello`, `{"type":"TestOnlyCommandXyz"}` → `Malformed` (decoded) / `UnknownCommand` (unknown name) + EOF; garbage body → `Malformed`; header `MAX_FRAME_LEN+1` → `FrameTooLarge`; client EOF frees the slot; Helper keeps serving after each | planned |
| T37 | §4c OS states, §13-9 | `subscribe_e2e.rs::resubscribe_after_agent_or_helper_restart` | subscriber closes, new one gets current (`Connected`) first; Helper SIGTERM → subscriber reads EOF; new Helper → first event `Idle` | planned |
| T38 | AC7 (binary, multi-thread runtime) | `subscribe_e2e.rs::helper_stderr_has_no_line_ip_or_pin` | `--log-level trace`; T28's planted output; stderr has none of them; has `state_changed` | planned |
| T39 | fake modes | `crates/test-support/tests/fake_bin.rs::output_modes` | `output` writes both files' bytes to the right streams, records `printed`; `output-gate` prints nothing before the gate; `orphan` records a live pid | planned |
| T40 | §13-8 core without processes | T01–T21 | run in `ocui-core`, no process, no socket | planned |
| T41 | §13-9 UI thread | — | N/A — the Helper has no UI thread; the Agent side is 009 | N/A — Helper only |

## Threat & Probe Matrix

| Probe | Expected | Test |
| --- | --- | --- |
| Banner `Configured as 1.2.3.4` in `Starting` / `Stopping` / `Idle` / `Exited` | ignored, counted | T11, T14, T31 |
| Pin 43/45, `$(…)`, split by `\n`, trailing text, non-canonical | no `Cert*`; exit → `Exited{Code}` | T03, T23, T29 |
| `--servercert` line without the hint, or not immediately after | none | T03 |
| 1 MiB line; 100 000 lines; NUL / ANSI / `\xff` | cut / counted, bounded memory, never logged | T06–T08, T29, T28 |
| IP `999.1.1.1`, `fe80::1%en0`, `/24` on IPv4, `/129` | none | T02, T19 (wire decode) |
| Exit racing the last stderr line | reason kept (drains first) | T23 ×10 |
| Grandchild keeps the pipes open | exit reported after the grace | T24 |
| Fifth subscriber, 5 overlapping | exactly one refused | T26, T33 |
| Subscriber never reads | others get all; `Status` answers; Lagged or closed at deadline | T25, T34, T35 |
| Command / garbage / oversize after Subscribe | `Malformed` / decode code, closed | T18, T36 |
| Subscribe before Hello, wrong peer, wrong version | `OutOfOrder` / `PeerRejected` / `UnsupportedVersion` | T36 |
| Subscribe in each Tunnel state (state matrix) | first event == `Status` (Exited not consumed) | T22, T27, T32, T37 |
| IP / pin / line text in logs at trace, both runtimes | absent, positive control present | T28, T38, T09, T21 |
| Status read-once while subscribed | `Exited` reply, then `Idle` event | T22, T27 |

State matrix (security_sensitive): commands {Hello, Ping, Connect, Disconnect, Status, Subscribe} ×
session {AwaitHello, Ready, Subscribed, Closed} → T18 (sans-IO) and T36 (binary); peer {allowed,
other UID} → T36; Subscribe × Tunnel state {Idle, Connecting, Connected, Disconnecting, Exited} → T11,
T27, T31, T32, T37. There is one role (the allowed UID).

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `Status` reply (connection) | reads the Tunnel state | yes: same `machine.status()` | T22, T32 |
| `Status` read-once (`Exited → Idle`) | changes the state | yes: published (R2) | T10, T27 |
| `Disconnect` / teardown stages | changes the state | yes: `Disconnecting`, `Idle` published | T10, T12, T31 |
| Helper shutdown (SIGTERM) | changes the state, ends subscribers | yes | T10 (shutdown rows), T37 |
| `StdinFailed` / `SpawnFailed` / `Unavailable` starts | changes the state | yes: rows kept, publish added | T10, T13 |
| `log_reply` in `connection.rs` | formats the state | yes: `kind()` | T28, T38 |
| Actor `tunnel_exited` / `teardown_*` logs | print ids / kinds | unchanged (no ip / pin field) | T28 |
| Agent `runtime/helper_client.rs` | decodes `Reply` | untouched: `Reply` gains a variant, the client only expects `Hello`/`Pong` | `ping_helper_cli` tests (unchanged) |
| 000.01 hostile table | IPC refusals | yes: rows for Subscribe | T36 |

`grep -rn "TunnelState" crates` → only `core/ipc`, `core/tunnel.rs`, `helper/src/tunnel/tests.rs`,
`helper/tests/tunnel_e2e.rs` (all updated); `grep -rn "drain" crates/helper/src` → `process.rs` only.

## Outbound order

N/A — no outbound call or job is added; the openconnect spawn is 006's, unchanged.

## Known limits

1. (task §8 1) Another openconnect version or a localized build can make a line unrecognized; the
   state then stays `Connecting` until exit.
2. (task §8 2) Auth-failure wording outside P5 ends as `Exited { code }`.
3. A line the gateway controls (pre-login banner, a form error openconnect prints on stderr) that is
   exactly a P1–P6 shape with a valid field is taken as openconnect's own: the wire state can show a
   wrong IP or reason. The Helper takes no action on any Signal other than updating the reported
   state.
4. A dual-stack Tunnel reports its IPv4 address only (R12).
5. Up to 4 same-UID subscribers that keep reading hold every slot; a fifth (e.g. a restarted Agent)
   gets `TooManySubscribers` until one leaves (009 retries). A non-reading one is closed after the
   write deadline (R9) only once its socket buffer is full.
6. Signals a grandchild writes to the inherited pipes after the child's exit plus `DRAIN_GRACE` are
   dropped; the drain task keeps reading until that process closes them.
7. Lines the child prints before its start finished are processed after it (the actor gets the
   signal receiver with the child), i.e. in `Running`; real openconnect reads the password at option
   parsing, before any network output.
8. `Lagged` counts Helper-side queued events (R13), not bytes in the socket buffers.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p01-mvp/007-parse-openconnect-output-into-connection-state-events.md:33` (§2) | `` `Server certificate verify failed…` followed by the suggested `--servercert pin-sha256:<44>` `` | `` the stderr line `To trust this server in future, perhaps add this to your command line:` immediately followed by `    --servercert pin-sha256:<44>` (openconnect 9.21 prints `Server certificate verify failed…` on stdout, whose order against stderr is not kept) `` |
| same:39 (§2) | `every other line → dropped, counted (\`unrecognized_lines\`), never logged as text.` | `every other line, and a table line whose IP or pin fails its parser → dropped, counted (\`unrecognized_lines\`), never logged as text.` |
| same:46-47 (§2) | `first event is the current state, then \`StateChanged { state }\` on every change` | `first event is \`StateChanged\` with the current state (an \`Exited\` state is not consumed), then \`StateChanged { state }\` on every change, including \`Status\`'s read-once \`Exited\` → \`Idle\`` |
| same:48-49 (§2) | `a subscriber more than 64 events behind is dropped with \`Lagged\` and closed.` | `a subscriber more than 64 events behind in the Helper's queue is dropped with \`Lagged\` and closed; an event write not done within the read timeout closes the connection.` |
| same, §8 Known limits | (items 1-2) | add items 3-8 of _Known limits_ above |
| `README.md:4` | `answers \`Ping\`, \`Connect\`, \`Disconnect\` and \`Status\`` | `answers \`Ping\`, \`Connect\`, \`Disconnect\`, \`Status\` and \`Subscribe\`` |
| `docs/01-technical-specs/07-coding-standards/app.md:109` (after the `Refused` sentence ending `the connection stays open.`) | — | `` `Subscribe` turns the connection into a one-way stream of `StateChanged` events (the current state first); at most 4 subscribers (`TooManySubscribers`), one more than 64 events behind gets `Lagged`; any frame after it is refused and the connection closed. `` |
| `crates/core/src/ipc/mod.rs:6` | `` the commands after it are `Ping`, `Connect`, `Disconnect` and `Status` `` | `` … `Disconnect`, `Status` and `Subscribe` `` |
| `crates/core/src/ipc/tunnel.rs:30-38` | `Running` / `Exited` docs ("until task 007…", "reported by one `Status`") | the five states and `ExitReason` docs |
| `crates/core/src/tunnel.rs:1-8` | phases text without signals | adds `Signal` rows, `Publish`, R5 |
| `crates/helper/src/lib.rs:4` | `` (`Hello`, then `Ping`, `Connect`, `Disconnect`, `Status`) `` | `` (… `Status`, `Subscribe`) `` |
| `crates/helper/src/server/connection.rs:12-16` | handle docstring | adds the Subscribe stream, R8, R9 |
| `crates/helper/src/platform/process.rs:6-7, 75` | `drain task that reads to EOF and discards` | `drain task that feeds openconnect's output to the parser and sends its Signals to the actor` |
| `crates/helper/src/server/mod.rs:24` | `Deadline for each frame read (header, then body).` | `Deadline for each frame read (header, then body) and each event write to a subscriber; a subscriber's header read has none.` |
| `crates/test-support/src/bin/fake-openconnect.rs:4-5` | modes closed list | adds `output`, `output-gate`, `orphan` |
| `crates/core/Cargo.toml:3`, `crates/core/src/lib.rs:6-7` | `the openconnect argument builder` | `the openconnect argument builder and output parser` |

## Step-by-Step Instructions

1. `crates/core/src/profile/options.rs`: `impl Serialize for Fingerprint` (str) and `Deserialize`
   (`String` → `TryFrom<&str>`, error → serde custom with no input text).
2. `crates/core/src/openconnect/parser.rs`: `MAX_LINE`, `Signal` (+ `kind`, `Debug`), `LineReader`,
   `Parser`, `OutputParser`; tests T02–T09; `openconnect/mod.rs` exports.
3. `crates/core/tests/fixtures/openconnect-9.21.txt` and `crates/core/tests/openconnect_output.rs` (T01).
4. `crates/core/src/ipc/tunnel.rs`: new `TunnelState`, `ExitReason`, `kind()`, `Debug`; T21.
5. `crates/core/src/ipc/{mod.rs,message.rs}`: `Subscribe`, `StateChanged`, codes, consts; T17, T19, T20.
6. `crates/core/src/ipc/session.rs`: `Subscribed`, `Step::Subscribe`; T18.
7. `crates/core/src/tunnel.rs`: phases, `Input::Signal`, `Effect::Publish`, counter; T10–T16.
8. `crates/test-support`: fake modes + `FakeDir` methods; T39.
9. `crates/helper/src/platform/process.rs`: `Spawned`, drains with `OutputParser` + channel.
10. `crates/helper/src/tunnel/{mod.rs,start.rs}`: signals branch, exit-pending + grace, broadcast,
    `Envelope::Subscribe`, `TunnelHandle::subscribe`, `drain_grace`; T22–T31 in `tunnel/tests.rs`.
11. `crates/helper/src/server/connection.rs`: `Step::Subscribe`, `serve_subscriber`, `log_reply` kinds.
12. `crates/helper/tests/subscribe_e2e.rs` (T32–T35, T37, T38), `hostile.rs` (T36),
    `tunnel_e2e.rs` (T30).
13. Doc fixes outside the task doc (README, app.md, docstrings); the task-doc rows go to the
    orchestrator.
14. Run (quick): `make tools-up`; `make x CMD="cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo nextest run --workspace -E '<filter of the changed tests>'"`; claims list.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1, G1b, G2, G3 each have mechanism, invariant, threat line, allow-list and the refusing default branch with its test (T04 test-defined line, T11 product, T18/T36 test-defined command); §8b shapes map to T02, T03, T06–T08, T14, T29, T31, T33–T36, T28/T38 |
| 2 Kinds | pass | Closed lists: parser shapes P1–P6; `Signal` 5 kinds; `ExitReason` 5; `TunnelState` 5; session inputs after Subscribe (6 requests + every `IpcError`); fake modes. Unlisted kind → `None`+counter / ignored+counter / `Malformed`. Searched the task doc for each named kind (`AuthFailed`, `CertUntrusted`, `CertMismatch`, `CookieRejected`, `Exited`, `Connected as`, `Configured as`, `Login failed`, `Failed to complete authentication`): all in the lists |
| 3 Locks | N/A — no lock; the actor is the single owner of the state and of `subscribe()`; tokio `broadcast`'s internal lock only |
| 4 Tests | pass | Every AC (8), §8 (6 edges + limits), §8b (3 guards, every listed shape), §9b (4), §13 (9 lines) has a row: AC1 T01/T04, AC2 T02, AC3 T03/T23, AC4 T10–T13, AC5 T15/T22/T32, AC6 T25/T26/T33/T34, AC7 T28/T38, AC8 T17/T18/T36; new paths (grace T24, write deadline T35, read-once publish T27) |
| 5 Known limits | pass | 8 items; task-doc §8 rows for 3–8 in _Doc fixes_; R-rulings each tied to a limit or a test |
| 6 Siblings | pass | `grep -rn "TunnelState" crates`, `grep -rn "drain" crates/helper/src`, `grep -rn "IpcError::" crates/agent crates/helper/src` (no exhaustive match outside core), `grep -rn "log_reply\|state = ?" crates/helper/src` → rows in _Siblings_ |
| 7 Doc fixes | pass | searches: `grep -rn 'Disconnect\` and \`Status\|reported by one\|until task 007\|discard' docs README.md crates` (hits: README:4, ipc/mod.rs:6, ipc/tunnel.rs:30/38, tunnel.rs:7, helper lib.rs:4, connection.rs:15, process.rs:7/75), `grep -n "parser\|Subscribe" docs/01-technical-specs` (architecture.md already names the log parser; tech spec §3 already lists `Subscribe`), app.md _Privileged helper and IPC_ (no Subscribe rule) → rows above |
| 8 Outbound order | N/A — no outbound call or job |
| 9 Stale text | pass | no open decision (R1–R13 are rulings for review); round 1; Rust idioms only |
