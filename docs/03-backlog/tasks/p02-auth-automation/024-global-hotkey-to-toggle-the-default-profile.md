---
task: 024
title: [Desktop] Global hotkey to toggle the Default Profile
type: Story
priority: P2
status: In Progress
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
  `Clear`. Accepted: one non-modifier key plus at least one of ⌘ ⌥ ⌃ (⇧ allowed as an extra);
  refused with a message: no modifier, only ⇧, a combination the registration call rejects
  (already taken), Escape (cancels recording).
- Agent `platform/hotkey`: registration through the `global-hotkey` crate (Carbon
  `RegisterEventHotKey`, no Accessibility permission); re-registered on change, unregistered on
  clear and at exit.
- `ocui-core::hotkey`: the pure toggle rule (Tunnel state, policy state, default set) →
  action:
  - no Default Profile → nothing; menu status note `No default Profile` for 5 s;
  - idle / exited / gave up → user connect of the Default Profile (009's path);
  - connecting / connected / awaiting a code → user Disconnect;
  - policy waiting/attempting → cancel the policy (as `Cancel reconnect`);
  - signing in (020) → cancel sign-in.
- The hotkey works on a Trusted network the same as a manual connect (023: manual connects are
  allowed).

## 3. Out of Scope

- More than one shortcut; per-Profile shortcuts; a shortcut to open Settings.

## 4c. Technical Requirements — Desktop

- Design reference: macOS shortcut recorders (System Settings → Keyboard).
- Menus / windows: recorder field and `Clear` in Settings; the menu's Default item shows the
  shortcut as its key equivalent hint (display only).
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
  disconnects. Set ⌘Q-like combos → refused. Clear → nothing happens on press.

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
