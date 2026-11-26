---
task: 007
title: [Desktop] Parse openconnect output into Connection state events
type: Story
priority: P1
status: Changes Requested
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [006]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Architecture (core: log parser), §F1 (states), §F6 (fingerprint), §F7 (reasons); tech §3 Contract (Subscribe, events); app.md _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [FR-MENU-001, FR-CERT-001]
security_sensitive: true # privileged Helper IPC: new Subscribe stream; parses untrusted gateway/openconnect output in a root process
data_loss: false
estimate: 5
created: 2026-11-25
---

# 007 — [Desktop] Parse openconnect output into Connection state events

## 1. Objective

Turn openconnect's output into typed Connection state changes — connected with the assigned IP,
authentication failed, Server fingerprint untrusted or mismatched, Session cookie rejected,
exited — and push them to the Agent over a `Subscribe` stream, so the menu (009), the Reconnect
policy (010) and pinning (013) react to what the Tunnel is really doing.

## 2. Scope

- `ocui-core::openconnect::parser`: a closed table of openconnect 9.x message shapes per stream → `Signal`s (`Configured as` / `Connected as` matched on stdout only, every other shape on stderr only; a shape on the other stream is unrecognized):
  - `Configured as <ip>…` (and the older `Connected as <ip>…`) → `Connected { ip }`
    (IPv4 or IPv6 parsed into `IpAddr`);
  - the stderr line `To trust this server in future, perhaps add this to your command line:` immediately followed by `    --servercert pin-sha256:<44>` (openconnect 9.21 prints `Server certificate verify failed…` on stdout, whose order against stderr is not kept)
    → `CertUntrusted { pin }`;
  - `None of the N fingerprint(s) specified via --servercert match server's certificate:
pin-sha256:<44>` → `CertMismatch { pin }`;
  - exactly `Login failed`, `Login failed.` or `Failed to complete authentication` (stderr) → `AuthFailed`;
  - `Cookie was rejected by server; exiting.` → `CookieRejected`;
  - every other line, and a table line whose IP or pin fails its parser → dropped, counted (`unrecognized_lines`), never logged as text.
    Lines longer than 4 KiB are cut before matching; a pin is accepted only if it passes 001's
    `pin-sha256:` rule.
- Tunnel state (Helper, `ocui-core` state machine from 006) enriched:
  `Idle | Connecting { profile_id } | Connected { profile_id, ip, since } | Disconnecting |
Exited { profile_id, reason }` with `reason` = `AuthFailed | CertUntrusted { pin } |
CertMismatch { pin } | CookieRejected | Exited { code_or_signal }`. `Status` returns it.
- IPC v2 addition: `Subscribe {}` → the connection becomes a one-way event stream: first event is `StateChanged` with the current state (an `Exited` state is not consumed), then `StateChanged { state }` on every change, including `Status`'s read-once `Exited` → `Idle`. At most 4 subscribers
  (a fifth gets `TooManySubscribers`); a subscriber more than 64 events behind in the Helper's queue is dropped with `Lagged` and closed; an event write not done within the read timeout closes the connection.

## 3. Out of Scope

- What the Agent does with events: menu (009), reconnect (010), first-connect pin dialog (013),
  notifications (015).
- Capturing the Session cookie (008 adds its own line kind to this table).
- Statistics (bytes, P2), DTLS/ESP transport details (not needed for MVP; counted as
  unrecognized).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A]
- Platform code: none new; the parser and state machine are pure `ocui-core`; the Helper feeds
  lines from 006's drain tasks into them.
- Threads: Helper tokio runtime; one broadcast channel (capacity 64) from the Tunnel task to
  subscriber tasks; no task blocks the Tunnel on a slow subscriber.
- Stored data: none. The assigned IP and pins are held in memory only and sent to the allowed
  user's subscribers; logs carry the event kind, never the IP or pin (no personal data).
- Processes and IPC: `Subscribe {}` and `StateChanged { state }`, `TooManySubscribers`, `Lagged`
  added to protocol version 2 (still unreleased, so no version bump). Peer UID check unchanged.
- OS states: Agent restarts → resubscribes and gets the current state first; Helper restarts →
  subscribers see the connection close and resubscribe (009 does the retry).
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-MENU-001 — data part: the Helper reports disconnected / connecting / connected /
  disconnecting / error states (with reason) so the menu-bar icon can reflect them; the icon is 009.
