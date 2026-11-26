---
task: 014
title: [Desktop] Suspend on sleep, resume on wake and react to network changes
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [010]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F5 (re-check on network change and wake; disconnect cleanly before sleep), §Architecture (Agent: network/sleep monitoring); tech §3; app.md _Privileged helper and IPC_, _Platform code_
adr_refs: [0001, 0006, 0007]
fr_refs: [FR-RECON-003]
security_sensitive: true # privileged Helper IPC: two new commands that signal the root-run openconnect
data_loss: false
estimate: 5
created: 2026-11-25
---

# 014 — [Desktop] Suspend on sleep, resume on wake and react to network changes

## 1. Objective

Make the Tunnel survive the Mac's daily life: before sleep, disconnect cleanly but keep the
gateway session; on wake, reconnect with the Session cookie (no password or MFA); on a network
change, recover at once instead of waiting for a timeout.

## 2. Scope

- Two new Helper commands (IPC v2, unreleased), struct variants, peer check unchanged:
  - `Suspend {}` — while `Connected`/`Connecting`: send openconnect SIGHUP (disconnect without
    logging the session off; openconnect restores routes and DNS and exits), wait up to 5 s,
    then fall back to 006's teardown (SIGTERM → SIGKILL). State becomes
    `Suspended { profile_id, at }`. Reply `Suspended { how: Hangup | Terminated | Killed }`.
    While `Idle`/`Exited` → `NotConnected`. While `Suspended`: `Disconnect` → `Idle`, reply `Disconnected { how: Clean }`, no signal (Known limit 4).
  - `Kick {}` — while `Connected`: send openconnect SIGUSR2 (reconnect now, same process);
    reply `Kicked`; a second `Kick` within 2 s of the last SIGUSR2 → `Refused { error: Busy }`. Otherwise → `NotConnected`.
- Agent `platform/power`: `NSWorkspaceWillSleepNotification` → if a Tunnel is connected or
  connecting, `Suspend`; the handler forwards the event at once, and a worker waits up to 10 s
  for the reply. `NSWorkspaceDidWakeNotification` → if the state is `Suspended` (or the policy
  was `Waiting`), start/resume the Reconnect policy (010) at attempt 1 with no delay, cookie
  first (008).
- Agent `platform/network`: a network path monitor (`system-configuration` dynamic store keys
  for the primary interface and IPv4/IPv6 state) with a 2 s debounce → `NetworkChanged`:
  - Tunnel `Connected` → `Kick`;
  - policy `Waiting` → attempt now (the delay is skipped once per change);
  - no network (no primary interface) → the policy pauses its budget clock until a network
    returns.
- 010's policy gains the inputs `Sleep`, `Wake`, `NetworkChanged`, `NetworkLost`, `NetworkBack` and the states `Suspended`, `Resuming`, `Offline`; the Agent also sends `Kick` on `NetworkBack` while `Connected`; and the
  rule that a `Suspended` state isn't a failure (it doesn't count toward the 8 attempts).
- Menu (009): `Suspended` (Tunnel or policy) shows the disconnected icon and status `Paused for sleep — <name>`, unless the policy gave up: a `GaveUp` view wins over a Tunnel `Suspended` and shows 010's give-up row (`Error: <text> — gave up after <n> attempts`, its icon), as for `Idle`/`Exited`; policy `Offline` shows the reconnecting icon and status `Waiting for network — <name>`.
- Sleep while `AwaitingOtp` (task 018) → `Suspend` ends the run.

## 3. Out of Scope

- Trusted networks and auto-connect rules (P2).
- Lid-closed with an external display, Power Nap specifics (handled as ordinary wake/sleep).
- A Helper-side network monitor (only the Agent watches; gap 6 decision).

## 4c. Technical Requirements — Desktop

