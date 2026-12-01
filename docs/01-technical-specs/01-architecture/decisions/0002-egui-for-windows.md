# 2. egui (eframe) for windows

- Status: superseded by 5
- Date: 2026-11-25

## Context

The app needs a few small windows (Settings, Profile editor, password/OTP prompt) next to a
`tray-icon` + `muda` menu bar, in Rust.

## Decision

Use `eframe`/`egui`, the `rust-desktop` pack default, rendered from the Agent's single state value.
Slint and a webview UI (Tauri) were rejected: extra build steps and licence/stack overhead for a
handful of forms.

## Consequences

- Pure Rust, easy to test via the state model; windows look less native than AppKit.
- **Revisit trigger:** the windows need native accessibility or a look egui can't reach.
