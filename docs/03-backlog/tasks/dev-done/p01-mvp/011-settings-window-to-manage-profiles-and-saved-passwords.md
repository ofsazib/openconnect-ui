---
task: 011
title: [Desktop] Settings window to manage Profiles and saved passwords
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [009]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F1 (Settings…), §F2, §F3; tech §4; architecture.md _Data_; app.md _Menu-bar app_, _Windows_
adr_refs: [0001, 0002, 0004, 0005]
fr_refs: [FR-PROF-001, FR-CRED-002, FR-MENU-002]
security_sensitive: true # credentials: the window takes a password and stores/deletes Keychain items
data_loss: false
estimate: 5
created: 2026-11-25
---

# 011 — [Desktop] Settings window to manage Profiles and saved passwords

## 1. Objective

Give the user one window to add, edit, duplicate and delete Profiles and to manage each
Profile's saved password ("Remember password", "Forget password"), opened from the menu's
"Settings…", built with egui as ADR 0002 decided.

## 2. Scope

- `Settings…` in the menu (009) becomes enabled and opens (or focuses) one Settings window,
  about 640×420, resizable, title `OpenConnect UI Settings`.
- Left pane: Profile list (sorted by name; the active one marked `• connected` (U+2022: egui's bundled font has no U+25CF)), buttons
  `+` (add a new Profile with defaults and select it), `Duplicate`, `Delete`.
- Right pane, the selected Profile's editor: Name, Server, Protocol (drop-down of the closed list,
  default AnyConnect), Username, Auth group (optional), Reconnect timeout (optional, seconds),
  Server fingerprint (read-only text + `Clear` button; set by 013), `Remember password`
  checkbox with a password field (masked), `Forget password` button; `Save` and `Revert`.
- Validation: on Save, through 001's types; each failing field shows its message inline under it
  (from a fixed text table per error kind); nothing is saved while any field fails.
- Password handling:
  - `Remember password` on + a password typed → Save stores it (004 `set`);
  - checkbox turned off → Save deletes the stored password (004 `delete`); the cookie stays;
  - `Forget password` → confirm, then deletes the password and the Session cookie (004/008),
    immediately (no Save needed);
  - the field shows `••••••••` placeholder when a password is stored; the stored value is never
    read into the window.
- Username change on Save → the stored password is moved to the new account (`set` new,
  `delete` old) and the Session cookie is deleted.
- Delete → confirm (`Delete "<name>"? Its saved password is removed too.`), then 001 `delete`
  and 004 `delete_all_for_profile`. Disabled for the active Profile (tooltip `Disconnect
first`).
- Editing the active Profile is allowed; the editor shows `Changes apply on next connect`.
- Closing the window (or switching Profile) with unsaved changes → `Save` / `Discard` /
  `Cancel` prompt.
- After every store change the menu (009) refreshes from the store.
- A store in read-only mode (001: unreadable file) → the window shows the error banner and all
  edit controls disabled.

## 3. Out of Scope

- Password prompt at connect time (012). Fingerprint confirm dialog (013).
- Launch at login, hotkey, Trusted networks, split-tunnel options (P2).
- Import/export of Profiles (P3).

## 4c. Technical Requirements — Desktop

- Design reference: none earlier; macOS System Settings-style two-pane layout.
- Menus / windows: the Settings window above; controls and states: `Duplicate`/`Delete`
  disabled with no selection; `Delete` disabled for the active Profile; `Save`/`Revert`
  disabled with no changes; password field enabled only when `Remember password` is on;
  `Forget password` disabled when nothing is stored; edit controls disabled in read-only mode.
  Confirmation prompts are egui modal dialogs with the default button on Return and Cancel on
  Escape.
- Platform code: none new beyond 004's Keychain adapter; window via `egui` (`egui-winit` + `egui-wgpu`, ADR 0005) integrated
  with the Agent's existing winit event loop (one loop on the main thread; the window is created
  on demand and destroyed on close, so the idle Agent has no window).
- Threads: rendering on the main thread from a `SettingsState` view model; store and Keychain
  calls on a worker; results come back as messages. The password typed is held as
  `SecretString` in the state and dropped after Save or close.
- Stored data: `profiles.toml` through 001; Keychain items through 004/008. Never the password in
  the state's `Debug`, logs or the store.