- FR-CERT-001 — capture part: the Server fingerprint (openconnect's `pin-sha256:` pin) is
  captured on an untrusted or mismatched certificate and sent to the Agent; showing, storing and
  passing it is 013.

## 6. Acceptance Criteria

- Each line shape in §2's table, read on its own stream (stdout: `Configured as` / `Connected as`; stderr: the others), yields exactly its `Signal`; every other line, including a shape on the other stream, yields nothing and
  increments `unrecognized_lines` (table test with fixture lines taken from openconnect 9.21's
  message strings) (FR-MENU-001).
- `Connected` carries the IP parsed from the line; a line whose IP doesn't parse yields nothing
  (FR-MENU-001).
- A pin is captured only when it matches 001's `pin-sha256:` + 44 base64 rule; a malformed pin
  yields no `CertUntrusted`/`CertMismatch` (the Tunnel still ends `Exited { code }`)
  (FR-CERT-001).
- State transitions follow the table: `Connect` → `Connecting`; `Connected` signal →
  `Connected { ip, since }`; `Disconnect` → `Disconnecting` → `Idle`; child exit after `AuthFailed` / `CertUntrusted` / `CertMismatch` / `CookieRejected` → `Exited` with the first such reason of that run (a later one is ignored and counted), otherwise `Exited { code_or_signal }`; a `Disconnect` or Helper shutdown ends in `Idle` whatever reason was recorded; any other (state, signal) pair is ignored and counted
  (FR-MENU-001).
- `Subscribe` sends the current state first, then every change in order; `Status` returns the
  same state (FR-MENU-001).
- A fifth concurrent subscriber gets `TooManySubscribers`; a subscriber more than 64 events behind in the Helper's queue is dropped with `Lagged`, one whose socket stays full past the read timeout is closed, and neither blocks the Tunnel or other subscribers
  (FR-MENU-001).
- No unrecognized line, IP or pin text appears in any log line at any level, including trace
  (`capture_logs()`) (FR-CERT-001).
- `Subscribe` before Hello → `OutOfOrder`; with an extra field → `Malformed`.

## 8. Edge Cases

- Signals apply only once openconnect is running and its password is written (wire `Connecting` or `Connected`); before that, while `Disconnecting`, `Idle` or `Exited`, they are ignored and counted. A line printed before the password write is processed just after it (Known limit 7).
- Two `Connected` lines (reconnect inside openconnect's own `--reconnect-timeout`) → the IP and
  `since` update; one `StateChanged` per change.
- Line split across two pipe reads → reassembled before matching (line-buffered reader).
- A 1 MiB line with no newline → cut at 4 KiB, rest discarded until the next newline.
- Non-UTF-8 bytes in a line → lossy-decoded for matching; never logged.
- Subscriber connects while `Exited` → gets `Exited` first.
- Known limits:
  1. The table matches openconnect 9.x's English messages; another version or a localized build
     can make a line go unrecognized (the state then stays `Connecting` until exit). 016's
     integration test against ocserv guards the main shapes.
  2. Auth failure wording differs by protocol; lines not in the table end as
     `Exited { code }` instead of `AuthFailed`.
  3. Text the gateway controls that openconnect prints verbatim on stderr (form banner, error, message; it may hold newlines) and that is exactly a P2-P6 shape with a valid field is taken as openconnect's own. The wire reason can then be wrong, including `CertUntrusted` with a gateway-chosen pin, so 013 shows a captured pin as unverified. P1 is matched on stdout only (R14). The Helper takes no action on any Signal other than updating the reported state.
  4. A dual-stack Tunnel reports its IPv4 address only (R12).
  5. Up to 4 same-UID subscribers that keep reading hold every slot; a fifth (e.g. a restarted Agent) gets `TooManySubscribers` until one leaves (009 retries). A non-reading one is closed after the write deadline (R9) only once its socket buffer is full.
  6. Signals a grandchild writes to the inherited pipes after the child's exit plus `DRAIN_GRACE` are dropped; the drain task keeps reading until that process closes them.
  7. Lines the child prints before its start finished are processed after it (the actor gets the signal receiver with the child), i.e. in `Running`; real openconnect reads the password at option parsing, before any network output.
  8. `Lagged` counts Helper-side queued events (R13), not bytes in the socket buffers.
  9. R14 assumes no gateway-controlled text reaches openconnect's stdout at the start of a line: the pinned vpnc-script prefixes banner lines with `| `. A changed script, or an openconnect version that prints gateway text at info level, would make a forged `Configured as` line possible again; 016's ocserv test should carry a regression row.

## 8b. Hostile shapes

- Guard 1, the parser. Threat model: a gateway (or a man-in-the-middle before pinning) sending
  banner or error text crafted to fake a state, inject a pin, or blow up memory in a root
  process. Allow-list: the line shapes in §2 with typed fields. Refused / neutralized, each a §13
  test: a line `Configured as 1.2.3.4` on stderr, where the gateway's form banner, error and message go (ignored: P1 is matched on stdout only), the same line outside `Connecting` / `Connected` (ignored), `--servercert pin-sha256:` with 43/45 chars or `$(…)`, a pin with `\n`, a 1 MiB
  line, 100 000 short lines (no growth beyond the counters), NUL and ANSI escape bytes, an IP
  field `999.1.1.1` or `fe80::1%en0` (scope ids refused).
- Guard 2, the stream. Threat model: a subscriber starving the root process or other
  subscribers. Refused: a fifth subscriber; a subscriber more than 64 events behind in the Helper's queue (`Lagged`, closed) or whose socket stays full past the read timeout (closed, no reply); a subscriber sending a frame after `Subscribe` (a decoded command → `Malformed`, an undecodable frame → its decode code, e.g. `UnknownCommand` / `FrameTooLarge`; then closed).
- Guard 3, privacy. No line text, IP or pin in logs (tested at every level).

## 9. Dependencies

- 006 (Tunnel state machine, output drain, IPC v2; through it 001, 003, 005).

## 9b. Interactions with merged work

- 006's state machine gains states; its tests (teardown, single owner, Agent disconnect) still
  pass with the new states.
- 006's drain tasks now feed the parser instead of discarding; the "pipes never block the child"
  test still passes.
- 001's pin type is reused for capture; 013 will store it.
- 000.01's hostile IPC table runs again with `Subscribe` added.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Match with fixed prefixes and small hand-written parsers, not regex over the whole line;
  `tokio::sync::broadcast` with capacity 64 gives the `Lagged` behaviour.
- Keep fixture lines in `crates/core/tests/fixtures/openconnect-9.21.txt`.

## 11. QA Notes

- With a real gateway: connect (through 009, or a dev client) and watch `Subscribe` events:
  Connecting → Connected with the right IP; wrong password → Exited AuthFailed; a self-signed
  ocserv without a pin → Exited CertUntrusted with a pin that matches `openconnect`'s own
  suggestion.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given each fixture line in the table, then the expected `Signal` (table test); given each
      other fixture line, then nothing and the counter increments.
- [ ] Given each Guard 1 shape, then it is ignored or cut as stated and memory stays bounded.
- [ ] Given each (state, signal) pair, then the transition table holds (exhaustive test over the
      enum product).
- [ ] Given a running fake openconnect printing a scripted sequence, then a subscriber receives
      the current state first and every change in order; `Status` matches.
- [ ] Given 4 subscribers, then a fifth gets `TooManySubscribers`; given a subscriber that stops reading and resumes, then it gets a prefix of the events in order and `Lagged`; given one that never reads, then it is closed after the read timeout; in both cases the others still receive every event.
- [ ] Given `capture_logs()` at trace, when scripted lines with a planted username, IP and pin
      are processed, then none of them appears in the logs.
- [ ] Given `Subscribe` before Hello / with an extra field / followed by a command or an undecodable frame, then `OutOfOrder` / `Malformed` / `Malformed` or the frame's decode code, and closed.
- [ ] Parser and state machine tested in `ocui-core` without processes.
- [ ] UI thread: N/A (Helper). OS states: Agent and Helper restart covered by resubscribe tests.

## 14. Spec Reference Summaries (Pre-fetched)

- §Architecture: `core` holds the log parser and reconnect state machine, pure Rust.
- §F1: the icon reflects disconnected / connecting / connected / reconnecting / error; the status
  line shows Profile, assigned IP, uptime.
- §F6: on first connect show the fingerprint, store it in the Profile, pass `--servercert`; warn
  loudly on mismatch. openconnect's pin format is `pin-sha256:<base64 SHA-256 of the public
key>`; it prints the pin on an untrusted certificate and on a `--servercert` mismatch.
- §F7: notifications include the failure reason.
- tech §3: fixed command set includes `Subscribe`; typed replies and events.
