---
task: 045
title: "[Desktop] Visual refresh of the Settings window and menu-bar popover (larger type, modern dark-first theme)"
type: Story
priority: P2
status: Changes Requested
epic: UI refresh
parent:
depends_on: [042, 043]
spec_refs: [A3, A5, §F1, §Non-functional (usability)]
adr_refs: [0017]
fr_refs: [NFR-UX-002]
risk: medium
security_sensitive: false # look only: no guard, secret handling, IPC or outbound call changes
data_loss: false
estimate: 5
created: 2026-12-06
---

# 045 — [Desktop] Visual refresh of the Settings window and menu-bar popover

## 1. Objective

The app works but reads as dated and its text is too small. Restyle the Settings window (main window) and the menu-bar popover to the approved redesign canvas (https://claude.ai/artifact/8YGHD7xvzwtUsrzKq6pBFt: artboards "Main window — Profiles", "Main window — General", "Menu-bar popover"): larger type, a modern dark-first palette that still follows the macOS appearance, cards and status dots. Look only.

## 2. Scope

- A theme module (tokens: colours for dark and light, type scale, radii, spacing) used by every egui window and the popover; dark values from the canvas, light values derived (same roles, contrast ≥4.5:1 for text).
- Type: body ≥15 pt, secondary 13 pt, section labels 12 pt caps, titles 22–24 pt; Inter-like system UI face (Inter, OFL-1.1, bundled as a subset with its notice and licence in THIRD-PARTY.md (ADR 0019); if it can't be bundled, egui's default face (ADR 0004)), monospace for hosts, timers, IPs and Server fingerprints.
- Settings window: sidebar (app mark + version, sections Profiles / Trusted / History / General with counts, live connection card at the bottom); Profiles section as three columns: sidebar, Profile list (search, status-dot rows, "Add Profile" button pinned at the list's bottom), detail pane (title, state line, summary cards: uptime, Reconnect policy; grouped rows: Server, protocol, username, Password / TOTP "In Keychain", Server fingerprint; Edit (moves focus to the editor's Name field) and Connect/Disconnect (the selected Profile's menu-item click) buttons).
- General section: grouped rows with switches (Open at login, Show in Dock (046), Connect on launch), shortcut and CLI rows, Uninstall OpenConnect UI… button.
- Popover: status card (state, Profile, IP, uptime, Connect/Disconnect), PROFILES list with status dots, Kill switch row while the kill switch is active (its Turn Off Kill Switch button), footer with Settings…, View logs and an icon Quit button.
- Other windows (prompts, Trusted networks, History) take the same tokens and type scale.

## 3. Out of Scope

- Traffic counters (received/sent) shown on the canvas: not built (no data source); leave the card out.
- Window life-cycle, Dock icon and Add-profile behaviour (task 046); Open at login fix (021.01); any new action.

## 4c. Technical Requirements — Desktop

- Design reference: the canvas above; spacing, radii and colours as drawn; it is the visual target, egui-native widgets where they exist.
- Menus / windows: every existing control keeps its action, enabled/disabled rule, keyboard shortcut and accessibility label (A3); new controls are restyled existing ones.
- Platform code: none new; theme applied in the egui layer; popover window chrome per 043.
- Threads: unchanged; theme switch on appearance change runs on the UI thread (042's live theme).
- Stored data: none.
- Processes and IPC: none.
- OS states: macOS appearance change while a window is open → repaint with the other token set (as 042).
- Accessibility: contrast ≥4.5:1 for all text in both themes (≥3:1 for 24 pt+); every switch exposes role switch + state; icon-only buttons (Quit) have labels; keyboard reach unchanged.

## 5. Functional Requirements

- NFR-UX-002 — full: the visual refresh (A5) on every Agent window and the popover.

## 6. Acceptance Criteria

- (NFR-UX-002) All text uses the theme's type scale; no text below 12 pt; body text 15 pt (unit test over the theme tokens; structural render tests (size and colour of every text shape) of the Profiles, General and popover views, dark and light).
- (NFR-UX-002) Dark and light token sets exist; every text/background pair used passes 4.5:1 (or 3:1 at ≥24 pt), checked by a unit test that computes contrast from the tokens.
- (NFR-UX-002) The Settings window shows the sidebar, Profile list with status dots and pinned Add Profile, and the detail pane with summary cards and "In Keychain" for stored secrets; no secret value is ever rendered (test: a Profile with a stored password renders "In Keychain", not the value).
- (NFR-UX-002) The popover shows the status card, Profile rows with status dots, the Kill switch row and the footer; each control triggers the same command as before (existing tests stay green, plus one per moved control).
- (NFR-UX-002) Switching macOS appearance repaints with the other token set without reopening the window.
- (NFR-UX-002) Every pre-existing action, shortcut and accessibility label is still present (test enumerating them against 042/043's lists).

## 8. Edge Cases

- Long Profile names / hosts: truncate with ellipsis, full value in tooltip and accessibility label.
- No Profiles: list shows an empty state with the Add Profile button.
- Connection state reconnecting / error: status dot and card use distinct colours that also differ in lightness.
- Small screens: window minimum size keeps all three columns usable; below it the detail pane scrolls.
- Known limits (1): Font: Inter 4.1 (OFL-1.1) is bundled as a subset (Basic Latin, Latin-1, General Punctuation, `·`, `—`, `…`, arrows); a glyph outside it falls back to egui's default chain. If Inter can't be bundled, egui's default face is used (ADR 0004 rejects loading the macOS system font).
- Known limits (2): The accent is darkened from the canvas `#2B6CFF` to `#2563EB`: white 15 pt text on the canvas blue is 4.48:1, below 4.5:1; on `#2563EB` it is 5.17:1.
- Known limits (3): Canvas items not built: the traffic card (§3); the window buttons inside the sidebar (they need a transparent title bar, which is platform code; §4c allows none), so the standard title bar stays; the `Connect` hint on idle popover rows; the `SSO` authentication badge on list rows (a row's badge is only the Connection state of the marked Profile); the server host in the popover card's `host · IP` line (the card shows the IP only: the menu view's card has no host); the `since 09:12` and `Tunnel utun4` parts of the detail state line (no source in the view: the line is `Connected · <IP>`, the state word or `Not connected`); HH:MM:SS uptime (today's `up 1h 23m`, minute steps); the canvas wording `Trusted networks`, `Open OpenConnect UI`, `Add profile`, `Connect / disconnect shortcut`, `Install`, `Uninstall…` and the hint `Works from any app` (today's labels kept, hint reworded to `Also works when another app is in front`: Trusted, Settings…, Add Profile, Toggle VPN shortcut, Copy, Uninstall OpenConnect UI…).
- Known limits (4): The popover footer keeps `View logs`, which the canvas doesn't show (spec §F1 names it; no action is lost).
- Known limits (5): Contrast is checked on the six rendered frames (Profiles, General, popover; dark and light) and on the `TEXT_PAIRS` token table; these views draw no text over an image or a gradient.
- Known limits (6): The structural render tests walk the Profiles, General and popover frames only; Trusted, History, the prompts and the sheets are covered by the token table and their own tests, not by a render walk. No PNG snapshots are compared.
- Known limits (7): The popover card switch's visible text (`Connect` / `Disconnect`) is not its accessible name: per A3/A5 the name stays the state title (`Connected` / `Disconnected`, as in task 043) and the visible text is its AccessKit description; making the visible text the name needs a spec amendment.

## 8b. Hostile shapes

- N/A — not security_sensitive or data_loss (look only; secrets rule covered by the "In Keychain" AC test).

## 9. Dependencies

- 042 (Settings sidebar, live theme), 043 (popover).

## 9b. Interactions with merged work

- 042's theme and settings_model views, 043/043.0x popover placement and closing, 043.03 window centring, 021 General rows, 029.01 Uninstall row, 046 (adds the Dock row; whichever lands second adds it in the new style).

## 10. Implementation Notes (optional)

- Non-binding: keep tokens in one `theme` module with a `Palette` per appearance; the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Compare each window with the canvas in dark and light appearance; check text size readability; hover/focus states; long names; reconnecting and error states.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Theme tokens: type scale minimums; contrast of every used pair in both palettes.
- [ ] Structural render tests (no PNG snapshots): Profiles, General, popover in dark and light.
- [ ] Stored password and TOTP render "In Keychain"; no secret text in the view model (Debug of view model has no secret).
- [ ] Every action/shortcut/accessibility label from 042/043 still present.
- [ ] Appearance change → palette switch without reopen.
- [ ] Empty Profile list; long names truncate with full tooltip; reconnecting/error colours.
- [ ] State pairs / races / IPC: N/A — look only; the UI thread is never blocked (no new work).

## 14. Spec Reference Summaries (Pre-fetched)

- A3: one modern macOS style for windows and menu, sidebar, grouped rows, live light/dark, popover with status card; look only. A5: visual refresh — larger type, dark-first palette following appearance, cards, status dots, "In Keychain", monospace technical values; design canvas is the reference. ADR 0017: menu-bar popover instead of the muda menu.
