---
task: 012
title: [Desktop] Password prompt when none is stored or authentication fails
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [010, 011]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F3, §F5 (give up on auth rejection); app.md _Windows_, _Secrets_; ADR 0002
adr_refs: [0002]
fr_refs: [FR-CRED-003]
security_sensitive: true # credentials: the dialog takes a password and may store it in the Keychain
data_loss: false
estimate: 3
created: 2026-11-25
---

# 012 — [Desktop] Password prompt when none is stored or authentication fails

## 1. Objective

Ask for the password when the app needs one and doesn't have a working one — no stored password,
or the gateway rejected it — so a connect or a failed reconnect can continue without opening
Settings.

## 2. Scope

- A small egui dialog (one instance, on top, about 380×200): title `Connect to <name>`, text
  `Password for <username>` (and `Authentication failed — try again` after a rejection), a masked
  password field (focused), `Remember password` checkbox (prefilled: checked if the Profile has a stored password, by an attribute-only Keychain check on the settings worker, or had Remember on at its last dialog `Connect` in this Agent run), buttons `Connect` (default) and `Cancel`.
- Triggers (closed list):
  1. the user connects a Profile with no stored password (replaces 009's
     `No saved password for <name>` text);
  2. a user-started connect ends `Exited { AuthFailed }`;
  3. the Reconnect policy (010) gives up with reason `AuthFailed` — once per give-up.
