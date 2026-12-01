---
task: 009
title: [Desktop] Tray menu with Connection state, per-Profile connect and reattach
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [003, 008]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F1, §F4, §F8 (View logs), §Non-functional (Reliability, Performance); tech §7; app.md _Menu-bar app_, _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [FR-MENU-001, FR-MENU-002, FR-CONN-001, NFR-REL-001, FR-LOG-001]
security_sensitive: true # credentials: the Agent reads the Keychain password and sends it to the Helper
data_loss: false
estimate: 5
created: 2026-11-25
---

# 009 — [Desktop] Tray menu with Connection state, per-Profile connect and reattach

## 1. Objective

Make the app usable from the menu bar: the icon shows the Connection state, the menu lists the
Profiles to connect or disconnect, shows a status line, opens the logs and quits safely; a
restarted Agent finds a Tunnel that is still running.

## 2. Scope

- Agent `runtime/helper_client`: a long-lived Helper client (IPC v2) — one `Subscribe` stream
  plus short command connections; reconnects to the Helper with backoff (1 s → 30 s) when the
  socket is missing or closes, and resubscribes (the first event is the current state).
- `ocui-core::ui_model`: a pure view model from (Profiles, Tunnel state, last error) → menu
  spec and icon kind, tested without the OS.
- Menu (flat): a disabled status line, a separator, one item per Profile (sorted by name), a
  separator, `Settings…` (disabled until 011), `View logs`, `Quit`.
  - Status line: `Disconnected` / `Connecting to <name>…` / `<name> · <ip> · up 1h 23m` /
    `Disconnecting…` / `Error: <reason text>` (from 007's `Exited` reason) /
    `Helper not running` (socket unreachable).
  - Reason texts (closed, by `ExitReason` kind, never from event strings): `AuthFailed` → `authentication failed`; `CertUntrusted` → `server certificate not trusted`; `CertMismatch` → `server fingerprint mismatch`; `CookieRejected` → `session cookie rejected`; `Exited` → `openconnect exited`. Notices (closed): Keychain `Other` / `InvalidInput` / `InvalidCookie` → `Keychain error`; `Refused{OpenconnectUnavailable}` → `Error: openconnect unavailable`; `Refused{SpawnFailed}` → `Error: openconnect could not start`. Unknown Profile id: `Connecting (unknown Profile)…` / `Connected (unknown Profile)` (no IP, no uptime), plus an enabled `Disconnect` item after the Profile items while the active id matches no Profile.
  - Profile item: label = name; click while idle → connect; the active one shows a checkmark and
    the label `Disconnect <name>`; other Profiles are disabled while one is connecting,
    connected or disconnecting.
- Icon: five template icons drawn in code (22 px): disconnected (outline ring), connecting
  (ring alternating with a dot ring every 500 ms, only while Connecting), connected (filled
  ring), reconnecting (dashed ring; driven by 010), error (ring with a slash). `Helper not running` uses the error icon; `Disconnecting…` uses the disconnected icon (static).
- Connect: read the password with 004 on a worker; none stored → status `No saved password for
<name>` (012 adds the prompt); else `Connect { profile, secret: Password }`. Disconnect →
  `Disconnect {}` and 008's `KeeperMsg::UserDisconnect` (the keeper deletes the cookie). Every user
  Connect first sends `KeeperMsg::UserConnect`; the subscription reader forwards `keeper_msg(&reply)`
  to 008's keeper.
- `View logs`: opens 003's `agent_log_dir()` in Finder (`NSWorkspace open`).
- `Quit`: with no Tunnel → quit. With a Tunnel (connecting/connected) → a modal alert:
  `Disconnect and Quit` (default), `Quit and Keep VPN Running`, `Cancel`.
- Reattach: on start, `Subscribe`; a `Running`/`Connected` state shows that Profile as active
  (matched by profile id; an unknown id shows `Connected (unknown Profile)`). The tray item appears on the first Helper answer (first `StateChanged` or first failed attempt), or 5 s after start if neither has come, then showing status `Starting…` with every Profile item disabled and `View logs` and `Quit` enabled (Quit exits 0).
- Uptime in the status line refreshes once a minute (and when the state changes).

## 3. Out of Scope

- Settings window (011), password prompt (012), fingerprint dialog (013), notifications (015).
- Automatic reconnect (010): this task shows `Exited` as an error and does nothing more.
- Keyboard shortcuts, launch at login, hotkey (P2).

## 4c. Technical Requirements — Desktop

- Design reference: the skeleton's tray (000.01) — template icon, `muda` menu.
- Menus / windows: as in §2; items rebuilt from the view model on every state change. States:
  Profile items enabled only when idle (or the active one); `Settings…` disabled; `View logs`
  and `Quit` always enabled. The Quit alert is an `NSAlert` with the three buttons above
  (Escape = Cancel, Return = default).
- Platform code: `NSWorkspace` (open folder), `NSAlert` (Quit) in the Agent's `platform/`; tray
  and menu via `tray-icon`/`muda` on the main thread.
- Threads: the main thread runs the winit/AppKit loop and only renders; the Helper client and
  Keychain reads run on the tokio runtime / a worker; results reach the main thread through an
  event-loop proxy message. The uptime refresh is a 60 s timer; the connecting animation timer
  runs only while Connecting.
- Stored data: none new. The password is read just in time, held as `SecretString`, dropped
  after the `Connect` frame is written.
- Processes and IPC: IPC v2 `Subscribe` (its first event is the current state), `Connect`, `Disconnect` (006/007/008).
- OS states: Helper not running (the socket is missing or refuses the connection; the connection
  closes or fails with an I/O error; a malformed or unexpected frame other than `Error{Lagged}` /
  `Error{TooManySubscribers}`; or no first event within 5 s) → status `Helper not running`,
  Profile items disabled, client retries; Helper restarts → resubscribe; Agent restart with a Tunnel up → reattach; a second
  Agent instance → out of scope (P2 single-instance, 000.01 Known limit 9).
- Accessibility: menu items have text labels (screen readers read them); the status line is a
  real (disabled) menu item, so it's readable; the alert buttons are keyboard reachable.

## 5. Functional Requirements

- FR-MENU-001 — full (icon): the menu-bar icon reflects disconnected, connecting, connected,
  reconnecting (state provided by 010) and error.
- FR-MENU-002 — full except Settings… (011): connect/disconnect per Profile, status line
  (Profile, assigned IP, uptime), "Settings…" (present, disabled), "View logs", "Quit".
- FR-CONN-001 — Agent part: connect and disconnect from the menu through the Helper.
- NFR-REL-001 — Agent part: a restarted Agent reattaches to a running Tunnel.
- FR-LOG-001 — "View logs" part: the menu item opens the log folder.

## 6. Acceptance Criteria

- The view model maps each Tunnel state to exactly one icon kind and status line as in §2
  (table test over every state) (FR-MENU-001).
- The menu lists every Profile by name, sorted; while idle all are enabled; while one is
  connecting/connected/disconnecting only that one is enabled and shows the checkmark and
  `Disconnect <name>` (FR-MENU-002).
- Clicking an idle Profile with a stored password sends exactly one `Connect` with that Profile
  and `Secret::Password`; with no stored password, sends nothing and shows
  `No saved password for <name>` (FR-CONN-001).
- Clicking the active Profile sends `Disconnect` and 008's `KeeperMsg::UserDisconnect` (the stored cookie is deleted)
  (FR-CONN-001).
- The status line shows the Profile name, the assigned IP from `Connected`, and the uptime in
  `up Xh Ym` (or `up Xm`) form, refreshed at most once a minute (FR-MENU-002).
- `View logs` opens 003's log directory (FR-LOG-001).
- `Quit` with no Tunnel exits 0; with a Tunnel the alert appears; `Disconnect and Quit` sends
  `Disconnect` (and 008's `KeeperMsg::UserDisconnect`), waits for `Idle` or `Exited` (up to 20 s) and exits 0; `Quit and Keep VPN Running` exits 0
  with the Tunnel up; `Cancel` keeps running (FR-MENU-002, NFR-REL-001).
- Starting the Agent while the Helper reports `Connected` shows that Profile as active with the
  right IP within one event (NFR-REL-001).
- Helper unreachable → `Helper not running`, Profile items disabled, and the client retries with
  backoff up to 30 s (FR-MENU-002).
- The main thread never calls the Keychain or the socket (debug check that panics in tests)
  (FR-CONN-001).
- No password, username or server URL appears in logs from these paths (`capture_logs()`).

## 8. Edge Cases

- Zero Profiles → status line, a disabled `No Profiles — open Settings…` item, View logs, Quit.
- `profiles.toml` missing → zero Profiles (`No Profiles — open Settings…`); a file that fails to load, or a Profile directory that can't be opened → zero Profiles and a disabled `Profiles could not be read` item in its place.
- A Profile deleted (011) while it is the active Tunnel → shown as `Connected (unknown Profile)`;
  Disconnect still works.
- `Connect` reply `AlreadyConnected` (another client connected first) → the state from the
  stream wins; no error shown.
- `Exited { AuthFailed }` → status `Error: authentication failed`; 012 later adds the prompt.
- Keychain `Locked` / `AccessDenied` → status `Keychain locked` / `Keychain access denied`.
- Disconnect and Quit where `Idle` never arrives within 20 s → quits anyway, with a warning log.
- Clock change while connected → uptime uses a monotonic clock from the `Connected` event.
- Known limits:
  1. Two Agent instances would both show the menu (single-instance is P2).
  2. Until 010, an unexpected exit is shown as an error and not retried.
  3. Until 012, a missing or wrong password can't be entered from the menu.
  4. The `Reconnecting` icon is drawn and tested, but no input in 009 produces it; 010 adds it.
  5. The Agent does not check the Helper's identity (peer uid or code signature); release builds use only the production socket in the root-owned `0755` directory, and Guard 1 bounds what any peer can make the menu show.
  6. `HANDSHAKE_DEADLINE` (5 s) and `COMMAND_DEADLINE` (30 s) are chosen constants, not measured against a real gateway; a `Connect` whose Helper-side start takes longer reports `Failed` while the stream still shows the real state.
  7. A structural menu change (enablement, labels) while the menu is open replaces the `NSMenu`; what AppKit does with an open menu then is not verified (status-only changes use `set_text`).
  8. Profiles are read once at start; edits by another process are not seen until 011 calls `set_profiles`.
  9. While the Quit alert is open (modal), Helper events queue and are applied after it closes.
  10. After a subscription's first event, reads have no deadline: a Helper that keeps the socket open and sends nothing more leaves the menu showing its last state (010 adds a liveness check).
  11. While the Helper already serves 4 subscribers, the Agent gets `TooManySubscribers`, keeps retrying with backoff and shows its last state (or `Starting…`), not `Helper not running`.
  12. Whatever listens on the socket can send `CookieIssued` before the first `StateChanged`; the Agent forwards it to 008's keeper, which decides whether to store it. Integrity only, not secrecy; release builds use only the root-owned production socket (see limit 5).
  13. During the 20 s `Disconnect and Quit` wait, `Quit` and `View logs` still look enabled but their clicks are ignored until the wait ends.
  14. If a lost stream update (`Lagged`) hides every fresh state of a click, the Profile items stay disabled until the next fresh state, or until the Helper is back after `Helper not running`; `Quit` stays enabled. For a Connect the Helper accepted, the fresh states are `Connecting`/`Connected` of its Profile. For a Disconnect whose command returned, they are `Idle` and `Exited` of its Tunnel.
  15. A Connect click whose command fails after its frame was written (no reply within `COMMAND_DEADLINE`, or the connection closed without one) ends at once with `Failed`. If the Helper did start the Tunnel and the stream has not yet shown `Connecting`, a second click sends a second `Connect`. The Helper refuses it with `AlreadyConnected`. (Limit 6 names the timeout.)
  16. The controller's "no task spawned" branch (no runtime; a `Connect` for an id not in its Profiles) applies the click's own result itself: `Failed` for a Connect, and `DisconnectDone` for a Disconnect, which then waits for `Idle`/`Exited` as limit 14 says. In 009 that branch is not reachable from a test, because the model and the controller take their Profiles from the same list and the runtime lives until `shutdown`. It becomes reachable when 011 adds `set_profiles`, and 011 tests it.

## 8b. Hostile shapes

- Guard 1, Helper events into the UI. Threat model: a Helper event (or a process impersonating
  the Helper at the socket path) driving the menu into a wrong state or injecting text. Allow-
  list: the typed state enum from 007; reason texts come from a fixed table keyed by the reason
  kind, never from event strings. Refused, each a §13 test: an unknown event variant (decode
  error → client reconnects), a `Connected` for an unknown profile id (shown as unknown, not
  matched by name), an IP string in a field (typed `IpAddr` only).
- Guard 2, the password path. Threat model: the password leaking from the Keychain read to logs,
  errors, or a frame other than `Connect`. Tested with a planted password through
  `capture_logs()` and a fake Helper recording frames.
- Guard 3, connect fan-out. Rapid double-click on a Profile → one `Connect`. The Profile items disable on the first click and re-enable only on that click's own result. `AlreadyConnected`, a notice or `Failed` re-enables them at once. The Helper's `Connecting` reply re-enables them only together with a `Connecting` or `Connected` state of that Profile. A Disconnect's reply re-enables them only together with an `Idle` or `Exited` state of its Tunnel. Neither of those states can be the state the click started from. After the reply, `Helper not running` also ends the click; the items then follow the state the Helper reports when it is back. A re-sent or stale state, a resubscription's first state, another Profile's state, or `Helper not running` before the reply leaves them disabled (limits 14–15).

## 9. Dependencies

- 003 (log dir), 008 (cookie deletion on Disconnect; through it 004, 007, 006, 005, 001).

## 9b. Interactions with merged work

- 000.01's tray (`ui/tray.rs`, `ui/state.rs`, `ui/icon.rs`) and its Quit path / `tray_quit.rs`
  test: extended, not replaced; `--self-test-quit` still exercises Quit (no Tunnel → exit 0).
- 000.01's `helper_client` and `--ping-helper`: the new client reuses its frame code; ping still
  works.
- 001's `ProfileStore` read on start and on change (011 notifies).
- 006/007/008 IPC messages; 008's keeper: `UserDisconnect` on Disconnect, `UserConnect` on Connect, `keeper_msg` for replies.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Keep the menu a pure function of the view model; rebuild the `muda` menu on change (menus are
  small).

## 11. QA Notes

- With 002 + 005 installed and a real gateway: connect from the menu, see the icon go connecting
  → connected and the status line with your IP; disconnect; quit with the VPN up and test each
  alert button; quit-and-keep then relaunch → the menu shows it connected.
- Stop the Helper (`sudo launchctl bootout …`) → `Helper not running`; start it → recovers.
- VoiceOver reads the status line and each Profile item.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given each Tunnel state, then the view model gives the stated icon kind, status line and
      item enablement (table test in `ocui-core`).
- [ ] Given 0, 1 and 3 Profiles in each state, then the menu spec matches (labels, order,
      checkmark, enabled flags).
- [ ] Given a fake Helper and a fake credential store, when an idle Profile is clicked, then one
      `Connect` frame with the password; with no password, no frame and the status text.
- [ ] Given a double click, then one `Connect`.
- [ ] Given the active Profile is clicked, then `Disconnect` and the cookie is deleted.
- [ ] Given `Connected` at t0, then the status shows `up 0m`, `up 59m`, `up 1h 0m` at the right
      ticks (injected clock) and no refresh fires more than once a minute.
- [ ] Given the fake Helper is `Connected` before the Agent starts, then the first rendered state
      is active with the IP.
- [ ] Given no socket, then `Helper not running` and retries at 1, 2, 4… ≤ 30 s (injected time).
- [ ] Given each Quit case, then exit code and frames as stated (alert answered by the test
      through the platform trait's fake).
- [ ] Given each Guard 1 event, then the stated handling.
- [ ] Given a planted password / username / server, then none appears in `capture_logs()`.
- [ ] UI thread never blocked: Keychain and socket fakes that stall 5 s don't delay rendering
      (debug main-thread check).
- [ ] Each 4c OS state: Helper down/up, Agent restart (reattach) covered above.
- [ ] Given a user Disconnect then a user Connect, then the keeper got `UserDisconnect` then
      `UserConnect` and the next `CookieIssued` is stored.

## 14. Spec Reference Summaries (Pre-fetched)

- §F1: icon reflects disconnected / connecting / connected / reconnecting / error; menu:
  connect/disconnect per Profile, status line (Profile, assigned IP, uptime), "Settings…",
  "View logs", "Quit".
- §F4: connect / disconnect via the Helper with clean teardown.
- §F8: "View logs" opens the log.
- §Non-functional: Helper survives Agent crashes; Agent reattaches to a running session on
  restart; idle Agent < 30 MB RSS, ~0 % CPU.
- app.md _Menu-bar app_: no Dock icon; UI on the main thread; slow work on workers.
