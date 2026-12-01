---
task: 043
title: "[Desktop] Menu-bar popover with a status card in place of the native menu"
type: Story
priority: P3
status: Merged to dev
epic: UI refresh
parent:
depends_on: [042]
spec_refs: [
    docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md,
    docs/01-technical-specs/07-coding-standards/app.md,
  ] # spec A3, §F1; app.md tray-icon, egui windows, platform module
adr_refs: [0017]
fr_refs: [NFR-UX-001, FR-MENU-001, FR-MENU-002] # NFR-UX-001 menu part; FR-MENU-002 UI part (same content, new surface)
security_sensitive: false # no guard, secret or IPC change; the popover sends the same UiCommand messages as the menu
data_loss: false
estimate: 5
created: 2026-12-01
---

# 043 — [Desktop] Menu-bar popover with a status card in place of the native menu

## 1. Objective

Replace the native `muda` menu with a popover window under the tray icon that shows a status card,
Profile rows and the Kill switch inline (ADR 0017), keeping every action and shortcut today's menu
has. It reuses task 042's theme module.

## 2. Scope

- A borderless egui window placed under the tray icon; closes on a second click, Esc or focus loss.
- Status card: Connection state, Profile, uptime, assigned IP, and a connect/disconnect switch.
- Profile rows with status dots and the default mark (★).
- Kill switch status with Turn Off; View logs; Settings… (⌘,); Quit (⌘Q).
- The new app logo (concept C1, ring with tether; assets committed in `packaging/logo/`): the
  bundle's `AppIcon.icns` and the menu-bar template icons for each Connection state (FR-MENU-001,
  scope added 2026-12-01).

## 3. Out of Scope

- Redrawing the logo itself: the assets in `packaging/logo/` are final.

- New actions; live throughput in the popover (History already shows it).
- NSPopover, an arrow pointer, vibrancy.

## 4c. Technical Requirements — Desktop

- Design reference: the mockup in the 2026-12-01 session; theme from task 042.
- Menus / windows: the popover replaces the menu; its items are the closed list in AC 4, each with
  today's wording and enabled/disabled states.
- Platform code: the tray icon's rect comes from `tray-icon`; placement is clamped to the screen
  holding the menu bar. Non-binding: the implementer may choose another shape that meets the ACs.
- Threads: UI thread; actions send the existing `UiCommand` messages to the controller.
- Stored data: none new. Logo assets (`packaging/logo/`): `app-icon.svg` + `app-icon-1024.png`
  (app icon source), `AppIcon.iconset/` + `AppIcon.icns`, `menubar-{disconnected,connecting,connected}.svg`
  and `menubar/StatusBar-<state>Template{,@2x}.png` (black on transparent, template images).
- Processes and IPC: none new; 036's control socket and 037's Activate unchanged.
- OS states: sleep/wake and a display change close the popover; Activate from a second launch
  (037) opens it.
- Accessibility: keyboard-first focus ring; arrow keys move between rows; every row keeps today's
  label; the switch exposes its on/off state.

## 5. Functional Requirements

- NFR-UX-001 — menu part: the menu-bar surface is a popover with a status card in the shared theme.
- FR-MENU-002 — UI part: per-Profile connect/disconnect, the status line (Profile, assigned IP,
  uptime), Settings…, View logs and Quit, now in the popover.

## 6. Acceptance Criteria

- `packaging/bundle.sh` builds `Contents/Resources/AppIcon.icns` from the new logo
  (`packaging/logo/app-icon-1024.png`, replacing `packaging/icon-1024.png`); `check-bundle.sh` still passes (FR-MENU-001).
- The tray shows the C1 glyph for every `IconKind`: disconnected, connecting (both frames) and
  connected from the supplied assets (or drawn to match them in `ui/icon.rs`); reconnecting
  (dashed) and error (with a slash) derived from the same glyph in the same style. Each stays a
  template image and the five stay distinct (FR-MENU-001).

- A tray click opens the popover under the icon; a second click, Esc or a click elsewhere closes it (NFR-UX-001).
- The status card shows Connection state, Profile, uptime and IP for each of disconnected,
  connecting, connected, reconnecting and error, using today's wording (FR-MENU-002).
