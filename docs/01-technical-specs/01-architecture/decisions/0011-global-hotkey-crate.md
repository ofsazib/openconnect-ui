# 11. `global-hotkey` (Carbon `RegisterEventHotKey`) for the toggle shortcut

- Status: accepted
- Date: 2026-11-30

## Context

The global hotkey that toggles the Default Profile (task 024, FR-AUTO-004) must fire while
another app is in front, and the app must not ask for the Accessibility or Input Monitoring
permission for it.

## Decision

The Agent registers the shortcut with the `global-hotkey` crate (0.10, MIT OR Apache-2.0), whose
macOS backend calls Carbon's `RegisterEventHotKey` with `kEventHotKeyExclusive` on the main
thread, in `crates/agent/src/platform/hotkey.rs` (no `unsafe` in the Agent). Rejected: an
`NSEvent` global monitor and a `CGEventTap`, which need the Accessibility or Input Monitoring
permission, and hand-written Carbon bindings (they need `unsafe`).

## Consequences

- Only the keys of `ocui_core::hotkey::Key` reach the crate, so its media-key path (a
  `CGEventTap`) never runs. macOS reports a combination as taken only when another app holds
  it through Carbon; other uses are not detected (task 024, Known limit 2).
- **Revisit trigger:** the crate drops its Carbon backend, or Apple removes
  `RegisterEventHotKey`.
