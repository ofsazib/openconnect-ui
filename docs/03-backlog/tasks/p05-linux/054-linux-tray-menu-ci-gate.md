---
task: 054
title: "[Desktop] Linux tray menu, egui windows and Ubuntu CI gate"
type: Story
priority: P2
status: Ready
epic: Linux support
parent:
depends_on: [051]
spec_refs: [A8, A3, §F1, NFR-TEST-001]
adr_refs: [0005, 0017, ADR from task 050]
fr_refs: [NFR-UX-003, NFR-TEST-003, NFR-PLAT-004]
security_sensitive: false # UI over existing commands, CI config; no guard, secret or outbound call changes
data_loss: false
estimate: 5
risk: normal # no high trigger; estimate 5 rules out low
created: 2026-12-10
---

# 054 — [Desktop] Linux tray menu, egui windows and Ubuntu CI gate

## 1. Objective

Give the Linux build a native tray menu (libappindicator via `tray-icon` + `muda`) with the
popover's actions, make the egui windows (Settings, password prompt, OTP dialog) run on Linux,
and add an Ubuntu 24.04 CI gate next to the unchanged macOS gate.

## 2. Scope

- Linux `TrayUi` adapter: `muda` menu on the `tray-icon` (AppIndicator / StatusNotifierItem).
- egui windows on Linux through the existing winit + wgpu loop (X11 and Wayland).
- Rows hidden by `PlatformCapabilities` (kill switch, Trusted networks, launch at login, hotkey, update check).
- `check.yml`: new `ubuntu-24.04` job running fmt, clippy -D warnings, test, deny for the Linux
  target with the apt deps it needs; the macOS job unchanged and still required.
- `make check` keeps working on macOS; a `make check-linux` (or `make check` detecting the host) per plan.

## 3. Out of Scope

- Porting the macOS popover. Any macOS UI change. Packaging (055).

## 4c. Technical Requirements — Desktop

- Design reference: the macOS popover (task 043/045) for actions and wording; Settings window unchanged.
- UI description (tray menu, Linux only):
  - Entry and exit: click on the tray icon opens the menu (AppIndicator menus open on click); Esc or click elsewhere closes it.
  - Layout (tree, top to bottom):
    1. Status line, disabled: "Connected — <Profile name>" / "Connecting — <Profile name>" / "Reconnecting — <Profile name>" / "Disconnected"
    2. Separator
    3. One item per Profile: "Connect <Profile name>"; the active one reads "Disconnect <Profile name>"; while connecting: "Cancel <Profile name>"
    4. Separator
    5. "Settings…"
    6. "Quit OpenConnect UI"
  - Elements: menu items only; no checkboxes.
  - Actions: Connect/Disconnect/Cancel send the existing Agent commands (same as the popover); Settings… opens or focuses the Settings window; Quit asks nothing while Disconnected; while a Tunnel is up it asks "Disconnect and quit?" with buttons "Disconnect and Quit" (default) / "Cancel" — same as macOS Quit. Failures use the existing desktop notifications.
  - States: zero Profiles → the Profile section shows a disabled "No Profiles — add one in Settings". Tray icon variants: connected / disconnected / busy, same assets as macOS converted to PNG.
  - Sizes: menu sized by the desktop; windows keep their macOS minimum sizes.
  - Content limits: Profile names over 40 characters are truncated with "…" in menu items; up to 20 Profiles listed, then "More in Settings…".
  - Keyboard: menu keyboard navigation from the desktop; no global hotkey on Linux.
- Menus / windows: Settings rows hidden per capabilities; credential label "In keyring" (from 052).
- Platform code: `tray-icon`/`muda` Linux backend needs a GTK main loop on its own thread; results reach the Agent via the existing message channel.
- Threads: GTK loop thread for the tray; winit loop for egui on the main thread; no blocking calls on either.
- Stored data: none new.
- Processes and IPC: none new.
- OS states: GNOME without the AppIndicator extension → no icon; the Agent opens Settings on launch and shows a one-time notice "Tray icon not available. Install the AppIndicator extension for GNOME." (Ubuntu 24.04 ships it enabled).
- Accessibility: menu items are native and read by Orca; egui windows keep their AccessKit labels.

