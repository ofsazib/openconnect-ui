---
task: 042
title: "[Desktop] Restyle the Settings window with a sidebar and system theme"
type: Story
priority: P3
status: Merged to dev
epic: UI refresh
parent:
depends_on: [037]
spec_refs: [
    docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md,
    docs/01-technical-specs/07-coding-standards/app.md,
  ] # spec A3, §F1; app.md egui windows and platform module
adr_refs: []
fr_refs: [NFR-UX-001] # Settings part; the menu part is task 043
security_sensitive: false # UI over existing secret fields; SecretText stays the only input for secrets, no guard, secret store or IPC change
data_loss: false
estimate: 5
created: 2026-12-01
---

# 042 — [Desktop] Restyle the Settings window with a sidebar and system theme

## 1. Objective

Give the Settings window a modern macOS look — sidebar navigation, grouped inset rows, toggles and
a light/dark theme that follows the system live — without changing what it does. The theme module
built here is reused by the menu-bar popover (task 043).

## 2. Scope

- A shared theme module: colors per appearance, corner radius, spacing, a toggle-switch widget and
  an icon font.
- Sidebar navigation (Profiles, Trusted, History, General) in place of the top tabs.
- Grouped inset rows; booleans as toggle switches.
- A Profile header (name, server, protocol).
- A saved password or TOTP secret shown as "In Keychain" with a Change button that reveals the
  existing empty SecretText field.
- Empty state for no Profiles: "Add a Profile to get started" and a + button.

## 3. Out of Scope

- The menu-bar menu / popover (task 043).
- Any new setting, including a theme override (System / Light / Dark).
- Wording changes beyond the section names; vibrancy or translucent materials.

## 4c. Technical Requirements — Desktop

- Design reference: the mockup in the 2026-12-01 session (sidebar like macOS System Settings).
- Menus / windows: Settings window only; sidebar items Profiles, Trusted, History, General; the
  existing sheets (Clear History confirm, Import) keep their behavior.
- Platform code: the system appearance is read in the platform module (e.g.
  `NSApp.effectiveAppearance`) and its changes arrive as a message; core gets an
  `Appearance { Light, Dark }` value. Non-binding: the implementer may choose another shape that
  meets the ACs.
- Threads: all on the UI thread; the theme is applied from the last appearance received.
- Stored data: none new.
- Processes and IPC: none.
- OS states: macOS appearance change while the window is open (and while a sheet is open).
- Accessibility: every sidebar item and toggle reachable by keyboard (Tab, arrows); existing
  AccessKit labels unchanged; toggles expose their on/off state.

## 5. Functional Requirements

- NFR-UX-001 — Settings part: the Settings window uses the sidebar, grouped rows, toggles and a
  theme that follows the macOS appearance live, keeping every control and label.

## 6. Acceptance Criteria

- The sidebar lists exactly Profiles, Trusted, History, General; selecting one shows that section (NFR-UX-001).
- Every control present today (fields, Clear History, Import…, Add/Remove Profile, Add/Remove
  Trusted network, Copy for the CLI tool, Open Login Items, Open Privacy) is still present and works; the existing settings tests pass, with only the setup and expected-value changes listed in the plan's D6 table (section navigation, the In Keychain row, the new window size, the empty state with no Profile, the theme installed in the view-test harness) (NFR-UX-001).
- Booleans render as toggle switches with their current labels.
- A saved password or TOTP secret shows "In Keychain" and never a masked value of its length;
  Change reveals an empty SecretText field; Cancel returns to "In Keychain".
- The theme follows the macOS appearance; a change applies within one frame without a restart.
- Today's AccessKit labels are unchanged (the a11y tests pass).
- No new `unsafe` outside the platform module.

## 8. Edge Cases

- Appearance changes while a sheet or the Clear History confirm is open: the sheet stays.
- A very long Profile name or server: truncated, full text on hover.
- No Profiles: the empty state.
- Window at its minimum size: nothing overlaps.
- Known limits: (1) no vibrancy or translucent material (egui draws flat); (2) only the Settings window is themed: the password prompt, OTP and trust windows keep egui's default visuals, unchanged by this task; (3) toggles are AccessKit CheckBox nodes (egui has no switch role), so VoiceOver reads "checkbox, checked/unchecked"; (4) with no Profiles, Duplicate and Delete are not drawn (both disabled today); (5) the tray.rs lines that turn a Settings-window ThemeChanged into UiMsg::Appearance, call theme::apply before each frame and call theme::install when the window opens are glue checked by QA note 1; each side of them has a test.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- 037 (latest merged change to the Agent's windows).

## 9b. Interactions with merged work

- `settings_view.rs` and `settings_model`: the tab state becomes the sidebar state; checked by the
  existing settings_flow tests.
- `secret_text.rs`: unchanged; its tests stay green.
- The stalled-worker tests (`stalled_worker_keeps_sheet_responsive`,
  `stalled_store_and_keychain_keep_frames`): still pass.

## 10. Implementation Notes (optional)

- Non-binding: an egui `Visuals` per appearance plus a small `toggle` widget; an icon font such as
  a Tabler/Phosphor subset embedded in the binary. The implementer may choose another shape that
  meets the ACs.

## 11. QA Notes

- Switch macOS between Light and Dark with Settings open: it follows without a restart.
- Tab through every control; VoiceOver reads the sidebar items and toggle states.
- A Profile with a saved password shows "In Keychain"; Change, then Cancel.
- Delete all Profiles: the empty state shows.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given Settings open, when each sidebar item is selected, then its section shows.
- [ ] State pairs: (Light, appearance→Dark) re-themes; (Dark, appearance→Light) re-themes; same
      appearance again is a no-op.
- [ ] Given a sheet open, when the appearance changes, then the sheet stays open and re-themes.
- [ ] Given each boolean setting, when its toggle is flipped, then the setting changes as before.
- [ ] Given a saved secret, then "In Keychain" shows; Change → empty field; Cancel → "In Keychain".
- [ ] Given no Profiles, then the empty state and + show.
- [ ] Given a 200-character Profile name typed in the editor (unsaved; saved names are capped at 64 characters) and a 200-character server, then the header truncates both and the hover shows each in full; given a 64-character saved name, then its list row is truncated and the hover shows it in full.
- [ ] Error path: N/A — no new error path.
- [ ] Concurrency: N/A — UI thread only.
- [ ] Secrets: N/A — no new secret-holding type; SecretText unchanged.
- [ ] Desktop: theme selection tested in core without the OS (fake appearance); UI thread never
      blocked (existing stalled-worker tests); keyboard reach and labels (a11y tests); IPC N/A.

## 14. Spec Reference Summaries (Pre-fetched)

- Spec A3 (2026-12-01): the Agent's windows and menu share one modern macOS style — Settings with a
  sidebar and grouped rows, a theme following the macOS appearance live, a menu-bar popover with a
  status card; no action, shortcut or accessibility label is lost.
- §F1: the menu bar shows the Connection state and gives per-Profile connect/disconnect, status,
  Settings…, View logs and Quit.
- app.md: egui/eframe windows; OS APIs only in the platform module; `unsafe` only in listed
  platform files.
