---
task: 046
title: "[Desktop] Dock icon while a window is open, closing keeps the app running, window stays after Add profile"
type: Story
priority: P2
status: Merged to dev
epic: UI refresh
parent:
depends_on: [042, 043]
spec_refs: [A6, A3, §F1, §F2]
adr_refs: [0016, 0017, 0018]
fr_refs: [FR-MENU-003]
risk: medium
security_sensitive: false # window and activation-policy behaviour only; no guard, secret, IPC or outbound change
data_loss: false
estimate: 3
created: 2026-12-06
---

# 046 — [Desktop] Dock icon while a window is open, closing keeps the app running, window stays after Add profile

## 1. Objective

After adding a Profile the Settings window disappears and can only be reached again from the menu bar, and the app has no Dock presence at all. Show a Dock icon while any Agent window is open, remove it when the last window closes while the Agent keeps running in the menu bar, and keep the Settings window open with the new Profile selected after Add profile.

## 2. Scope

- Activation policy: `Regular` (Dock icon, ⌘-Tab; the menu bar shows the app name without menu items, 046-log-plan.md Known limit 2) while at least one Agent window (Settings, prompts) is open; `Accessory` again when the last one closes. `LSUIElement` stays true in Info.plist (launch has no Dock icon; menu-bar first).
- Closing a window (red button, ⌘W) never quits; `applicationShouldTerminateAfterLastWindowClosed` → false; ⌘Q while a window is focused quits only through the existing Quit path (same as popover Quit, confirmation rules unchanged).
- Dock icon click (reopen) while Regular brings the Settings window to front; Dock menu shows "Open OpenConnect UI" and Quit.
- Add profile: after saving a new Profile the Settings window stays open and in front, the Profiles section shows the new Profile selected and scrolled into view; same after Edit/Duplicate.
- General section: row "Show in Dock while a window is open" (default on); off → behaviour of today (Accessory always). Stored in settings.toml.

## 3. Out of Scope

- Visual restyle (045); Open at login (021.01); always-in-Dock mode.

## 4c. Technical Requirements — Desktop

- Design reference: canvas "Main window — General" (Dock row, footer line "Closing this window keeps OpenConnect UI running in the menu bar.").
- Menus / windows: Dock menu items "Open OpenConnect UI", "Quit OpenConnect UI"; General switch "Show in Dock while a window is open".
- Platform code: `NSApplication.setActivationPolicy` and reopen / dock-menu delegate handling behind the platform module (objc2), exposed to core as a port (e.g. `DockPresence::set(bool)`), with a fake for tests.
- Threads: policy changes on the main thread only; window open/close events drive a pure core state (open window count → desired policy).
- Stored data: `show_in_dock` bool in settings.toml (default true; missing key = true; schema_version 4; v1–v3 files read as v4 with show_in_dock = true, in memory, written as v4 at the next save).
- Processes and IPC: none.
- OS states: login/launch at login (starts Accessory, no window); second instance launch (brings the existing window, existing behaviour); app killed with window open (next launch Accessory); sleep/wake unchanged.
- Accessibility: Dock menu items labelled; the switch is the window's Toggle: an AccessKit check box labelled with its text, toggled state = on (like the General section's other toggles).

## 5. Functional Requirements

- FR-MENU-003 — full.

## 6. Acceptance Criteria

- (FR-MENU-003) Opening the first Agent window sets the policy to Regular; closing the last sets Accessory; with two windows, closing one keeps Regular (core state-machine tests with a fake DockPresence).
- (FR-MENU-003) Closing every window leaves the Agent running, the menu-bar icon and popover working, and any Tunnel connected (test: close-last-window event → no quit command, no disconnect).
- (FR-MENU-003) A Dock reopen while Regular focuses the Settings window; with Show in Dock off, the policy stays Accessory whatever windows are open.
- (FR-MENU-003) After Add profile is saved, the Settings window is still open and focused, the Profiles section is selected and the new Profile is the selected row (test on the settings model: save-new → selection = new id, window-visible = true).
- (FR-MENU-003) A failed save (validation error) keeps the form open with the error and does not change the selection.
- (FR-MENU-003) `show_in_dock` missing in settings.toml reads as true; an invalid value is refused at parse (unknown/ill-typed key rejected per the boundary rule) and the default is used with an error logged without personal data.

## 8. Edge Cases

- A prompt window (password/TOTP) opens while Settings is closed: Regular while the prompt is open, Accessory after.
- Toggling Show in Dock with a window open: applies immediately.
- Rapid open/close: the policy follows the final window count (no flicker loop).
- Known limits: macOS may keep the Dock icon briefly animating after the policy switch; cosmetic.
- Known limits: once the Agent's exit drops the Dock guard, a `'quit'` Apple event that arrives during the exit has no handler (AppKit's default applies); the process is already ending (review r1 note).
- Known limits: the quit reason is read only as typeType or typeEnumerated (attribute, then parameter); any other descriptor type is treated as a user Quit, so a logout would show the Quit question (QA logout row checks the real one) (review r2 note).
- Known limits: a local process can send a `'quit'` Apple event with a system reason and end the Agent without the Quit question, as every `'quit'` did before this task; the reason is classified, the sender is not authenticated (plan Known limit 11, review r2 note).

## 8b. Hostile shapes

- N/A — not security_sensitive or data_loss; settings.toml parsing follows the existing boundary rule (AC above).

## 9. Dependencies

- 042, 043.

## 9b. Interactions with merged work

- 043/043.01/043.02 popover and status item (must keep working while Regular), 043.03 window centring, 021 General rows and settings.toml schema, 029.01 Quit/uninstall paths, 045 (restyle; whichever lands second styles the new row).

## 10. Implementation Notes (optional)

- Non-binding: count windows in the core and push a desired policy to the port; the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Open Settings → Dock icon appears; close → it goes, menu bar still works, Tunnel still up; add a Profile → window stays with it selected; Dock click reopens; Show in Dock off → no Dock icon ever.
- Bug context: steps — add a Profile in Settings; expected — window stays with the Profile; actual — window disappears, reachable only from the menu bar; environment — v0.1.3 (brew).
- Log out (or restart) with a Tunnel up → no Quit question, the Agent ends (review r1 F1).

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] State table (window count × event: open, close, close-last, reopen, toggle Show in Dock): desired policy for each pair, including "already Regular" on a second open.
- [ ] Close last window → no quit, no disconnect command.
- [ ] Add profile save → window visible, selection = new Profile; failed save → unchanged.
- [ ] settings.toml: missing key → true; wrong type → refused, default used, log has no personal data.
- [ ] Dock reopen focuses Settings; Dock menu items present and labelled.
- [ ] Policy changes only on the main thread (fake asserts thread); core tested without the OS.
- [ ] Concurrency: two windows closing in the same frame → final policy Accessory once.
- [ ] Secrets / IPC: N/A — none touched.

## 14. Spec Reference Summaries (Pre-fetched)

- A6: Dock icon while an Agent window is open, removed when the last closes; the Agent keeps running in the menu bar; Quit only from the popover or Dock menu; Add profile keeps Settings open with the new Profile selected. A3: one modern macOS style, look only. ADR 0017: popover instead of the muda menu.