- Each Profile row connects that Profile; while connected, the switch disconnects (FR-MENU-002).
- Every item of today's menu has an equivalent, closed list: per-Profile connect, Disconnect,
  Kill switch status + Turn Off Kill Switch, View logs, Settings… (⌘,), Quit (⌘Q), and the
  toggle hotkey (FR-MENU-002).
- Activate from a second launch opens the popover.
- A popover opened near a display edge stays fully on screen.
- `muda` is no longer on the Agent's menu path (the dependency stays only if something else uses it).

## 8. Edge Cases

- Opened while connecting: the card updates live.
- No Profiles: empty state with an "Add Profile…" row that opens Settings.
- More than 8 Profiles: the list scrolls within a max height.
- Multiple displays; menu bar auto-hidden.
- Known limits: no arrow pointer and no translucent material (ADR 0017).
- Known limit: a tray click within 300 ms of a focus-loss close is taken as the closing click (`REOPEN_GRACE`); the constant is not verified against AppKit's event order (QA: the second click closes).
- Known limit: a display change is found by polling the monitor list every 500 ms while the popover is open (plus `ScaleFactorChanged`), so the close can come up to 500 ms after the change.
- Known limit: placement is clamped to the monitor's full bounds, not its visible frame, so the popover can overlap the Dock.
- Known limit: while disconnected, the card switch connects the Default Profile only; with no Default Profile it is disabled (the Profile rows connect).
- Known limit: the card's Profile / IP / Uptime fields are shown only while connected to a listed Profile; every other state shows today's status line, which names the Profile where today's does.
- Known limit: the Traffic line is not in the popover (Out of Scope); History shows it.
- Known limit: with displays of different scales the popover's display is chosen by the tray item's height read with each display's scale (`BAR_H` 20–44 points, unverified on a notch menu bar).

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- 042 (theme module).

## 9b. Interactions with merged work

- `tray.rs`'s `ItemSpec` list becomes the popover model; its tests move with it.
- 024's toggle hotkey; 037's Activate handler and `reopen.rs`; checked by their existing tests.
- 042's theme module and toggle widget.

## 10. Implementation Notes (optional)

- Non-binding: keep the item model in core (pure) and render it in the agent; the implementer may
  choose another shape that meets the ACs.

## 11. QA Notes

- Open and close by click, Esc and focus loss; connect and disconnect from the card.
- Turn the Kill switch off; ⌘, and ⌘Q; a second launch opens the popover.
- Light and dark mode; a second display; a Profile list over 8 entries.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

- [ ] Given each `IconKind` and frame, then the tray icon is the C1 glyph, a template (black + alpha only), and the five kinds are pairwise distinct.
- [ ] Given a bundle build, then `AppIcon.icns` is produced from `packaging/logo/app-icon-1024.png` and `check-bundle.sh` passes.

### Desktop

- [ ] Given each Connection state, then the card shows its text, Profile, uptime and IP as today's status line.
- [ ] Given the closed list in AC 4, then each item maps to its UiCommand.
- [ ] State pairs: (closed, click) opens; (open, click) closes; (open, Esc) closes; (open, focus
      loss) closes; (open, Activate) stays open; (closed, Activate) opens.
- [ ] Given a fake screen geometry with the icon at each edge, then the popover is clamped on screen.
- [ ] Given no Profiles, then the empty state row opens Settings.
- [ ] Given 12 Profiles, then the list scrolls within the max height.
- [ ] Given the popover open, when sleep/wake or a display change happens, then it closes.
- [ ] Error path: Connection state error shows today's error wording on the card.
- [ ] Concurrency: N/A — UI thread only.
- [ ] Secrets: N/A — no secret-holding type.
- [ ] Desktop: item model tested in core without the OS; keyboard reach and labels (a11y tests);
      IPC unchanged (N/A).

## 14. Spec Reference Summaries (Pre-fetched)

- Spec A3: one modern macOS style; menu-bar popover with a status card; nothing lost.
- §F1 / FR-MENU-002: connect/disconnect per Profile, status line (Profile, IP, uptime), Settings…,
  View logs, Quit.
- ADR 0017: a borderless egui window under the tray icon replaces the `muda` menu; no NSPopover.
