# OpenConnect UI — technical specification v01

Interface spec: `docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md`.
Architecture map: `architecture.md`. Threat model: `../05-security/threat-model.md`.

## 1. Stack

- Rust stable (pinned in `rust-toolchain.toml`), one Cargo workspace.
- Menu bar: `tray-icon` with an egui popover window (ADR 0017). Windows: `egui` with `egui-winit` + `egui-wgpu` on the Agent's winit loop (ADR 0005).
- macOS interop: `objc2` family (AppKit, Foundation, ServiceManagement, UserNotifications),
  `security-framework` (Keychain), `system-configuration` (network change).
- Async: `tokio`. Config/IPC: `serde` + `toml`. Logs: `tracing` with a rolling file appender.
- VPN: the installed `openconnect` v9.x CLI (Homebrew).

## 2. Components

One keel component, `app` (`.`, pack `rust-desktop`), holding four shipped crates (see `architecture.md`):
`core` (OS-neutral), `agent` (menu-bar app, user), `helper` (LaunchDaemon, root), `cli` (the `ocui` command-line companion, user; task 036). ADR 0001.

## 3. Contract

No HTTP API. The internal contracts are the Agent ⇄ Helper IPC in `core::ipc` and the ocui ⇄ Agent control socket in `core::control` (task 036, same framing, its own versioned message set). The Agent ⇄ Helper IPC: length-prefixed
serde frames, a protocol version in the first message, a fixed command set
(e.g. `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`), typed replies and events.

## 4. Data

`profiles.toml`, the Reconnect policy's `reconnect.toml`, the app settings' `settings.toml` and the session history `history.jsonl` (Application Support), Keychain items, local logs. No database. Details in
`architecture.md` → _Data_.

## 5. Infra and environments

None. Builds and gates run on the developer's Mac and on GitHub Actions `macos-latest`. Release
artifacts (signed, notarized DMG) are produced by a human or a release job (p03).

## 6. Invariants

Baseline: authz-deny-by-default, validate-at-boundary, no-pii-in-logs, no-secrets-in-code,
secure-storage. Project rules: _Helper command set_, _VPN credentials only in the Keychain_.
Full text in `AGENTS.md`.

## 7. Non-functional

- macOS 13+ for the app's own binaries, Apple Silicon and Intel; a release's minimum is the highest minos of its bundled openconnect, stated per architecture in the cask (interface spec A4, 2026-12-01).
- Idle Agent < 30 MB RSS, ~0 % CPU.
- Helper survives Agent crashes; Agent reattaches on restart.
- No telemetry; everything stays on the Mac.

## 8. Testing

- `make check`: fmt, clippy `-D warnings`, `cargo check` (host and `x86_64-apple-darwin`), nextest + doctests under `cargo llvm-cov`
  (80 % lines, `platform/` and `main.rs` excluded), security (gitleaks, cargo audit, cargo deny,
  osv-scanner, semgrep). Host toolchain, no Docker.
- `make perf` (human-run, not in `check`): idle budget of the bundled Agent (peak RSS < 30 MB,
  mean CPU ≤ 0.5 % over 60 s after a 30 s settle).
- `make it` (separate, not in `check`): starts `ocserv` in Docker and drives the Helper against it
  for connect, reconnect and Session cookie reuse; needs Docker and root. ADR 0003.
