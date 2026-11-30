---
task: 024
title: [Desktop] Global hotkey to toggle the Default Profile
type: Story
priority: P2
status: Changes Requested
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [023]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F15; app.md _Platform code_, _Menu-bar app_
adr_refs: []
fr_refs: [FR-AUTO-004]
security_sensitive: false # a user-chosen system shortcut that triggers existing connect/disconnect paths; no guard, secret or outbound call
data_loss: false
estimate: 3
created: 2026-11-25
---

# 024 — [Desktop] Global hotkey to toggle the Default Profile

## 1. Objective

Let the user connect or disconnect the Default Profile (022) from anywhere with one keyboard
shortcut they choose.

## 2. Scope

- `settings.toml` `schema_version` 3 with a v2 → v3 migration; new field `toggle_hotkey`
  (optional): a key code plus modifiers, stored as a canonical string like `ctrl+alt+cmd+KeyV`.
- Settings General section: `Toggle VPN shortcut` recorder — click, press the combination, saved;
  `Clear`. Accepted: one key of the closed list in `ocui_core::hotkey::Key` (letters, digits,
  F1–F20, the 11 punctuation keys, Space, arrows, Home, End, Page Up, Page Down, Delete) plus at
  least one of ⌘ ⌥ ⌃ (⇧ allowed as an extra), not in `ocui_core::hotkey::RESERVED`; refused with
  a message: no modifier, only ⇧, a combination the registration call rejects (already taken),
  another key (`This key can't be used in a shortcut`), a reserved app shortcut
  (`Used by macOS — choose another`), Escape (cancels recording).
- Agent `platform/hotkey`: registration through the `global-hotkey` crate (Carbon
  `RegisterEventHotKey`, no Accessibility permission); re-registered on change, unregistered on
  clear and at exit.