## 5. Functional Requirements

- NFR-UX-003 — full.
- NFR-TEST-003 — full.
- NFR-PLAT-004 — no-regression part.

## 6. Acceptance Criteria

- On Ubuntu 24.04 GNOME (Wayland and X11) the tray icon appears and the menu shows the tree above with the exact wording (NFR-UX-003).
- Each Profile item sends the same command the popover sends and the status line follows the Connection state (NFR-UX-003).
- Quit while connected asks "Disconnect and quit?"; Cancel keeps the app running (NFR-UX-003).
- Settings, password prompt and OTP dialog open and work on Linux; hidden rows are absent (NFR-UX-003).
- Zero Profiles and 40+ char names render as stated (NFR-UX-003).
- `check.yml` has an `ubuntu-24.04` job running fmt, clippy -D warnings, test, deny; it passes on this branch (NFR-TEST-003).
- macOS no-regression: the macOS job in `check.yml` is unchanged and still required; macOS popover code untouched; macOS `make check` green; `release.yml`, `packaging/*.sh`, brew-lock and the cask unchanged; manual macOS smoke (popover, Settings, hotkey) passes (NFR-PLAT-004).

## 8. Edge Cases

- Profiles added/removed while the menu is closed: the menu rebuilds on next change event.
- Connection state changes while the menu is open: the menu updates or closes and reopens; no crash.
- No tray host (GNOME without extension): notice shown once, Settings reachable.
- Known limits: KDE and other desktops are best effort, not in CI.

## 8b. Hostile shapes

- N/A — not security_sensitive or data_loss.

## 9. Dependencies

- 051 (`TrayUi` port and capabilities).

## 9b. Interactions with merged work

- Popover model `popover` in core (043): the Linux menu builds from the same model, so wording stays in one place; a test asserts both read the same strings.
- Single-instance (037) and the Dock rules (046) are macOS-only; Linux single instance uses the same flock in `$XDG_RUNTIME_DIR`.
- CI split from task 049: the new job follows its caching layout.

## 10. Implementation Notes (optional)

- Apt deps for CI: `libgtk-3-dev libayatana-appindicator3-dev libxdo-dev libsecret-1-dev`. Non-binding.

## 11. QA Notes

- Ubuntu 24.04 GNOME Wayland + X11: every menu item, zero Profiles, long names, Quit while connected.
- macOS: popover, Settings, hotkey smoke.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: N/A — no guards.
- [ ] State transitions: Given each Connection state (Disconnected, Connecting, Connected, Reconnecting), Then the status line and Profile item labels match the tree.
- [ ] Races: Given a state change during a menu rebuild, Then the final menu matches the final state.
- [ ] Secrets: N/A — no secret-holding types added.
- [ ] Error paths: Given no tray host, Then notice shown once and Settings opens.

### Desktop

- [ ] Given the core menu model, When built for Linux, Then items and wording match the tree (unit test, no OS).
- [ ] Given zero Profiles / 21 Profiles / 60-char name, Then the stated rendering.
- [ ] Given Linux capabilities, Then hidden rows are absent from the Settings model.
- [ ] Given the GTK thread is stalled (fake), Then the winit loop stays responsive.
- [ ] Given CI, Then the `ubuntu-24.04` job passes and the macOS job is unchanged.
- [ ] Manual macOS smoke passes.

## 14. Spec Reference Summaries (Pre-fetched)

- A8 / NFR-UX-003: Linux tray is a native libappindicator menu with the popover's actions; egui windows unchanged.
- A3 / ADR 0017: macOS uses an egui popover instead of a muda menu; stays macOS-only.
- NFR-TEST-003: Ubuntu 24.04 gate alongside the unchanged, still-required macOS gate.
