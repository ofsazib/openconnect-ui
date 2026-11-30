---
task: 013
title: [Desktop] Server fingerprint pinning on first connect, with a loud mismatch warning
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [010, 011]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F6, §Vocabulary (Server fingerprint), §Non-functional (Security); tech §3 Contract; app.md _Privileged helper and IPC_
adr_refs: [0001, 0002]
fr_refs: [FR-CERT-001]
security_sensitive: true # guard: certificate pinning; adds a Helper command (fixed command set widened)
data_loss: false
estimate: 5
created: 2026-11-25
---

# 013 — [Desktop] Server fingerprint pinning on first connect, with a loud mismatch warning

## 1. Objective

Pin every Profile to its server's public key: on the first connect, find the Server fingerprint,
show it, store it in the Profile on the user's confirmation, and pass `--servercert` from then on;
if the server's key ever changes, stop and warn loudly instead of connecting.

## 2. Scope

- New Helper command (IPC v2, unreleased): `ProbeFingerprint { profile: ProfileWire }` — runs the
  pinned openconnect (005) with the Profile's argv plus `--servercert=pin-sha256:<43 × 'A' then
'='>` (a pin that never matches), `--non-inter`, and **no** secret flag and nothing on stdin;
  waits for 007's `CertMismatch { pin }` or exit (20 s deadline); replies
  `Fingerprint { pin }` or `ProbeFailed { reason }`. Refused while a Tunnel is running
  (`AlreadyConnected`). The 005 builder gains `AuthInput::None` (no stdin flag) for this command
  only.
- Agent connect flow (user connect and 012's dialog connect): if the Profile has no
  `server_fingerprint`, first `ProbeFingerprint`, then show the trust dialog:
  - title `Trust this server?`; text `<name> · <server host>`; the pin in a monospaced,
    selectable field; buttons `Trust and Connect` and `Cancel` (default);
  - `Trust and Connect` → store the pin in the Profile (001 update) and continue the connect
    (which now passes `--servercert`, 005);
  - `Cancel` → nothing stored, no connect.
- Mismatch (a stored pin and `Exited { CertMismatch { pin } }` from a connect or a reconnect
  give-up, 010): a critical alert — title `Server identity changed`, text naming the Profile and
  that the server presented a different key, `Cancel` (default) and `Show Details…`. Details show
  the stored and the presented pins and a `Trust New Key` button that needs a second confirmation
  (`Replace the pinned key for <name>?`); confirmed → store the new pin and connect; otherwise
  nothing changes. Never auto-reconnects after a mismatch (010 already gives up).
- `CertUntrusted` with no stored pin (self-signed server, probe path skipped by a race) → handled the same as a probe result: the trust dialog with that pin, when the Agent's one `Connect` frame of that Profile since its last exit was for its current server (Known limit 9, 17).
- Settings (011): the read-only fingerprint field and its `Clear` button (clearing makes the next
  connect probe again).
- Reconnect (010) of a Profile with no stored pin: nothing is sent and the Reconnect policy gives up
  with `NoFingerprint` (`no server fingerprint stored`).

## 3. Out of Scope

- Pinning more than one key per Profile; certificate expiry warnings.
- Client certificates (P2/P3). A system-CA-only mode without a pin.

## 4c. Technical Requirements — Desktop

- Design reference: macOS critical alerts for the mismatch; 011/012's egui style for the trust
  dialog.
- Menus / windows: trust dialog (egui, one instance); Return and Escape, with any modifiers, both choose `Cancel` (the default), so trusting needs a deliberate click or Tab then Space. Mismatch alert (`NSAlert`
  with `.critical` style, Escape = Cancel); details window (egui) with `Trust New Key` disabled until the checkbox `Replace the pinned key for <name>` (the second confirmation) is ticked; Return and Escape choose `Cancel`.
- Platform code: `NSAlert` (critical) in the Agent's `platform/`; Helper uses 005/006/007 paths.
- Threads: probe and store calls on workers; dialogs on the main thread.
- Stored data: the pin in `profiles.toml` (`server_fingerprint`, 001) — not a secret. Nothing in
  the Keychain.
- Processes and IPC: `ProbeFingerprint`, `Fingerprint`, `ProbeFailed`; peer UID check unchanged.
  The probe never receives or writes a secret (no `Secret` field in the command).
- OS states: Agent quits with a dialog open → nothing stored; network drops during the probe →
  `ProbeFailed { network }`, menu shows the error.
- Accessibility: dialog fields and buttons labelled (AccessKit / NSAlert); the pin field is
  selectable so it can be read or copied.

## 5. Functional Requirements

- FR-CERT-001 — full: on first connect show the Server fingerprint, store it in the Profile and
  pass `--servercert`; a mismatch warns loudly.

## 6. Acceptance Criteria

- Connecting a Profile with no stored pin runs `ProbeFingerprint` first; the Helper spawns
  openconnect with the never-matching `--servercert`, no secret flag and an empty stdin, and
  replies with the pin from `CertMismatch` (FR-CERT-001).
- `ProbeFingerprint` has no field that can carry a secret, and its argv contains no
  `--passwd-on-stdin`/`--cookie-on-stdin`/`--printcookie` (by construction: `AuthInput::None`)
  (FR-CERT-001).
- The trust dialog shows the Profile name, host and the exact pin; its default button is
  `Cancel`; `Trust and Connect` stores the pin via 001 and continues the connect with
  `--servercert=<pin>`; `Cancel` stores nothing and sends no `Connect` (FR-CERT-001).
- A Profile with a stored pin connects directly (no probe) with `--servercert=<pin>`
  (FR-CERT-001).
- `Exited { CertMismatch }` with a stored pin shows the critical alert; nothing is stored and no
  reconnect follows unless the user goes through `Show Details…` → `Trust New Key` → the second
  confirmation (FR-CERT-001).
- A probe that ends without `CertMismatch` within 20 s → `ProbeFailed` and the menu error; no
  dialog (FR-CERT-001).
- `ProbeFingerprint` while a Tunnel runs → `AlreadyConnected`; with an invalid Profile field →
  `Malformed` (FR-CERT-001).
- Clearing the pin in Settings makes the next connect probe again (FR-CERT-001).
- A reconnect of a Profile with no stored pin sends no `Connect`, reads no secret and gives up
  with `NoFingerprint` (FR-CERT-001).

## 8. Edge Cases

- Probe output with both `CertUntrusted` and `CertMismatch` lines → the mismatch pin wins (it's
  the key the server presented).
- The server changes keys between probe and connect → the connect gets `CertMismatch` → the loud
  alert (not the first-time dialog).
- Two Profiles for the same server → each pins on its own.
- 012's dialog connect for a Profile without a pin → probe and trust dialog come before the
  password is used.
- Known limits:
  1. The first-connect trust is the user's judgment (trust on first use); the dialog can't prove
     the key is the real one.
  2. The probe costs one extra TLS handshake per Profile, only until a pin is stored.
  3. The probe relies on openconnect 9.x printing the presented pin on a `--servercert` mismatch
     (007's table); 016 checks it against ocserv.
  4. Guard 3 relies on openconnect 9.21 printing `Connected to HTTPS on <host> with ciphersuite …` on stderr in a `--printcookie` run (task 008's finding: all progress on stderr); unverified against a real gateway — 016.
  5. Cookie runs: the TLS-passed line goes to stdout and cert lines to stderr (two pipes, no order), so the latch does not cover them; openconnect prints no server text on stderr in a cookie run (unverified — 016).
  6. A server key change inside one openconnect run after its TLS check (openconnect's own reconnect) is not reported as `CertMismatch` (the latch); the run ends `Exited`, 010 retries, and the fresh run's mismatch shows the alert.
  7. 012's dialog connect goes through `Controller::connect` / `route`: a Profile with no stored pin probes and opens the trust dialog first; the typed password is dropped unsent (T55).
  8. `Duplicate` copies the pin (same server URL); editing the copy's server keeps the old pin until the user clears it (the next connect then shows the mismatch alert, never a silent accept).
  9. A mismatch alert is shown once per `(Profile, exit time)` per Agent run; after an Agent restart, a certificate `Exited` of a `Connect` this Agent run did not build opens no alert or dialog (the menu still shows the exit reason).
  10. While the trust window or the alert flow is open, Profile items are frozen (one flow at a time); a second trust request in that time is dropped (logged) and the user connects again.
  11. A running probe can't be cancelled by the user: the menu click stays pending (items frozen) and `Disconnect` gets `NotConnected` for up to the 20 s probe deadline (+ verify and drain, within the Agent's 35 s).
  12. T29's socket-level variant uses 10 real connections to the Helper binary released by one barrier; the Helper actor still serializes them through its command channel, so "overlap" means all 10 are in flight while the first probe holds the slot (the gated fake proves it).
  13. The Helper still accepts a `Connect` without `server_fingerprint` (from a same-uid client other than the Agent, or an Agent built before 013); the pin rule is enforced in the Agent's one `Connect` sink (F1), not in the Helper's decoder.
  14. `Request::Connect` stays a public core variant over `ProfileWire`; `connect_frame` is the one Agent builder today (connect.rs and reconnect.rs call it), but a new direct construction of `Request::Connect` in the Agent would compile; the reviewer checks it by reading.
  15. The Guard 3 TLS latch also hides a real `--servercert` mismatch reported after an HTTP redirect to another host
      (the run fails closed, but the loud alert is not shown); 016 checks it against ocserv.
  16. A probe holds the Tunnel slot for up to its 20 s deadline even when the connection that asked for it
      closes; only a same-uid client can do this, and it is time-bounded.
  17. The `Exited` presenter is the one server of the Agent's `Connect` frames of `p` since `p`'s last `Exited`, `Suspended` or user `Disconnect`, not a server the Helper reports. It is wrong only if a previous Tunnel's `Exited` of `p` is handled after a new frame of `p` was announced and a second frame of `p` for another server is announced before the new Tunnel's own exit (a server edit and a second click inside that window; the Helper refuses the second frame `AlreadyConnected`). A wrong presenter never stores without the user's two-step `Trust New Key` and the worker's CAS on that server.
  18. Frames whose Tunnel ended without an `Exited` or `Suspended` of `p` and without the user's `Disconnect` (the Helper restarted, `HelperDown`), or a frame the Helper refused (`Busy`, `AlreadyConnected`, a write error), stay noted; a later frame for another server then makes two servers, and that certificate exit opens nothing (fails closed, no alert).
  19. The prompt and the trust window can both be open (a prompt opened by a Reconnect give-up while the trust window is open); a trusted connect while the prompt is open is refused by the frozen menu (nothing connects; the prompt's own `Connect` then uses the stored pin).

## 8b. Hostile shapes

- Guard 1, the probe command. Threat model: the probe becoming a way to run openconnect with a
  secret, extra arguments, or while a Tunnel runs. Allow-list: `ProbeFingerprint { profile }`
  with 001's validated fields. Refused, each a §13 test: an extra `secret`/`args` field,
  a protocol outside the list, server `-s x`, a probe during `Running`, ten concurrent probes (one runs, others `Busy`); a `Connect` during a probe → `Busy`.
- Guard 2, trusting a key. Threat model: a pin stored without the user's deliberate action, or
  a mismatch silently accepted. Refused: Return/Escape on the trust dialog never trusts (default
  is Cancel); the mismatch alert has no one-click trust; a reconnect after `CertMismatch` never
  happens automatically; a pin that fails 001's rule is never shown or stored.
- Guard 3, spoofed output. A gateway banner containing a fake `None of the … fingerprint(s) …:
pin-sha256:…` line → 007's parser accepts the cert lines on a stream only until openconnect's TLS-passed line (`Connected to HTTPS on …`) appears on it; tested with a banner line arriving after the TLS-passed line.
- Guard 4, no pinless connect. Threat model: a Tunnel started on the system CA check alone (a pinless Profile reaching `Connect`, or a stale Settings Save wiping a just-stored pin). Refused: `connect_frame`, `connect_task` and `attempt_task` take a `PinnedProfile` (a Profile with a stored pin, by construction); a reconnect without a pin gives up with `NoFingerprint`; Settings Save writes the stored pin unless `Clear` was pressed.

## 9. Dependencies

- 010 (give-up on `CertMismatch`, connect flow), 011 (Settings fingerprint field, egui plumbing;
  through them 001, 005, 007, 009).

## 9b. Interactions with merged work

- 005's argv builder gains `AuthInput::None` (probe only); its exhaustive token test gains rows;
  the stdin flags never appear with it.
- 006's Helper command set gains `ProbeFingerprint` (with its single-owner rule: a probe holds the
  Tunnel slot until it ends).
- 007's `CertMismatch`/`CertUntrusted` signals are consumed; its table unchanged; its parser gains the TLS latch (Guard 3). 010's Reconnect policy gains `GiveUpReason::NoFingerprint`.
- 009/012's connect paths call the probe first when no pin is stored.
- 001's `server_fingerprint` field is written through `update`.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- The never-matching pin: `pin-sha256:` + 43 × `A` + `=` (valid base64 shape, impossible as a real
  SHA-256 of a key in practice).

## 11. QA Notes

- New Profile for a CA-signed gateway → connect → "Trust this server?" with a pin; compare with
  `openconnect --servercert pin-sha256:AAAA…= <server>` run by hand (same pin). Trust → connected;
  Settings shows the pin.
- Edit the pin in `profiles.toml` to another valid value → connect → the critical alert; Cancel →
  nothing changes; Show Details → both pins; Trust New Key → confirm → connects.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given a Profile without a pin and a fake openconnect that prints the mismatch line, then the
      probe's argv has the dummy `--servercert`, no secret flags, empty stdin, and the reply is
      the pin.
- [ ] Given each Guard 1 shape, then refused as stated and nothing spawned (or one spawn).
- [ ] Given the trust dialog, then Return and Escape both cancel; `Trust and Connect` stores the pin
      and the next `Connect` argv has `--servercert=<pin>`.
- [ ] Given a stored pin, then no probe and `--servercert=<pin>`.
- [ ] Given `CertMismatch` with a stored pin (user connect and 010 give-up), then the critical
      alert, nothing stored, no `Connect`; only the two-step trust stores the new pin.
- [ ] Given a probe with no mismatch line in 20 s (injected time), then `ProbeFailed`.
- [ ] Given a banner line spoofing the mismatch text after the TLS-passed line, then it is ignored.
- [ ] Given Settings `Clear`, then the next connect probes.
- [ ] Core: argv rows and the flow state machine tested in `ocui-core`; dialogs through the
      platform trait fakes.
- [ ] UI thread: probe and store on workers (debug check). Accessibility: labels present, pin
      selectable.

## 14. Spec Reference Summaries (Pre-fetched)

- §F6: on first connect show the fingerprint, store it in the Profile, pass `--servercert`; warn
  loudly on mismatch.
- §Vocabulary: Server fingerprint. openconnect's format: `pin-sha256:<base64 SHA-256 of the
public key>`; on a `--servercert` mismatch it prints "None of the N fingerprint(s) specified via
  --servercert match server's certificate: <pin>".
- §Non-functional: the Helper accepts only its fixed command set with validated Profile fields.
- ADR 0001: every new root capability widens the Helper's fixed command set and gets refusal
  tests.