- On `Connect`: validated by 004's `Password` rule (inline error for CR/LF/NUL/oversize/empty);
  sends `Connect { Secret::Password }` (009's path). The typed password is held as
  `SecretString` until the outcome:
  - `Connected` and Remember checked → store it (004 `set`); Remember unchecked → nothing stored,
    and an existing stored password is left as is;
  - `Exited { AuthFailed }` → the dialog reopens with the failure text (trigger 2);
  - any other outcome → the password is dropped, nothing is stored and the dialog closes (the menu shows the outcome).
- `Cancel` → nothing sent, the password dropped, the menu shows the previous state.

## 3. Out of Scope

- OTP / TOTP / SSO prompts (P2). Fingerprint dialog (013). Settings window (011).
- Changing the username from the prompt (Settings does that).

## 4c. Technical Requirements — Desktop

- Design reference: the Settings window's egui style (011).
- Menus / windows: the dialog above; `Connect` disabled while the field is empty; Return = Connect and Escape = Cancel whatever control has focus (Space activates the focused control); while a connect is in flight the controls are disabled and the text says `Connecting…`; the window's close button still closes the dialog (the password is dropped, nothing is stored, the connect already sent goes on).
- Platform code: none new (egui from 011, Keychain from 004).
- Threads: render on the main thread; the Keychain `set` on a worker after `Connected`.
- Stored data: Keychain via 004, only after a successful connect with Remember checked.
- Processes and IPC: `Connect` as in 009.
- OS states: Agent quits with the dialog open → dropped, nothing stored; a second trigger while the dialog is open → the open dialog is reused (focused, text updated), never a second one; while the dialog's own connect is in flight, a trigger other than its own AuthFailed is ignored (logged); while the dialog waits for input, a Tunnel state of Connecting, Connected or Disconnecting from another route closes it, nothing sent or stored; closing the dialog during its connect means that connect's AuthFailed does not reopen it.
- Accessibility: AccessKit labels on the field (`Password`), checkbox and buttons; the dialog
  takes keyboard focus when it opens.

## 5. Functional Requirements

- FR-CRED-003 — full: a password prompt dialog appears when none is stored or authentication
  fails.

## 6. Acceptance Criteria

- Each trigger in §2's list opens the dialog with the stated text; nothing else opens it
  (FR-CRED-003).
- `Connect` with a valid password sends exactly one `Connect` with `Secret::Password`; an invalid
  one shows the inline error and sends nothing (FR-CRED-003).
- With Remember checked, the password is stored only after `Connected`; with it unchecked, or on
  any failure, it is never stored (FR-CRED-003).
- `AuthFailed` after a dialog connect reopens the dialog with `Authentication failed — try
again` and an empty field (FR-CRED-003).
- A reconnect give-up for `AuthFailed` opens the dialog exactly once; a later give-up opens it
  once more (FR-CRED-003).
- `Cancel` sends nothing and stores nothing (FR-CRED-003).
- Only one dialog exists at any time (FR-CRED-003).
- The typed password never appears in logs, `Debug`, errors or any frame other than `Connect`
  (`capture_logs()`, fake Helper frames).

## 8. Edge Cases

- Keychain `Locked` when storing after `Connected` → the Tunnel stays up; a menu note `Password not saved: Keychain locked` (`AccessDenied` → `Password not saved: Keychain access denied`; every other error → `Password not saved: Keychain error`).
- The Profile is deleted in Settings while the dialog is open → the dialog closes, nothing sent.
- The dialog open for Profile A while the user connects Profile B from the menu → B's connect is refused while A's dialog is open (every Profile item and `Disconnect` disabled; `Settings…`, `View logs`, `Quit` and `Cancel reconnect` keep their own rules); the dialog says which Profile.
- Password of exactly 1024 bytes → accepted; 1025 → inline error.
- Known limits:
  1. The prompt appears only for the closed list of triggers; an auth failure that openconnect
     reports with a message outside 007's table ends as `Exited { code }` and shows no prompt
     (007 Known limit 2).
  2. A lost update (`Lagged`) that hides `Connecting{p}` leaves a dialog connect in `Connecting`
     (the window's close button still closes it) and gives no trigger 2 for a menu connect.
  3. The Reconnect driver sends its view only when it changes; two give-ups with no other view
     between them (reachable only when a `Lagged` stream hides the `Connecting`/`Connected`
     states between two drops) open the dialog once.
  4. Trigger 3 takes the Profile from the current `Exited{p, AuthFailed}` state; a newer
     state that arrives between that exit and the driver's `GaveUp` message shows no prompt (the
     status line still shows the give-up).
  5. A Settings `Forget` queued before the prompt's `set` does not stop it: the password the user
     just confirmed with Remember checked is stored afterwards.
  6. The Settings window, open on the same Profile, keeps the password status it probed until the
     Profile is selected again.
  7. The typed text passes through egui's transient input events (as 011 Known limit 3); the undo
     history is cleared each frame.
  8. The store step fires on `Connected` of the dialog's Profile while the dialog's own connect is
     in flight, before that connect's outcome comes back; a Tunnel of the same Profile started at
     that moment by another local Helper client (same uid) would store a typed password the
     gateway never checked. It needs a race against the Helper's immediate `AlreadyConnected`
     reply (security review r1 N1; deferred).

## 8b. Hostile shapes

- Guard: the typed password. Threat model: storing a password the user didn't confirm works, or
  leaking it. Refused / checked, each a §13 test: Remember checked + `AuthFailed` → not stored;
  Remember checked + `Exited { code }` → not stored; Remember unchecked + `Connected` → not
  stored; a password with `\n`, `\r`, `\0`, 1025 bytes → inline error, no frame; the dialog
  closed by Agent quit mid-connect → not stored; the password in `Debug` of the dialog state →
  redacted.

## 9. Dependencies

- 010 (Reconnect policy give-up reasons), 011 (egui window plumbing; through them 009, 004).

## 9b. Interactions with merged work

- 009's "no saved password" status text is replaced by trigger 1; its view-model test row changes.
- 010's `GaveUp(AuthFailed)` now also triggers the dialog; 010's tests unchanged.
- 011's egui integration hosts the dialog; its one-loop rule holds.
- 004's `Password` rule and `set` are reused.
- 013 (if merged first): the dialog connect goes through `Controller::connect`
  (`trust_model::route`), so a Profile with no `server_fingerprint` runs `ProbeFingerprint` and the
  trust dialog before the password is read (013 §8, Known limit 7).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Model the dialog as a small state machine (`Hidden | Editing | Connecting | Failed`) next to
  `SettingsState`.

## 11. QA Notes

- Forget the password in Settings, connect from the menu → the dialog; enter a wrong password →
  "Authentication failed — try again"; enter the right one with Remember → connected, and
  Keychain Access shows the item.
- Remember unchecked → connected, no item stored.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given each trigger, then the dialog opens with the right text; given other events
      (`Exited { code }`, `CertMismatch`), then it doesn't.
- [ ] Given Connect with valid / each invalid password, then one frame / inline error and none.
- [ ] Given each (Remember, outcome) pair, then stored only for (checked, `Connected`).
- [ ] Given `AuthFailed` after a dialog connect, then reopened with the failure text and an empty
      field.
- [ ] Given two give-ups, then two openings; given a trigger while open, then still one dialog.
- [ ] Given Cancel, then no frame and no `set`.
- [ ] Given a planted password, then absent from `capture_logs()`, the state's `Debug` and every
      non-`Connect` frame.
- [ ] UI thread: the Keychain `set` runs on a worker (debug check).
- [ ] Accessibility: AccessKit tree has labels for the field, checkbox and buttons; focus starts in
      the field.

## 14. Spec Reference Summaries (Pre-fetched)

- §F3: "Remember password" toggle; "Forget password"; prompt dialog when no password is stored or
  authentication fails.
- §F5: give up on authentication rejection, and notify.
- ADR 0005: windows with egui on the Agent's winit loop (`platform/egui_window.rs` from 011).
- AGENTS.md: the password is stored only in the Keychain; held as SecretString.
