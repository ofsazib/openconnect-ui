---
task: 022
title: [Desktop] Default Profile and connect on launch
type: Story
priority: P2
status: Merged to dev
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [021]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F11, §F15 (default Profile); tech §4 Data; architecture.md _Data_; app.md _Config and data_
adr_refs: []
fr_refs: [FR-AUTO-002, FR-AUTO-004]
security_sensitive: false # an app setting and an automatic connect through existing paths; no guard, secret or outbound call
data_loss: false
estimate: 3
created: 2026-11-25
---

# 022 — [Desktop] Default Profile and connect on launch

## 1. Objective

Give the app one Default Profile — the one it connects on launch when asked to, and the one the
global hotkey (024) toggles — and connect it automatically when the app starts. This settles spec
gap 8.

## 2. Scope

- `ocui-core::settings`: an app settings file `settings.toml` next to `profiles.toml`
  (`~/Library/Application Support/dev.ofsazib.openconnect-ui/`), `schema_version = 1`, fields
  (closed list): `default_profile` (a Profile id, optional), `connect_on_launch` (bool, default
  false). Same rules as 001: `deny_unknown_fields`, atomic write, mode 0600, an unreadable file →
  read-only with an error (never overwritten), a missing file → defaults.
  `connect_on_launch = true` with no `default_profile` is read as off and written `false` on the
  next save; a `default_profile` that matches no Profile is cleared after the next write of
  `profiles.toml` or `settings.toml`.
- Settings (011): each Profile in the list has `Make Default` (in the editor); the Default
  Profile is marked `★`; the General section (021) gains `Connect on launch` (checkbox), enabled
  only when a Default Profile is set, with the text `Connects <name> when the app starts`.
- Menu (009): the Default Profile's item writes its name `★ <name>` in each label form
  (`★ Work`, `Disconnect ★ Work`, `Cancel reconnect ★ Work`).
- Deleting the Default Profile clears `default_profile` and turns `connect_on_launch` off
  (while `settings.toml` is writable; Known limit 6).
- On Agent start (after the first `Subscribe` state):
  - a Tunnel already running (first state Connecting, AwaitingOtp, Connected or Disconnecting)
    or a policy resuming (010/014: the Reconnect policy is Waiting, Attempting, Suspended,
    Resuming or Offline after it took the first state) → do nothing;
  - `connect_on_launch` and a Default Profile → start a normal user connect for it (the same path
    as clicking it: password, 018 code prompt, 020 SSO browser, 013 pin dialog as needed);
  - otherwise → nothing.

## 3. Out of Scope

- The hotkey itself (024). Trusted networks blocking auto-connect (023 adds that check here).
- Connect on wake or on network join (014/023).

## 4c. Technical Requirements — Desktop

- Design reference: 011's Settings window; 009's menu.
- Menus / windows: `★` marker; `Make Default` button (disabled for the current default);
  `Connect on launch` checkbox.
- Platform code: none new.
- Threads: settings file I/O on a worker, like 001.
- Stored data: `settings.toml` (no secrets, no personal data — only an id and a bool).
- Processes and IPC: the launch connect uses 009's connect path.
- OS states: launched at login (021) with no network yet → the connect fails and 010/014 take
  over as for any connect; Helper not running at launch → `Helper not running`, no retry loop of
  its own (009's client retries the socket; the connect is attempted once the Helper answers,
  within 60 s, then dropped).
- Accessibility: the Settings list's `★` has the accessible label `default`; the menu's `★` is
  part of the muda item text (Known limit 3); checkbox and button labelled.

## 5. Functional Requirements

- FR-AUTO-002 — full: connect on launch (for the Default Profile).
- FR-AUTO-004 — default-Profile part: defines the Default Profile the hotkey toggles (gap 8); the
  hotkey is 024.

## 6. Acceptance Criteria

- `settings.toml` with exactly the fields in §2 round-trips; an unknown key, a bad type or an
  unknown `schema_version` → read-only with an error and the file unchanged; a missing file →
  defaults (FR-AUTO-002).
- `Make Default` sets `default_profile`; exactly one Profile shows `★` in Settings and the menu
  (FR-AUTO-004).
- `Connect on launch` is disabled without a Default Profile; deleting the Default Profile clears
  both settings while `settings.toml` is writable (Known limit 6) (FR-AUTO-002).
- With `connect_on_launch` on and no Tunnel running at start, exactly one user connect for the
  Default Profile starts after the first `Subscribe` state; with a Tunnel running or a policy
  resuming, none (FR-AUTO-002).
- A `default_profile` id that matches no Profile → treated as unset (no connect), and the
  setting is cleared on the next save (FR-AUTO-002).
- Helper not answering within 60 s of start → no connect, status `Helper not running`
  (FR-AUTO-002).

## 8. Edge Cases

- `connect_on_launch` on while the Default Profile needs SSO → the browser opens at launch (user
  chose it).
- Two Agent instances (P2 single-instance not built) → both may try; the Helper's single-owner
  rule gives one `AlreadyConnected`.
- Known limits:
  1. A launch connect that needs a prompt shows it right after login; there is no "silent only"
     mode.
  2. The spec says "connect on launch per Profile"; with one Tunnel at a time this is one Default
     Profile.
  3. The menu's ★ has no separate accessible label (muda item text, no platform code); VoiceOver
     reads the glyph's name.
  4. The settings.toml read checks symlink_metadata, then the opened handle; a swap between the
     two is followed once (the user's own 0700 folder); a FIFO swapped in there could block the
     start-up read on the main thread. Writes never follow a link.
  5. A launch connect that needs a prompt shows the same one a click would: 012 password,
     013 trust dialog, 018 code dialog (or 019 auto answer), 020 browser sign-in.
  6. With settings.toml read-only or its write failing, deleting the Default Profile leaves
     settings.toml unchanged; the id is read as unset and cleared at the first save after the
     file is fixed.
  7. Two Agent instances both write settings.toml; each write is a whole-file rename, the last
     one wins.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]. `settings.toml` is validated like 001's file
  (unknown keys refused, size-capped at 64 KiB).

## 9. Dependencies

- 021 (General section in Settings; through it 011, 009, 010 and the connect paths).

## 9b. Interactions with merged work

- 001's store patterns (atomic write, read-only on error) are reused for `settings.toml`.
- 009's menu shows `★`; 011's editor gains `Make Default`; 021's General section gains the
  checkbox.
- 010's resume-on-start rule runs first; this task connects only if it doesn't resume.
- 023 will add "skip on a Trusted network" to the launch rule.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Keep `AppSettings` and `ProfileStore` separate so Profile schema changes (020) don't touch it.

## 11. QA Notes

- Make a Profile default, turn on Connect on launch, quit and relaunch → it connects. With a
  Tunnel kept running across Quit → relaunch doesn't start a second connect.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] `settings.toml` round trip, unknown key, bad type, unknown version, missing file, 64 KiB cap.
- [ ] `Make Default` → one `★`; delete the default → both settings cleared.
- [ ] Start with each (connect_on_launch, default set, Tunnel running, policy resuming) case →
      connect or not as stated (fake Helper, injected start).
- [ ] Dangling `default_profile` → no connect, cleared on save.
- [ ] Helper silent for 60 s (injected time) → no connect.
- [ ] Core settings tested in `ocui-core` with a temp dir; UI thread: file I/O on a worker.

## 14. Spec Reference Summaries (Pre-fetched)

- §F11: launch at login and connect on launch per Profile.
- §F15: global hotkey toggles the default Profile (undefined elsewhere — gap 8, settled here as
  the one Default Profile).
- architecture.md _Data_: app files in Application Support, atomic, no secrets.