- Processes and IPC: none new (the menu refresh is in-process).
- OS states: Agent quits with the window open → unsaved changes are discarded without a prompt
  (Quit's own alert covers the Tunnel); store becomes read-only while open → banner, controls
  disabled.
- Accessibility: egui with AccessKit enabled (egui-winit's `accesskit` feature): every control has a
  label, Tab moves through the fields in visual order, Return triggers Save when the form has
  focus, Escape closes dialogs.

## 5. Functional Requirements

- FR-PROF-001 — UI part: add, edit, delete and duplicate Profiles (name, server URL, protocol,
  username, auth group, options) from the Settings window.
- FR-CRED-002 — full: "Remember password" toggle and "Forget password" action per Profile.
- FR-MENU-002 — Settings… part: the menu item opens the Settings window.

## 6. Acceptance Criteria

- `Settings…` is enabled and opens the window; choosing it again focuses the same window (one
  instance) (FR-MENU-002).
- `+` adds a Profile with defaults (name `New Profile`, `New Profile 2`…, protocol AnyConnect) and
  selects it; it is saved only on Save (FR-PROF-001).
- Save with valid fields writes through 001's store and the menu shows the change; with an
  invalid field nothing is written and each failing field shows its message (FR-PROF-001).
- `Duplicate` creates a copy as 001 defines (new id, "copy" name) without copying the stored
  password or cookie (FR-PROF-001).
- `Delete` asks for confirmation; on confirm the Profile, its password and its cookie are removed;
  it is disabled for the active Profile (FR-PROF-001).
- `Remember password` on + password + Save stores it under 004's account; turning it off + Save
  deletes it; the field never shows the stored value (FR-CRED-002).
- `Forget password` (after confirm) deletes the password and the cookie at once (FR-CRED-002).
- A username change on Save moves the password to the new account and deletes the cookie; the old
  account no longer exists (FR-CRED-002).
- Unsaved changes + close or switch → the three-choice prompt; `Discard` drops them, `Cancel`
  keeps the window (FR-PROF-001).
- With a read-only store, all edit controls are disabled and the error banner shows the field
  name from 001's error, not its value (FR-PROF-001).
- The typed password never appears in logs, `Debug` output or errors (`capture_logs()`)
  (FR-CRED-002).
- Store and Keychain calls never run on the main thread (debug check).

## 8. Edge Cases

- 100 Profiles (001's cap) → `+` and `Duplicate` disabled with a tooltip.
- Two Profiles saved with names differing only in case → 001 refuses; the Name field shows
  `Another Profile has this name`.
- Keychain `Locked` / `AccessDenied` on Save → the Profile is saved, the password isn't; a banner
  says so; the checkbox reflects what is actually stored.
- Username change while the Keychain move fails half-way (new set ok, old delete fails) → a
  banner; the next Save retries the delete.
- Profile deleted in the window while selected in the menu's pending connect → the menu refreshes
  first; a stale click finds no Profile and shows nothing.
- Very long names → truncated with an ellipsis in the list, full in the field.
- Known limits:
  1. egui windows look less native than AppKit (ADR 0002).
  2. An external edit of `profiles.toml` while the window is open is overwritten on Save (001
     Known limit 1).
  3. egui keeps transient plaintext copies of typed text (input events, the TextEdit undoer before it is cleared each frame) that are freed without zeroizing; process memory only.
  4. The retry set of failed Keychain deletes lives in the Agent process; after a quit the orphan item stays until the Profile is deleted (`delete_all_for_profile`).
  5. A failed move (`get(old)`/`set(new)`) leaves the password under the old username; it is unused until the username is changed back or the Profile is deleted.
  6. A directory-fsync failure after the rename (001 `AfterRename`) reports `Not saved` though the file was replaced; the Keychain steps are skipped and the next Save repeats them.
  7. Delete is checked against the active Profile when confirmed; a Connect chosen from the menu in the moment before the worker runs can start a Tunnel for a Profile being deleted (the menu then shows 009's `Disconnect` item for the unknown Profile).
  8. Forget or a username change while the Profile's Tunnel is up: a Session cookie the Helper issues later in that connection is stored again by the cookie keeper.
  9. Checked constant: wgpu 30.0.2's native adapter and device futures are ready on first poll (src/backend/wgpu_core.rs returns ready(..)); a wgpu bump must re-check it. If one is not ready, the window does not open (settings_window_failed, reason gpu_not_ready).
  10. A Keychain prompt during a job keeps the form disabled until it returns (frames continue).
  11. Opening the Settings window creates the wgpu device, surface and egui renderer on the main thread (a one-off at open, not per frame); the tray's menu is unresponsive for that moment.
  12. Quit joins the settings-worker thread (queued jobs run first); a job waiting on a Keychain prompt or a stalled profiles.toml write delays the exit until it returns.
  13. A retried StaleItem::Cookie(id) delete removes the Profile's current Session cookie, which may be one the cookie keeper stored after the failure; the next connect then runs full authentication.
  14. Profile names with characters outside egui's bundled fonts (for example CJK) are drawn as boxes in the Settings window (egui's default missing-glyph policy); the menu (AppKit) shows them.
  15. An old username's password whose delete failed and that becomes the saved username again through a Save that stores no password under it (Remember off, no password typed, or a failed set) is kept: the retry drops the entry because the account is live, and the window shows it as stored (Forget password removes it).
  16. A Delete whose `profiles.toml` write lands but whose directory fsync fails (001 `AfterRename`) removes the Profile yet skips `delete_all_for_profile`: its password and Session cookie stay in the Keychain with no retry, and the window shows `Not changed` (Duplicate shows the same wrong banner). Deferred to a follow-up task (code review r2 note, round 1 missed it).

## 8b. Hostile shapes

- Guard 1, form input → store. Everything goes through 001's validated types; the window adds no
  rule of its own. Tested by feeding each 001 §8b refused shape into the form and checking the
  store is unchanged and the field shows an error.
- Guard 2, password field. Threat model: the typed password leaking (logs, `Debug`, crash
  output, an undo buffer) or being stored when the user didn't ask. Refused: Save with
  `Remember password` off never calls `set`; the password field's text lives in a `SecretString`
  wrapper with a redacted `Debug`; 004's `Password` rule refuses CR/LF/NUL/oversize with a field
  error. Each a §13 test.
- Guard 3, delete. Must never remove another Profile's Keychain items: delete uses
  `delete_all_for_profile(<this id>)` only (tested with two Profiles sharing a username).

## 9. Dependencies

- 009 (menu, Agent runtime; through it 001, 004, 008).

## 9b. Interactions with merged work

- 009's menu: `Settings…` enabled; the menu re-reads the store after each change (its view-model
  test gains rows).
- 000.01's winit event loop: egui is added to it, not a second loop; `tray_quit.rs` still passes.
- 001's store errors and 004/008's credential calls are used as they are.
- New crates (`egui`, `egui-winit`, `egui-wgpu`, `wgpu`, `accesskit_winit`; `epaint_default_fonts` under ADR 0004) must pass `make security`; idle RSS (017) is
  measured with the window closed.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- eframe normally owns the event loop; with the tray already on a winit loop, use
  `egui-winit` + `egui_glow` (or eframe's `run_simple_native` in a way that shares the loop) —
  the plan must say which and prove one loop.
- Keep `SettingsState` a plain struct with a reducer so tests drive it without rendering.

## 11. QA Notes

- Add a Profile with your real gateway (an IPv4 server works), remember the password, connect
  from the menu. Edit it while connected → "Changes apply on next connect". Try Delete while
  connected → disabled. Disconnect, delete → the Keychain item is gone (Keychain Access).
- VoiceOver: every field is announced with its label; Tab order follows the layout.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given `SettingsState` and a fake store and credential store, when `+` → fill → Save, then
      the store holds the Profile and the menu refresh message is sent.
- [ ] Given each 001 refused shape typed into its field, then Save writes nothing and that field
      shows its error (table test).
- [ ] Given Duplicate, then a new id and "copy" name, and no credential call.
- [ ] Given Delete confirmed, then store delete and `delete_all_for_profile(id)` only; given the
      active Profile, then Delete is disabled.
- [ ] Given Remember on + password + Save / Remember off + Save / Forget confirmed, then `set` /
      `delete` / `delete_all_for_profile(id)` (the password under any username of the Profile and its Session cookie); and Remember off never calls `set`.
- [ ] Given a username change, then `set(new)`, `delete(old)`, `delete_cookie`.
- [ ] Given unsaved changes + close/switch, then the prompt and each choice's result.
- [ ] Given a read-only store, then every edit control is disabled.
- [ ] Given Keychain `Locked` on Save, then the Profile saved, the banner shown, the checkbox off.
- [ ] Given a planted password typed in, then it is absent from `capture_logs()` and the state's
      `Debug`.
- [ ] UI thread never blocked: store and Keychain fakes that stall 5 s don't stop frames.
- [ ] Accessibility: each control has an AccessKit label (test walks the AccessKit tree).
- [ ] OS states: Agent quit with the window open discards without prompting.

## 14. Spec Reference Summaries (Pre-fetched)

- §F1: menu includes "Settings…".
- §F2: add, edit, delete, duplicate Profiles; TOML in Application Support; no secrets in it.
- §F3: password per Profile in the Keychain (service = bundle id, account = `profile-id:username`);
  "Remember password" toggle; "Forget password" action; prompt when none stored or auth fails.
- architecture.md _Data_: Keychain items removed by "Forget password" or Profile deletion.
- ADR 0002 (superseded by 0005: egui on the Agent's loop, no eframe): windows rendered from the Agent's state value; revisit if native
  accessibility or look is needed.
