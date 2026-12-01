---
task: 010
title: [Desktop] Reconnect policy with backoff, Session cookie first and give-up
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [009]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F5, §Architecture (core: reconnect state machine), §Non-functional (Reliability); tech §7; ADR 0001 (Agent owns the Reconnect policy)
adr_refs: [0001]
fr_refs: [FR-RECON-002, FR-RECON-004]
security_sensitive: false # a pure policy over existing paths: secrets are read and sent only through 008/009's code; no secret store or outbound call; convention guards G1–G5 (plan) and a non-secret marker file
data_loss: false
estimate: 5
created: 2026-11-25
---

# 010 — [Desktop] Reconnect policy with backoff, Session cookie first and give-up

## 1. Objective

When a Tunnel ends unexpectedly, bring it back without the user: retry with exponential backoff
and jitter, try the Session cookie before the password, and stop — with a clear reason — when
retrying can't help. This settles spec gaps 5 (when to give up) and 6 (who reconnects).

## 2. Scope

- `ocui-core::reconnect`: a pure Reconnect policy state machine (no I/O, injected clock and
  random source):
  - states `Idle | Waiting { attempt, until } | Attempting { attempt, auth } | GaveUp { reason }`;
  - delays 2, 4, 8, 16, 32, 60, 60, … s, each multiplied by a uniform factor in [0.8, 1.2];
  - gives up after 8 failed attempts or 10 minutes since the drop, whichever is first;
  - gives up at once on `AuthFailed`, `CertUntrusted`, `CertMismatch`, a missing password, or
    Keychain `Locked`/`AccessDenied`;
  - `CookieRejected` → the next attempt (immediately, no delay) uses the password; it doesn't
    count as a failure;
  - a user Connect or Disconnect cancels the policy.
- Triggers: `Exited` that the user didn't cause (not after a user Disconnect / Quit), for the
  Profile that was active. Not triggered by `Exited` from a user-started connect that never
  reached `Connected` (that is a connect failure, shown as an error).
