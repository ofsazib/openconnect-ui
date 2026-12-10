---
task: 051
title: "[Desktop] Move OS code behind platform ports with cfg gating"
type: Task
priority: P2
status: In Progress
epic: Linux support
parent:
depends_on: [050]
spec_refs: [A8, §Architecture, tech §Platform, NFR-TEST-001]
adr_refs: [0001, 0005, 0012, ADR from task 050]
fr_refs: [NFR-PLAT-004]
security_sensitive: true # moves the Keychain and Helper IPC code paths
data_loss: false
estimate: 5
risk: high # security_sensitive; touches the Helper IPC and Keychain items
created: 2026-12-10
---

# 051 — [Desktop] Move OS code behind platform ports with cfg gating

## 1. Objective

Put every macOS-only call behind a trait (port) with a macOS adapter compiled only on macOS and a Linux stub that returns `Unsupported` (or, inside a port trait with a fixed error enum, the port's existing refusing value; 051-log-plan.md stub table), so later tasks can add Linux adapters. **Pure move: no
behaviour change on macOS.**

## 2. Scope

- Ports (in `ocui-core` or the agent/helper `platform/` modules, following app.md):
  `CredentialStore` (Keychain), `HelperLink` (Agent → Helper transport), `HelperInstall`,
  `PowerEvents` (sleep/wake), `TrayUi` (the platform module's main-thread items; the popover-vs-menu choice is task 054's), and a `PlatformCapabilities` value
  saying which features exist (kill switch, Trusted networks, launch at login, hotkey, update check).
- Existing macOS code moves behind `#[cfg(target_os = "macos")]` adapters unchanged.
- Linux stubs behind `#[cfg(target_os = "linux")]` returning `Unsupported` or the port's existing refusing value (no Linux behaviour yet).
- Workspace builds `cargo check --target x86_64-unknown-linux-gnu` for `ocui-core`, `agent`,
  `helper` (stub level; may need host libs, document which).
- `app.md` Layout and Stack updated to name the ports.

## 3. Out of Scope

- Any Linux behaviour (052–054). Any macOS behaviour, UI or wording change.

## 4c. Technical Requirements — Desktop

- Design reference: none (no UI change).
- Platform code: ports above; selection by `cfg`, never by runtime OS detection.
- Threads: unchanged.
- Stored data: Keychain items keep service = bundle id and their account names (unchanged).
- Processes and IPC: XPC transport unchanged; only reached through `HelperLink`.
- OS states: unchanged.
- Accessibility: unchanged.

## 5. Functional Requirements

- NFR-PLAT-004 — full for this task: the refactor leaves macOS behaviour, gate and release unchanged.

## 6. Acceptance Criteria

- Every OS API call (objc2, security-framework, xpc, SMAppService, CoreWLAN, pf, NSWorkspace) sits under `cfg(target_os = "macos")` in a `platform/` adapter; a `grep` over `crates/*/src` outside `platform/` finds none (NFR-PLAT-004).
- Existing tests pass with their assertions unchanged; a test file changes only in `use` paths. The reviewer checks `git diff` on `*tests*` (NFR-PLAT-004).
- New contract tests run each port's macOS adapter and assert the same results as before (Keychain round trip on a throwaway keychain file, scoped to that file (service stays the bundle id, §4c), Helper `ping` over XPC against the test Helper) (NFR-PLAT-004).
- `PlatformCapabilities` on macOS reports every feature present; Settings and the popover show exactly the rows they show today (NFR-PLAT-004).
- `cargo check --target x86_64-unknown-linux-gnu` succeeds for the workspace (stubs).
- macOS no-regression: macOS `make check` is green; `release.yml` macOS jobs, `packaging/*.sh`, `packaging/brew-lock.txt` and the cask are unchanged (`git diff --stat`); no Linux-only crate appears in `cargo tree --target aarch64-apple-darwin`.
- Manual macOS smoke test passes on a `make bundle` build: connect, disconnect, auto-reconnect after Wi-Fi off/on, Keychain credentials, Helper install and uninstall, popover, Settings, hotkey, kill switch toggle.

## 8. Edge Cases

- A port method on the Linux stub is called: returns `Unsupported` (an entry point of ours) or, inside a port trait with a fixed error enum, the stub table's value in 051-log-plan.md; never panics.
- Known limits: the Linux build compiles but does nothing useful until 052–054.
- Known limits: G1's `is_platform_file` exempts any path with a `platform` folder, or a file named `platform.rs`, at any depth, so a new `platform/` folder anywhere is outside the guard (review r1 note; tightening deferred to 054).
- Known limits: G1 rule (b) refuses every `consts` path or `use` except `std`/`core` `::f32`/`::f64` `::consts`; it does not see a `consts` item re-exported under another name by a platform file or another crate, macro arguments, or OS detection by other means.

## 8b. Hostile shapes

- No guard changes: the XPC peer check (NFR-SEC-002) and the fixed command set (NFR-SEC-003)
  move unchanged. Threat: a move silently drops the per-message peer check. Each existing
  refusal test (wrong peer, unknown command, wrong version) keeps running unchanged against the
  moved code; the reviewer confirms none was deleted or weakened.

## 9. Dependencies

- 050 (ADR names the ports and cfg rules).

## 9b. Interactions with merged work

- Task 030.01 xpc.rs (Helper's only unsafe), 036 codesign.rs, 037 instance.rs, 046 dock.rs, 043 popover: moved, not edited; their tests unchanged.
- `deny.toml`: target-gated deps must still pass `cargo deny`.

## 10. Implementation Notes (optional)

- Prefer one `platform/mod.rs` per crate with `#[cfg_attr]`-selected submodules `macos.rs` / `linux.rs`. Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- On main: run the full macOS smoke list above; nothing should look or behave differently.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: Given the moved Helper, When a wrong-uid / wrong-signature peer, unknown command or wrong version arrives, Then each existing refusal test still passes unchanged.
- [ ] State transitions: N/A — no state machine changes.
- [ ] Races: N/A — no new shared state; existing race tests unchanged.
- [ ] Secrets: Given the `CredentialStore` port's value type, When formatted with Debug, Then it prints redacted.
- [ ] Error paths: Given the Linux stub, When each stub item in 051-log-plan.md's stub table is called, Then it returns that row's value (`Unsupported` or the port's refusing value), never panics.

### Desktop

- [ ] Given macOS, When `make check` runs, Then it is green with no test assertion changed.
- [ ] Given each port, When its macOS contract test runs, Then results match the pre-refactor behaviour.
- [ ] Given the source tree, When searching for OS API calls outside `platform/`, Then none are found.
- [ ] Given `cargo tree --target aarch64-apple-darwin` and `x86_64-apple-darwin`, Then no Linux-only crate appears.
- [ ] Given `cargo check --target x86_64-unknown-linux-gnu`, Then it succeeds.
- [ ] Manual macOS smoke test (Section 6 list) passes.

## 14. Spec Reference Summaries (Pre-fetched)

- A8: Linux support must leave the macOS build's behaviour, gate and release unchanged.
- §Architecture: hexagonal — core is OS-neutral; OS code lives only in `platform/` modules.
- NFR-SEC-002/003: XPC Mach service, peer checked on every message; fixed command set, no paths or free-form args.
- NFR-TEST-001: gate = fmt, clippy -D warnings, test, deny on macOS.