- Design reference: 009's menu states.
- Menus / windows: status lines `Paused for sleep — <name>` (Tunnel or policy `Suspended`, unless the policy gave up — then 010's give-up row, as for `Idle`/`Exited`) and `Waiting for network — <name>` (policy `Offline`); no new windows.
- Platform code: `NSWorkspace` sleep/wake notifications (objc2) in `platform/power`;
  `system-configuration` dynamic store in `platform/network`; both behind traits so the policy
  and runtime are tested with fakes.
- Threads: notifications arrive on the main thread and are forwarded at once to the runtime; the
  will-sleep wait for the `Suspend` reply happens on a worker, never blocking the main thread's
  event processing beyond posting the message (the wait is bounded at 10 s).
- Stored data: none new.
- Processes and IPC: `Suspend {}`, `Kick {}`, replies `Suspended { how }`, `Kicked`, `Refused { error: Busy }`; state
  `Suspended { profile_id, at }` in `Status`/`Subscribe`.
- OS states: sleep while Connected / Connecting / Waiting / Idle; wake with and without network;
  network switch Wi-Fi ↔ Ethernet while Connected; network lost and back; sleep with the Agent not
  running (nothing suspends — Known limit 1); Helper restarted during sleep (state `Idle` on
  wake → the policy treats the missing Tunnel as a drop within budget).
- Accessibility: status text only.

## 5. Functional Requirements

- FR-RECON-003 — full: re-check on network change and on wake; disconnect cleanly before sleep.

## 6. Acceptance Criteria

- On will-sleep with a connected Tunnel, the Agent sends `Suspend`; the Helper sends SIGHUP; a
  child that exits within 5 s → `Suspended { how: Hangup }`; one that doesn't → 006's teardown
  and `Terminated`/`Killed` (FR-RECON-003).
- After `Suspend`, the stored Session cookie is kept (not deleted as on a user Disconnect)
  (FR-RECON-003).
- On did-wake with state `Suspended`, the policy starts at once (no 2 s delay) with
  `Secret::Cookie` if stored; `CookieRejected` falls back to the password as in 010
  (FR-RECON-003).
- On a debounced network change with a connected Tunnel, the Agent sends `Kick` and the Helper
  sends SIGUSR2 to its child (FR-RECON-003).
- On a network change while the policy is `Waiting`, the next attempt happens at once (once per
  change) (FR-RECON-003).
- With no network, the policy makes no attempt and its 10-minute budget clock is paused; when a
  network returns, it attempts at once (FR-RECON-003).
- `Suspended` doesn't count as a failed attempt; a give-up never happens because of time spent
  asleep (FR-RECON-003).
- `Suspend`/`Kick` while not connected → `NotConnected`; with an extra field → `Malformed`;
  before Hello → `OutOfOrder` (FR-RECON-003).
- Signals go only to the Helper's own child handle (as 006 Guard 4) (FR-RECON-003).
- A wake run's give-up with the Helper still `Suspended` shows 010's give-up text and icon, not `Paused for sleep` (FR-RECON-004).

## 8. Edge Cases

- Sleep during `Connecting` → `Suspend` (SIGHUP) ends the attempt; wake → policy attempt 1.
- Wake but the network comes up 20 s later → `NetworkLost` pauses the policy; `NetworkBack` →
  attempt.
- Two network changes within 2 s → one `Kick` (debounce).
- `Kick` while openconnect is already reconnecting internally → harmless (openconnect restarts
  its reconnect).
- Will-sleep reply doesn't come in 10 s → the Agent lets the Mac sleep (logs a warning); on wake
  the state decides.
- A user Disconnect during sleep handling → the user action wins; no resume on wake.
- A wake run that gives up without sending `Connect` (`KeychainLocked`, `KeychainDenied`, `NoPassword`) leaves the Helper `Suspended`; the menu shows the give-up row (`Error: <text> — gave up after 1 attempt`), not `Paused for sleep` (FR-RECON-004).
- Known limits:
  1. If the Agent isn't running at sleep, nothing suspends; openconnect's own timeout handles the
     wake.
  2. Whether the gateway keeps the session through a long sleep is the gateway's choice; a
     rejected cookie costs one attempt (008 Known limit 1).
  3. The Mac may sleep before a slow SIGHUP teardown finishes (macOS gives sleep handlers limited
     time); routes are then restored by openconnect on exit after wake.
  4. Disconnect while the Helper is already `Suspended` (D5): openconnect has ended with SIGHUP, so the gateway session is not logged off; it expires on the gateway; the stored cookie is deleted by the user Disconnect (008). A Disconnect that joins a suspend still in `Stopping{Hup}` sends SIGINT after the SIGHUP; whether real openconnect then logs the session off (it may already be detaching) is not verified — only the fake is tested.
  5. A reconnect `Connect` already written to the socket when will-sleep arrives can start a Tunnel after the `Suspend` was refused (`NotConnected`); the cancel flag stops an attempt only before its socket opens. On wake the policy sees `Connecting`/`Connected` and goes `Idle`.
  6. If the Agent misses `DidWake` (no notification), the policy stays `Suspended` (`Paused for sleep — <name>`) until the user connects, or a `Connecting`/`Connected` state arrives; Profile items stay enabled.
  7. The network monitor watches only `State:/Network/Global/IPv4` and `…/IPv6` and compares `PrimaryInterface` + `Router` (an unparseable or missing `Router` counts as none). Only a primary named `en` + 1 to 3 digits counts (`Physical`); every other name is `Ignored`, so a Mac whose primary is e.g. `bridge0` or a tethering interface not named `en*` gets no `Kick`, `NetworkLost` or `NetworkBack` (the policy then runs on 010's timers). A change that keeps both values equal (a new DHCP address on the same router), an IPv6-only change while IPv4 has a `Physical` primary, and a lost-and-back (`A → none → A`) within one 2 s window are not events.
  8. An attempt already running when the network is lost finishes; its failure counts once.
  9. The Kick rate limit runs on the Helper's monotonic clock (one SIGUSR2 per 2 s per Helper process, not per connection); a Helper restart resets it.
  10. Runs started by a wake have no cancelled-drop marker: `Cancel reconnect` during them stops the run for this Agent process only.
  11. While the Quit alert (`NSAlert runModal`) is open, the main thread's run loop is in modal mode; whether `NSWorkspace` delivers the sleep notification then is not verified.
  12. The `network-monitor` thread and the power observer stop at `Controller::shutdown`; a process killed with SIGKILL leaves nothing to stop (the OS reclaims both).
  13. `Resuming` waits for the Helper's suspend teardown to end (bounded by the Helper's SIGHUP → 5 s → SIGTERM → 5 s → SIGKILL); if no `Suspended` / `Idle` / `Exited` state ever reaches the Agent, the run gives up at the 600 s budget.
  14. The Helper's Tunnel machine treats a `Suspend` (SIGHUP) deadline and a `Disconnect` (SIGINT) deadline alike; a stale SIGHUP deadline at the SIGINT stage would send SIGTERM early. The actor holds one teardown timer and replaces it, so this can't happen today (security review r1 N1).

## 8b. Hostile shapes

- Guard 1, the new commands. Threat model: a peer of the allowed UID using `Suspend`/`Kick` to
  signal arbitrary processes or to change state outside the allowed transitions. Allow-list:
  `Suspend {}` and `Kick {}` with no fields, only in the stated states, signalling only the
  Helper's own child. Refused, each a §13 test: extra fields (`pid`, `signal`), `Kick` during
  `Suspended`/`Idle`, `Suspend` during `Idle`, a reaped child (no signal sent), 100 `Kick`s in a
  second (debounced on the Agent; the Helper rate-limits to one SIGUSR2 per 2 s and replies
  `Refused { error: Busy }` to the rest).
- Guard 2, cookie lifetime. `Suspend` must not delete the cookie; a user Disconnect still must
  (008). Tested both.

## 9. Dependencies

- 010 (Reconnect policy; through it 009, 008, 007, 006).

## 9b. Interactions with merged work

- 006's Helper command set gains `Suspend`/`Kick`; its teardown sequence is reused as the
  fallback; its single-owner and "signals only to own child" tests gain rows.
- 007's state machine gains `Suspended { profile_id, at }`; its transition table test gains rows.
- 010's policy gains wake/network inputs and the budget pause; its delay table is unchanged.
- 008's cookie deletion rule: only user Disconnect, not `Suspend`.
- 009's view model gains the `Paused for sleep` row; 010's `GaveUp` row takes precedence over it.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `system-configuration` crate (`SCDynamicStore` with keys `State:/Network/Global/IPv4` and
  `…/IPv6`) gives change callbacks on a run loop; forward them to tokio through a channel.

## 11. QA Notes

- Connected → close the lid 1 min → open: status shows "Paused for sleep" briefly, then
  reconnects without a password prompt; `netstat -rn` before sleep shows no VPN routes.
- Connected → switch Wi-Fi networks → reconnects within a few seconds.
- Turn Wi-Fi off for 12 minutes, then on → it reconnects (budget paused), not "gave up".

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given a fake openconnect that exits on SIGHUP / ignores it, then `Suspend` → `Hangup` /
      teardown with `Terminated` (injected timers), and the state `Suspended`.
- [ ] Given `Suspend`, then the cookie is still stored; given a user Disconnect, then deleted.
- [ ] Given the fake power source emits will-sleep with a Tunnel connected / idle, then `Suspend`
      sent / nothing.
- [ ] Given did-wake with `Suspended`, then an immediate attempt with the cookie.
- [ ] Given network-changed while Connected, then one `Kick` (two changes within 2 s → one) and
      the fake child got SIGUSR2.
- [ ] Given network-changed while `Waiting`, then an immediate attempt.
- [ ] Given network-lost for 12 min (injected clock) then back, then no give-up and an attempt.
- [ ] Given each Guard 1 shape, then refused as stated; signals only to the own child.
- [ ] Policy rows tested in `ocui-core` without the OS; platform monitors behind trait fakes.
- [ ] UI thread: the will-sleep handler doesn't block the main thread (bounded worker wait).
- [ ] Given a wake run that gives up with `KeychainLocked` / `KeychainDenied` / `NoPassword` and Tunnel `Suspended`, then status `Error: <text> — gave up after 1 attempt` with the give-up icon; given policy `Suspended` and Tunnel `Suspended`, then `Paused for sleep — <name>`.

## 14. Spec Reference Summaries (Pre-fetched)

- §F5: re-check on network change and on wake from sleep; disconnect cleanly before sleep.
- §Architecture: the Agent does network/sleep monitoring (NSWorkspace sleep/wake,
  `system-configuration` network change).
- openconnect signals: SIGINT/SIGTERM log the session off and exit; SIGHUP disconnects and exits
  without logging the session off (the cookie stays valid); SIGUSR2 forces an immediate
  reconnect.
- ADR 0001: every new root capability widens the Helper's fixed command set and gets refusal
  tests.
