# 18. `unsafe` for the Dock menu, the last-window answer and the quit Apple event

- Status: accepted
- Date: 2026-12-06

## Context

Spec A6 shows a Dock icon while an Agent window is open, with a Dock menu, and lets the Agent run on after its last window closes; winit 0.30 has no hook for `applicationDockMenu:` or `applicationShouldTerminateAfterLastWindowClosed:`, and its delegate cannot be replaced (winit downcasts `NSApp.delegate`) (task 046).

## Decision

`platform/dock.rs` adds those two methods to the class of winit's delegate with `class_addMethod` (only when the class has none; else logged `dock_method_exists`), and registers an `NSAppleEventManager` handler for `'aevt'/'quit'` that sends Quit through the popover's Quit path unless the `'why?'` reason is a logout, restart, shutdown or quit-all; it allows `unsafe` like `reopen`. The reopen handler of ADR 0016 now sends `UiMsg::Reopen`, which opens the Settings window while the Dock icon shows and the popover otherwise (this supersedes 0016's "only sends `UiMsg::Activate(Menu)`").

## Consequences

- Rejected: replacing the delegate (winit downcasts it) and a winit fork. A local process can send `'quit'` with a system reason and skip the Quit question, as every `'quit'` did before task 046.
- **Revisit trigger:** winit (or eframe) gains a Dock-menu or quit hook; then this module and its `unsafe` go.