- `ocui-core::hotkey`: the pure toggle rule (Tunnel state, policy state, default set) →
  action; rows are checked in this order, first match wins:
  1. no Default Profile → nothing; menu status note `No default Profile` for 5 s;
  2. signing in (020) → cancel sign-in;
  3. policy waiting, offline or attempting → cancel the policy (as `Cancel reconnect`);
  4. Helper link starting or down → nothing;
  5. connecting / awaiting a code / connected, of any Profile → user Disconnect of that Tunnel
     (also while the code dialog (018) is open);
  6. disconnecting → nothing;
  7. idle / exited / suspended (policy none, suspended or gave up) → user connect of the
     Default Profile (009's path).
     The action runs as the matching menu click, so it does nothing while that item is disabled:
     connect and disconnect while a click is pending, the password prompt (012) or the trust flow
     (013) is open, or Quit waits; cancel reconnect while a click is pending or Quit waits; cancel
     sign-in while Quit waits.
- The hotkey works on a Trusted network the same as a manual connect (023: manual connects are
  allowed).

## 3. Out of Scope

- More than one shortcut; per-Profile shortcuts; a shortcut to open Settings.

## 4c. Technical Requirements — Desktop

- Design reference: macOS shortcut recorders (System Settings → Keyboard).
- Menus / windows: recorder field and `Clear` in Settings; the menu's Default item shows the
  shortcut as its key equivalent hint (display only). The Agent's event loop has no default app
  menu (winit `with_default_menu(false)`), so ⌘Q, ⌘H and ⌥⌘H reach the recorder.
- Platform code: `global-hotkey` in `platform/hotkey`, behind a `Hotkeys` trait (fake in tests).
- Threads: hotkey events arrive on the main thread and are forwarded to the runtime.
- Stored data: `settings.toml` v3 (`toggle_hotkey`).
- Processes and IPC: none new.
- OS states: another app takes the combination later → registration fails at next launch →
  Settings shows `Shortcut unavailable — choose another`; secure input (password fields) blocks
  hotkeys system-wide (macOS behaviour).
- Accessibility: the recorder is labelled and keyboard-reachable; the stored shortcut is read out
  in words (`Control Option Command V`).

## 5. Functional Requirements

- FR-AUTO-004 — hotkey part: a global hotkey toggles the Default Profile (defined in 022).

## 6. Acceptance Criteria

- Recording accepts exactly the combinations in §2 and refuses the rest with the message; the
  saved string round-trips through `settings.toml` (FR-AUTO-004).
- A saved shortcut is registered at launch and after change; `Clear` unregisters it; a failed
  registration shows `Shortcut unavailable` (FR-AUTO-004).
- Pressing it performs exactly the action in §2's rule for each state (table test) (FR-AUTO-004).
- Three presses within 1 s → actions are debounced to one per 500 ms (FR-AUTO-004).
- No Default Profile → no connect, the 5 s note (FR-AUTO-004).

## 8. Edge Cases

- Default Profile deleted → the hotkey does nothing (note), registration kept.
- Hotkey pressed while the Settings recorder is open → recorded, not executed.
- Known limits:
  1. macOS blocks global hotkeys while a secure text field has focus (system behaviour).
  2. Only combinations another app registered exclusively through Carbon are reported as taken.
     A shortcut another app reads by other means (an event tap, app menus), and system shortcuts
     outside `RESERVED`, are accepted; which of the two then receives the key is decided by macOS
     and is not tested.
  3. `platform/hotkey.rs` has no real-OS test: Carbon registration needs the running app's
     main-thread event target. The module is outside the coverage gate and kept thin, and the §11
     QA covers it.
  4. The menu's key-equivalent hint (muda accelerator) also works as a key equivalent while the
     menu is open. Whether the registered Carbon hotkey or the open menu's key equivalent receives
     the combination first is macOS behaviour and is not tested.
  5. While recording the shortcut is not registered: pressing it in another app then
     does nothing until recording ends or the window closes. Recording does not end when the
     window loses focus.
  6. A failed registration is not retried until the wanted value changes (a new snapshot, or
     recording starting or ending) or the app restarts.
  7. A v3 `settings.toml` read by an older build is `UnsupportedSchemaVersion` (read-only there).
     Downgrades are not supported.
  8. The key list (D1) and `RESERVED` (D2a) are closed: keys and app shortcuts outside them are
     refused or accepted as stated, not judged case by case. `RESERVED` is part of the
     `Shortcut` invariant (G1): a later build that adds an entry makes a `settings.toml` that
     holds it `InvalidHotkey`, so the file is read-only there (P10's path).
  9. That ⌘Q, ⌘H and ⌥⌘H reach the recorder (no default app menu) is checked by the §11 QA only;
     the automated test checks the event-loop setting.
  10. `Delete` in D1 is the forward-delete key (W3C `Delete`, Carbon 0x75; `words()` says
      `Forward Delete`, `symbols()` `⌦`). The key labelled delete on Mac keyboards is `Backspace`,
      which is refused. The menu's key-equivalent hint for forward Delete shows ⌫ (muda maps it to
      U+007F); display only.
  11. If macOS refuses an unregister, the old combination may stay registered until the Agent quits
      (logged hotkey_unregister_failed).
  12. The Settings field writes the shortcut with words for the modifiers (`Ctrl+Opt+Cmd+V`) and the refusal texts name Command, Option, Control and Shift: egui's bundled font has no ⌃ ⌥ ⇧ ⌘ glyphs. VoiceOver reads the words (`Control Option Command V`); the menu's key-equivalent hint, drawn by AppKit, shows the symbols.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- 023 (`settings.toml` v2 and its migration chain; through it 022's Default Profile, 021's
  General section, 010's policy, 009's paths).

## 9b. Interactions with merged work

- 022/023's `settings.toml`: v3 migration; their tests gain rows.
- 009's menu shows the shortcut hint; 010's cancel and 020's cancel sign-in are reused.
- New crate `global-hotkey` must pass `make security` (MIT/Apache).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Set a shortcut, press it from another app → connects the Default Profile; press again →
  disconnects. Set ⌘Q, ⌘W, ⌘H or another RESERVED combination → refused; set ⇧A or plain A → refused.
  While recording, press ⌘Q → "Used by macOS — choose another", the Agent keeps running. The
  same for ⌘H and ⌥⌘H. Clear → nothing happens on press.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Recorder accept/refuse table; string round trip; v2 → v3 migration.
- [ ] Register at launch, re-register on change, unregister on clear (fake); registration failure
      message.
- [ ] Toggle rule table over every (Tunnel state, policy state, default set) case.
- [ ] Debounce: three presses in 1 s → one action per 500 ms.
- [ ] Core rule in `ocui-core`; hotkey events forwarded from the main thread (no blocking).
- [ ] Accessibility: recorder labelled; shortcut read in words.

## 14. Spec Reference Summaries (Pre-fetched)

- §F15: global hotkey to toggle the default Profile (the Default Profile is defined by 022).