- Agent runtime: runs the policy, sends `Connect` with `next_auth` (008) on each attempt, shows
  the reconnecting state (009's dashed icon; status line `Reconnecting to <name> (attempt 3) in
14 s…`), and on give-up shows `Error: <reason> — gave up after <n> attempts`.
- Resume on Agent start: if the first `Subscribe` state is an `Exited` with `was_connected: true` for a known Profile within the 10-minute budget, the policy resumes with the live-drop reason table: a network exit waits 2 s and tries the cookie first, `CookieRejected` tries the password at once, `AuthFailed`/`CertUntrusted`/`CertMismatch` give up at once. An `Exited` with `was_connected: false` (a connect that never reached `Connected`), older than 10 minutes or for an unknown Profile shows the error only.
- 007's `Exited` state gains `at` (a timestamp) so the Agent can apply the budget on resume, and `was_connected` (true only when openconnect had reported its address) so it can tell a drop from a failed connect (IPC v2 is unreleased; no version bump).

## 3. Out of Scope

- Network change and sleep/wake triggers (014 feeds this machine).
- Notifications (015). The password prompt after `AuthFailed` (012).
- openconnect's own short-drop handling (`--reconnect-timeout`, 005).

## 4c. Technical Requirements — Desktop

- Design reference: 009's menu (reconnecting icon and status line).
- Menus / windows: status line texts above; the Profile item shows `Cancel reconnect <name>`
  while `Waiting`/`Attempting` (click → cancel, deletes nothing).
- Platform code: none; the policy is pure `ocui-core`; the Agent's Reconnect policy driver (a tokio task) gives it a
  clock, a random source and timers.
- Threads: the policy runs in the Agent's tokio runtime; delays are async timers; state updates
  reach the main thread through the event-loop proxy (009).
- Stored data: cookie and password through 004/008. New: a cancelled-drop marker (the Profile id and
  the `Exited.at` of the drop the user cancelled with `Cancel reconnect`; no secret, no username or
  server) kept outside the Keychain, in `reconnect.toml` next to `profiles.toml` (versioned, written atomically, mode 0600), so the resume rule on Agent start skips that same drop (human
  decision 2026-11-26, review r1 F1).
- Processes and IPC: `Connect` as in 009/008; `Exited.at` added.
- OS states: Agent quits while `Waiting` → nothing retries (Helper records `Exited`); Agent
  restarts → resume rule; Mac sleeps while `Waiting` → timers pause with the process, budget is
  measured on the wall clock so a long sleep ends it (014 refines).
- Accessibility: status line text carries the attempt and delay (readable by VoiceOver).

## 5. Functional Requirements

- FR-RECON-002 — full (policy): on unexpected Tunnel exit, retry with exponential backoff and
  jitter (2 s → 60 s cap), reusing the Session cookie first, then full authentication.
- FR-RECON-004 — policy part: give up after N failures (8, or 10 minutes) or on authentication
  rejection, and show it; the notification is 015.

## 6. Acceptance Criteria

- Given an unexpected `Exited` (network kind) while `Connected`, the policy waits 2 s ± 20 %,
  then attempts; successive failures wait 4, 8, 16, 32, 60, 60 s (each ± 20 %) (FR-RECON-002).
- Each attempt uses `next_auth`: the cookie if stored, else the password; after
  `CookieRejected` the very next attempt uses the password with no added delay and the failure
  count is unchanged (FR-RECON-002).
- The 8th failed attempt, or the 10-minute budget, ends in `GaveUp { reason: TooManyFailures |
BudgetExceeded }` (FR-RECON-004).
- `AuthFailed`, `CertUntrusted`, `CertMismatch`, a missing password and Keychain
  `Locked`/`AccessDenied` end in `GaveUp` with that reason at once, with no further attempt
  (FR-RECON-004).
- A `Connected` during the policy resets it to `Idle` (FR-RECON-002).
- A user Disconnect, Quit or `Cancel reconnect` stops the policy; no attempt follows
  (FR-RECON-002).
- An `Exited` after a user Disconnect, or from a user-started connect that never reached
  `Connected`, doesn't start the policy (FR-RECON-002).
- On Agent start, an `Exited` with `was_connected: true` within the last 10 minutes for a known Profile resumes the policy; one with `was_connected: false`, older, or for an unknown Profile shows the error only (FR-RECON-002).
- The menu shows the reconnecting icon and the attempt/delay status line while `Waiting` or
  `Attempting`, and the give-up text after `GaveUp`: `Error: <text> — gave up after <n> attempts`
  (`1 attempt` singular), <text> one of `reconnect failed`, `reconnect timed out`,
  `authentication failed`, `server certificate not trusted`, `server fingerprint mismatch`,
  `no saved password`, `Keychain locked`, `Keychain access denied` (FR-RECON-004).
- Every transition is logged with the attempt number and reason kind only (no secret, username or
  server).

## 8. Edge Cases

- Jitter bounds: the factor is never outside [0.8, 1.2]; with a fixed random source the delays
  are exact (deterministic tests).
- 10-minute budget reached while `Waiting` → `GaveUp(BudgetExceeded)` without the last attempt.
- `AlreadyConnected` reply to an attempt (another client connected) → the stream state wins; the
  policy resets.
- Helper unreachable during an attempt → counts as a failed attempt.
- Clock jumps (wall clock changed) → delays use the monotonic clock; only the budget uses wall
  time.
- Known limits:
  1. With the Agent not running, nothing reconnects (gap 6 decision); resume covers restarts
     within 10 minutes.
  2. The policy can't tell a gateway outage from a local one; 014 adds network-change hints.
  3. A stale cookie always costs one rejected attempt before the password is used.
  4. Jitter is uniform over 401 permille steps (0.8, 0.801, …, 1.2), not a continuous range; `StdRandom` is a hash of a counter under per-process random keys, not a cryptographic source.
  5. `Cancel reconnect`, or a user Connect of another Profile, that reaches the Reconnect policy driver after an attempt's frame is written leaves that attempt's Tunnel running: it is not torn down; if it connects, the menu shows it connected (the user can Disconnect), and the other Profile's Connect gets 009's `AlreadyConnected` error.
  6. An `Attempting` whose `Connecting` and `Exited` are both lost to a `Lagged` resubscription with an `Exited` equal to the last one (same reason, same second) stays `Attempting` until the next state change; the Helper link's own outage handling is 009's.
  7. A long sleep ends the budget at the first timer after wake (up to 72 s later), not at wake; 014 refines.
  8. After a Helper restart while `Waiting`, the state is `Idle` and the policy keeps retrying until its limits (the Tunnel is gone either way).
  9. A user Disconnect or `Disconnect and Quit` that races a drop (openconnect exits on its own just before the Disconnect reaches the Helper) leaves `Exited{was_connected: true}`; if the Agent then restarts within 10 minutes it resumes the policy against that Disconnect (the Helper's state carries no record of it). Within one Agent run the race is handled (`user_stopped`).
  10. While `Attempting`, a Tunnel state for another Profile (another client of the Helper) resets the policy to `Idle` without cancelling the attempt; an attempt still reading the Keychain then sends its `Connect`, which the Helper refuses with `AlreadyConnected` (the credentials are the attempt's own Profile's).
  11. The cancelled-drop marker holds one drop, matched by Profile id and `Exited.at` (whole seconds). A marker the Agent can't read (an I/O error, not a regular file, over 1024 bytes, malformed, another `schema_version`) is read as none, and a marker it couldn't write (an I/O error, no usable `HOME`, or a write still running when the app's 1 s runtime shutdown ends) isn't there: in both cases an Agent restart within 10 minutes resumes the cancelled drop (within the run the Cancel holds). A later drop of the same Profile stamped in the same second as the cancelled one is skipped on restart.
  12. A hardlink at the marker path is read like the file itself (a regular file of the same user; the marker holds no secret).
  13. An attempt already running when a Settings edit changes its Profile uses the Profile it started with; later attempts use the edited Profile.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]. The policy only decides _when_ to call 008/009's
  connect path; secret handling is tested there.

## 9. Dependencies

- 009 (Agent runtime, menu states, Connect path; through it 008, 007, 004…).

## 9b. Interactions with merged work

- 007's `Exited` state gains `at` and `was_connected`; 007's state-machine and stream tests still pass with them.
- 008's `next_auth` and cookie deletion on `CookieRejected`: the policy calls them; 008's tests
  unchanged.
- 009's view model gains the reconnecting texts and the `Cancel reconnect` item; its table test
  gains rows.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Model the policy as `fn step(state, input, now, rng) -> (state, Vec<Effect>)`; effects are
  `StartTimer(d)`, `Connect(auth)`, `ShowState`.

## 11. QA Notes

- Connected to a real gateway, kill openconnect (`sudo pkill -9 openconnect`): the icon goes
  dashed, the status line counts down, it reconnects without a password prompt (cookie).
- Pull the network for 15 minutes: it gives up with "gave up after 8 attempts" (or budget).
- Change the password on the server side / wrong password: gives up at once with "authentication
  failed".

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given the policy with a fixed random source, when attempts fail, then the delays are exactly
      2, 4, 8, 16, 32, 60, 60, 60 × the factor (table test), and the 8th failure gives up.
- [ ] Given the random source at 0.8 and 1.2, then the delays are at the bounds.
- [ ] Given a stored cookie, then attempt 1 uses `Cookie`; given `CookieRejected`, then the next
      attempt is immediate with `Password` and the failure count unchanged.
- [ ] Given each give-at-once reason, then `GaveUp` with it and no `Connect` effect.
- [ ] Given the 10-minute budget passes while `Waiting`, then `GaveUp(BudgetExceeded)`.
- [ ] Given `Connected` mid-policy, then `Idle`.
- [ ] Given a user Disconnect / Quit / Cancel reconnect, then no further `Connect`.
- [ ] Given an `Exited` after user Disconnect / from a never-connected user connect, then no
      policy.
- [ ] Given Agent start with an `Exited` 5 min / 15 min old, then resume / error only.
- [ ] Given the Agent runtime with a fake Helper scripting drops, then the menu view model shows the
      reconnecting texts and the give-up text (integration test with injected time).
- [ ] Given `capture_logs()`, then transitions log attempt and reason only.
- [ ] Core policy tested in `ocui-core` without the OS; UI thread not blocked (timers async).

## 14. Spec Reference Summaries (Pre-fetched)

- §F5: openconnect's `--reconnect-timeout` handles short drops; on unexpected exit retry with
  exponential backoff + jitter (e.g. 2 s → 60 s cap), reusing the Session cookie first, falling
  back to full auth; re-check on network change and on wake; give up after N failures or on auth
  rejection, and notify.
- §Architecture / ADR 0001: the Agent owns the Reconnect policy; `core` holds the reconnect state
  machine, pure Rust.
- §Non-functional: Helper survives Agent crashes; Agent reattaches on restart.
- Register gap 5 is settled here: 8 failed attempts or 10 minutes; give up at once on auth or
  certificate failures. Gap 6: only the Agent reconnects; it resumes on start within the budget.
