---
task: 015
title: [Desktop] Notifications for connected, connection lost, reconnected and failed
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [014]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F7, §F5 (give up … and notify), §Architecture (Agent: notifications; objc2 UserNotifications); app.md _Platform code_
adr_refs: [0001]
fr_refs: [FR-NOTIF-001, FR-RECON-004]
security_sensitive: false # no guard, secret or outbound call; notification text comes from a fixed table with ids/names only
data_loss: false
estimate: 3
created: 2026-11-25
---

# 015 — [Desktop] Notifications for connected, connection lost, reconnected and failed

## 1. Objective

Tell the user when the VPN's state changes in a way they didn't cause, or when something they
started finishes — once per episode, never once per retry — using macOS notifications.

## 2. Scope

- `ocui-core::notify`: a pure rule from (previous state, new state, policy state, who caused it)
  → `Option<Notice>`, with a fixed text table:
  - `Connected` after a user-started connect → `Connected to <name>` (`<ip>` in the body);
  - an unexpected drop (policy starts) → `Connection to <name> lost — reconnecting`;
  - the policy reaches `Connected` again (after a drop, or after a wake from sleep, which posts no notice of its own) → `Reconnected to <name>` (the new `<ip>` in the body);
  - the policy gives up, or a user connect fails (its Tunnel ends before `Connected`, or the Connect is refused before a Tunnel starts, see §8) → `Couldn't connect to <name>: <reason text>`
    (reason from the same table as 009's status line);
  - nothing for: a user Disconnect, `Paused for sleep` (014), each retry attempt, `Connecting`.
- Each notice uses the thread id `<profile-id>`, and the new one replaces the previous one for that
  Profile (`UNNotificationRequest` with the same identifier).
- Agent `platform/notifications`: `UNUserNotificationCenter` — request authorization (alert,
  sound) on the first notice; post; if denied or unavailable, log once at info and post nothing
  more.
- Clicking a notice activates the Agent (macOS's default action; no notification delegate); the menu does not open by itself (Known limit 3).
- `OtpRequested` (task 018) while the app isn't in front → notice `Code needed for <name>`.

## 3. Out of Scope

- Notification settings in the app (on/off per kind) — P2.
- Sounds beyond the default; actions/buttons inside notifications.

## 4c. Technical Requirements — Desktop

- Design reference: macOS standard banners.
- Menus / windows: none new.
- Platform code: `UNUserNotificationCenter` via objc2 in `platform/notifications`, behind a
  `Notifier` trait (fake in tests).
- Threads: the rule runs in the runtime; a user Connect refused before a Tunnel starts is classified on the main thread, where its outcome arrives (§8); posting goes through the main thread proxy as the API
  requires; authorization is asynchronous and never blocks.
- Stored data: none (macOS keeps the permission).
- Processes and IPC: none new.
- OS states: permission denied → silent (one info log); Focus/Do Not Disturb → macOS decides;
  the Agent run without a bundle (`cargo run`) → `UNUserNotificationCenter` unavailable → silent
  (Known limit 1).
- Accessibility: macOS notifications are read by VoiceOver; text is plain.

## 5. Functional Requirements

- FR-NOTIF-001 — full: notifications for connected, disconnected (unexpected), reconnecting
  (folded into the drop notice) and failed (with reason).
- FR-RECON-004 — notify part: giving up notifies with the reason.

## 6. Acceptance Criteria

- The rule yields exactly the notices in §2's table for each listed case, and none for the "nothing
  for" list (table test over (prev, new, policy, cause)) (FR-NOTIF-001).
- A bad-network episode (drop, 5 failed attempts, recovery) yields exactly two notices: lost and
  reconnected (FR-NOTIF-001).
- A give-up yields one `Couldn't connect` notice with the reason text from the fixed table
  (FR-RECON-004).
- Each notice uses the Profile id as its identifier, so a newer one replaces the older one
  (FR-NOTIF-001).
- Authorization is requested once; when denied, no further post is attempted and one info log is
  written (FR-NOTIF-001).
- Notice text contains the Profile name and, for Connected, the assigned IP; never the username,
  server URL, password, cookie or pin (FR-NOTIF-001).

## 8. Edge Cases

- A user connect that fails before `Connected` (its Tunnel ends with an exit reason, or the Connect is refused before a Tunnel starts: Keychain locked, Keychain access denied, Keychain error, openconnect unavailable, openconnect could not start, Helper not running) → one `Couldn't connect` notice (no "lost"); `NoPassword` (the password prompt opens) and `AlreadyConnected` post none.
- Give-up for `AuthFailed` (012 also opens the prompt) → the notice still posts once.
- Reconnected to a different IP → body shows the new IP.
- Profile deleted while a notice is shown → the old notice stays; nothing breaks.
- Known limits:
  1. macOS notifications need the bundled app (`make bundle`); `cargo run` / `make dev` builds
     post nothing (no bundle id → one info line).
  2. Notices are only posted while the Agent runs.
  3. Clicking a notice activates the Agent (macOS's default action) but does not open the menu:
     that needs a notification delegate. Revisit when QA asks for the menu to open.
  4. While the Agent is the active app (Settings or password prompt window focused), macOS puts a
     notice in Notification Center without a banner (no delegate). Same trigger.
  5. Notifications turned off in System Settings while the Agent runs: macOS refuses each post;
     each refusal logs one `notice_post_failed` info line.
  6. A user Connect that ends `NoPassword` (the prompt opens) or `AlreadyConnected` posts no
     notice; nor does a Connect the Agent could not start (while quitting, or for a Profile no
     longer in its list).
  7. A lost update (`Lagged`) that hides the user's `Connecting` state loses that connect's
     `Connected` / `Couldn't connect` notice.
  8. While the permission question is open only the latest notice is kept.
  9. A Profile no longer in the Profile list when its notice is due posts nothing.
  10. The notification post and authorization paths need the bundled app, so no automated test
      runs them; QA (§11) covers them.
  11. A network change with a live Tunnel (the Kick) posts nothing, even when openconnect comes
      back with a new IP: the Tunnel never leaves `Connected` and no reconnect run starts.
  12. A user Connect that fails for a Helper reason (not reachable, connection closed, timeout,
      unexpected reply, an encode error, the connect task ended) shows `Helper not running` for
      each of them.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]. Text comes from a fixed table filled with the
  Profile name, an `IpAddr` and a reason kind; no event string reaches a notice.

## 9. Dependencies

- 014 (sleep pause excluded from notices; through it 010's policy episodes and 009's states).

## 9b. Interactions with merged work

- 009's reason-text table is shared (one source for menu and notices).
- 010's policy states and 014's `Suspended` are inputs to the rule; their tests unchanged.
- 012's prompt and 015's notice both react to `GaveUp(AuthFailed)` independently.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `objc2-user-notifications` provides the bindings.

## 11. QA Notes

- With the bundled app: connect → "Connected to Work" with your IP; kill openconnect → "Connection
  to Work lost — reconnecting" then "Reconnected to Work"; only one banner per Profile in
  Notification Center.
- Deny notifications in System Settings → no banners, the app keeps working.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given each (prev, new, policy, cause) row, then the expected notice or none (table test in
      `ocui-core`).
- [ ] Given a scripted episode (drop, 5 fails, recover), then exactly two notices.
- [ ] Given a give-up per reason kind, then one notice with that reason's text.
- [ ] Given two notices for one Profile, then the same identifier (replace).
- [ ] Given authorization denied (fake), then one info log and no further posts.
- [ ] Given a planted username, server, cookie and pin in the state, then none appears in any
      notice text.
- [ ] UI thread: posting through the proxy; authorization async (fake never blocks the loop).

## 14. Spec Reference Summaries (Pre-fetched)

- §F7: notifications for connected, disconnected, reconnecting, failed (with reason).
- §F5: give up after N failures or on auth rejection, and notify.
- §Architecture: the Agent owns notifications (objc2 UserNotifications).
