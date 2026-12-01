---
task: 021
title: [Desktop] Open at login from Settings
type: Story
priority: P2
status: Merged to dev
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [011]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F11; app.md _Platform code_, _Packaging and release_
adr_refs: [0005, 0006]
fr_refs: [FR-AUTO-001]
security_sensitive: false # registers the user's own app as a login item through the OS API; no guard, secret or outbound call
data_loss: false
estimate: 2
created: 2026-11-25
---

# 021 — [Desktop] Open at login from Settings

## 1. Objective

Let the user have the app start when they log in, with one checkbox in Settings that always shows
what macOS actually has registered.

## 2. Scope

- Settings (011) gains a `General` section above the Profile list with `Open at login`
  (checkbox, off by default).
- Agent `platform/login_item`: `SMAppService.mainApp` — `register()` on check,
  `unregister()` on uncheck, `status` read on window open and after every change.
- Status shown under the checkbox (closed list from `SMAppService.Status`):
  `enabled` → checked; `notRegistered` → unchecked; `requiresApproval` → checked-pending with
  `Needs approval in System Settings > Login Items` (`>`: the bundled egui font has no `→` glyph) and an `Open Login Items…` button
  (`SMAppService.openSystemSettingsLoginItems()`); `notFound` → disabled with `Available in the
installed app only` (dev runs).
- A register/unregister error shows inline; the checkbox reverts to the read-back status.

## 3. Out of Scope

- Connect on launch (022). Running the Helper at boot (002 already does).
- A setting file for this: macOS holds the state; nothing is stored by the app.

## 4c. Technical Requirements — Desktop

- Design reference: 011's Settings window.
- Menus / windows: the `General` section and its checkbox, status text and button.
- Platform code: `SMAppService` (ServiceManagement, macOS 13+) via objc2, behind a `LoginItem`
  trait (fake in tests).
- Threads: register/unregister/status calls on a worker; the result comes back as a message.
- Stored data: none (macOS keeps the login item).
- Processes and IPC: none.
- OS states: user removes the item in System Settings while the app runs → the next window open
  shows unchecked; launched at login → the app starts with no window (menu bar only).
- Accessibility: checkbox labelled `Open at login`; status text readable; button reachable by Tab.

## 5. Functional Requirements

- FR-AUTO-001 — full: launch at login via `SMAppService.mainApp`.

## 6. Acceptance Criteria

- Checking `Open at login` calls `register()`; unchecking calls `unregister()`; after each call
  the checkbox shows the status read back from macOS, not the click (FR-AUTO-001).
- Each `SMAppService.Status` value maps to exactly the UI in §2 (table test over the fake)
  (FR-AUTO-001).
- `requiresApproval` shows the note and a button that opens Login Items (FR-AUTO-001).
- `notFound` (unbundled dev run) disables the checkbox with the note (FR-AUTO-001).
- A `register()` error shows inline and the checkbox reverts (FR-AUTO-001).
- Launched at login, the app shows only the menu-bar item (no window) (FR-AUTO-001).

## 8. Edge Cases

- The item removed in System Settings → unchecked on next open.
- Toggled quickly twice → calls serialized; the final status wins.
- Known limits:
  1. Works only from the installed, bundled app (`make bundle`, moved to /Applications); an
     unsigned dev bundle may land in `requiresApproval` until P3 signing.
  2. The status is read on window open and after each call only: approval granted in System
     Settings while the window stays open shows `Needs approval…` until the window is reopened.
  3. A toggle queued while a call runs is dropped when the window closes before that call ends;
     the next open shows the read-back.
  4. `NSError`s are mapped by code alone (the domain is not checked): codes 12 on register and 6 on
     unregister count as done whatever their domain; the read-back status still decides the
     checkbox.
  5. Automated tests never call the real `register()` / `unregister()` (they would change the
     developer's login items); the platform test only reads `status`. Real toggling: QA §11.
  6. Quit with a login-item call queued waits for it in `shutdown` (main thread, at exit).
  7. A raw status outside 0..=3 disables the checkbox with its code.
  8. G6 covers module declarations: an `#[allow(unsafe_code)]` item written directly in the body
     of `crates/agent/src/lib.rs` or `platform/mod.rs` (agent level `deny`) would compile; both
     files hold only re-exports and small safe functions today. A new agent `tests/*.rs` root gets
     `deny`, not `forbid`, unless it adds the attribute.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- 011 (Settings window).

## 9b. Interactions with merged work

- 011's `SettingsState` gains the General section; its tests gain rows.
- 017's universal bundle is the build users install.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `objc2-service-management` provides `SMAppService`.

## 11. QA Notes

- Install the bundle in /Applications, check `Open at login`, log out and in → the menu-bar icon
  appears; uncheck → it doesn't next time. Remove it in System Settings → Settings shows unchecked.

## 12. Story Points / Estimate

- 2

## 13. Testing Requirements

### Desktop

- [ ] Given each fake status, then the checkbox, note and button as stated.
- [ ] Given check/uncheck, then register/unregister called and the read-back status shown.
- [ ] Given a register error, then inline error and revert.
- [ ] Given two quick toggles, then calls serialized.
- [ ] UI thread: calls on a worker (debug check). Accessibility: labels and Tab order.

## 14. Spec Reference Summaries (Pre-fetched)

- §F11: launch at login (`SMAppService.mainApp`) and connect on launch per Profile (022).
