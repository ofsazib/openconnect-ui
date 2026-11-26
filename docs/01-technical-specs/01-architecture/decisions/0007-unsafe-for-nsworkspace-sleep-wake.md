# 7. `unsafe` also for the NSWorkspace sleep/wake observer

- Status: accepted
- Date: 2026-11-26

## Context

Suspend on sleep and resume on wake (task 014, FR-RECON-003) need `NSWorkspaceWillSleepNotification`
and `NSWorkspaceDidWakeNotification`; objc2-foundation 0.3.2 exposes `addObserverForName:object:queue:usingBlock:`,
`removeObserver:` and `postNotificationName:object:` only as `unsafe fn`, and objc2-app-kit's notification
names are extern statics.

## Decision

`unsafe` is also allowed in `crates/agent/src/platform/power.rs`: one-call blocks, each with a
`// SAFETY:` comment, for those three methods and the two statics (the post only in its
`#[cfg(test)]` module, whose observer test runs there because `tests/*.rs` roots forbid `unsafe`).
Rejected: IOKit `IORegisterForSystemPower` + `IOAllowPowerChange` (it can hold sleep until the
SIGHUP teardown ends, which NSWorkspace can't, but it is more unsafe C FFI with a run-loop port and
an acknowledgement protocol, for a best-effort gain task 014 accepts as Known limit 3), and
third-party wrapper crates.

## Consequences

- ADR 0006's "`unsafe` is allowed in `crates/agent/src/platform/login_item.rs` only" now reads "in
  `platform/login_item.rs` and `platform/power.rs` only"; its decision is otherwise unchanged.
- The network monitor (`platform/network.rs`) stays `forbid(unsafe_code)`: it reads dynamic-store
  values through `CFPropertyListCreateData` and a parsed XML read, not raw CF pointers.
- **Revisit triggers:** objc2-foundation ships a safe observer API (drop the `unsafe`); QA finds VPN
  routes left in place after wake (`netstat -rn`, task 014 §11) → move to `IORegisterForSystemPower`
  to delay sleep.
