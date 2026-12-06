# 16. `unsafe` for the reopen Apple event

- Status: superseded by 18 (the reopen target only; the handler and its unsafe stay)
- Date: 2026-12-01

## Context

When the app is already running, a double-click, `open -a`, the Dock or Spotlight starts no second process: LaunchServices sends `kAEReopenApplication` to the running Agent, and winit 0.30 has no hook for it (task 037).

## Decision

`platform/reopen.rs` registers an `NSAppleEventManager` handler for `'aevt'/'rapp'` (a `define_class!` object and `setEventHandler:andSelector:forEventClass:andEventID:`, both `unsafe`) that only sends `UiMsg::Activate(Menu)`; it allows `unsafe` like `login_item`, `power`, `ifstats`, `wifi` and `xpc`.

## Consequences

- A reopen of the running app opens its menu. Rejected: leaving reopen unhandled (the usual way users launch an app again would show nothing) and patching winit (a fork to maintain).
- **Revisit trigger:** winit (or eframe) gains a reopen event; then the handler and this `unsafe` go.
