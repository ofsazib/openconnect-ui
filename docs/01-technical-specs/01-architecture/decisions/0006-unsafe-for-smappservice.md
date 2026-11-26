# 6. `unsafe` only for the SMAppService calls

- Status: accepted
- Date: 2026-11-26

## Context

Open at login (task 021, FR-AUTO-001) needs `SMAppService.mainApp`; `objc2-service-management`
0.3.2 exposes it only as `unsafe fn`, and the workspace forbade `unsafe` (ADR 0005 relied on that).

## Decision

`unsafe` is allowed in `crates/agent/src/platform/login_item.rs` only: five one-call blocks, each
with a `// SAFETY:` comment; every other module and target keeps `forbid(unsafe_code)`.
Third-party wrapper crates, `msg_send!` and AppleScript login items were rejected.

## Consequences

- ADR 0005's "no `unsafe` in the workspace" now reads "no `unsafe` outside
  `platform/login_item.rs`"; its decision (egui on the Agent's winit loop) is unchanged.
- **Revisit trigger:** `objc2-service-management` ships safe bindings for these methods → drop
  the `unsafe` and restore the workspace `forbid`.
