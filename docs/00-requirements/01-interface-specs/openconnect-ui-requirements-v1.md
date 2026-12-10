# OpenConnect UI — requirements

A native macOS menu-bar app, written in Rust, that manages VPN connections made with the
`openconnect` CLI (Homebrew, v9.x). Credentials live in the macOS Keychain, connections recover
on their own, and day-to-day use never needs a terminal.

## Users and scope

- Single user on their own Mac (Apple Silicon and Intel; macOS 13+ for the app's own binaries, and the release's minimum is that of its bundled openconnect, stated in the cask) _(Amended A4, 2026-12-01)_.
- Wraps the installed `openconnect` binary; does not reimplement VPN protocols.
- Supported protocols: everything openconnect supports (`anyconnect`, `gp`, `pulse`, `nc`,
  `f5`, `fortinet`, `array`). AnyConnect/ocserv is the primary target.

## Vocabulary

| Term            | Meaning                                                                              |
| --------------- | ------------------------------------------------------------------------------------ |
| Profile         | One saved VPN endpoint: name, server URL, protocol, username, auth group, options    |
| Agent           | The menu-bar app, runs as the logged-in user                                         |
| Helper          | Privileged daemon (root) that starts and stops `openconnect`                         |
| Session cookie  | Token from `openconnect --authenticate`, reused to reconnect without re-entering MFA |
| Trusted network | A Wi-Fi SSID / network on which the app auto-disconnects or never auto-connects      |

## Architecture

Two Rust binaries in one Cargo workspace, plus a shared crate:

- **`agent`** (user, menu bar): tray icon and menu, settings window, Keychain access,
  notifications, reconnect policy, network/sleep monitoring. No Dock icon
  (`LSUIElement` / accessory activation policy).
- **`helper`** (root, LaunchDaemon): the only component that runs `openconnect`. Accepts
  commands over an XPC Mach service, verifies the peer's UID/code signature on every message, never
  touches the Keychain. _Amended (A1, 2026-11-30)._ Installed and updated by the app on first launch through the macOS administrator prompt
  _(Amended A2, 2026-11-30)_. With the Homebrew cask, installed by `brew install` / `brew upgrade` instead, the app's prompt as fallback _(Amended A7, 2026-12-08)_.
- **`core`** (lib): profile model, IPC protocol (serde, versioned), openconnect argument
  builder, log parser, reconnect state machine. All pure Rust, unit-tested on any OS.

Secrets path: Keychain → agent → XPC → helper → `openconnect` **stdin**
(`--passwd-on-stdin` / `--cookie-on-stdin`). Secrets never appear in argv, env, logs or files.

Candidate crates (to confirm in an ADR): `tray-icon` + `muda` (menu bar), `egui`/`eframe` or
`slint` (settings window), `security-framework` (Keychain), `objc2` family (NSWorkspace sleep/wake,
SMAppService, UserNotifications), `system-configuration` (network change), `tokio`, `serde`,
`toml`, `tracing`.

## Features

### MVP (phase 1)

1. **Menu-bar control** — icon reflects state (disconnected / connecting / connected /
   reconnecting / error). Menu: connect/disconnect per profile, current status line (profile,
   assigned IP, uptime), "Settings…", "View logs", "Quit".
2. **Profiles** — add, edit, delete, duplicate. Stored as TOML in
   `~/Library/Application Support/<app>/profiles.toml` (no secrets in it).
3. **Keychain passwords** — password stored per profile as a generic-password item
   (service = app bundle ID, account = `profile-id:username`). "Remember password" toggle;
   "Forget password" action. Prompt dialog when no password is stored or auth fails.
4. **Connect / disconnect** via the helper, with clean teardown (SIGINT → wait → SIGTERM) so
   routes and DNS are restored.
5. **Auto-reconnect**
   - openconnect's own `--reconnect-timeout` handles short drops.
   - When the process exits unexpectedly: retry with exponential backoff + jitter
     (e.g. 2s → 60s cap), reusing the session cookie first, falling back to full auth.
   - Re-check on network change and on wake from sleep; disconnect cleanly before sleep.
   - Give up after N failures or on auth rejection, and notify.
6. **Server certificate pinning** — on first connect show the fingerprint, store it in the
   profile, pass `--servercert`; warn loudly on mismatch.
7. **Notifications** — connected, disconnected, reconnecting, failed (with reason).
8. **Logs** — rolling log file (secrets redacted), "View logs" opens it; `tracing` levels.

### Phase 2

9. **MFA / TOTP** — prompt for OTP; optionally store a TOTP secret in Keychain and use
   `--token-mode=totp`.
10. **SAML / SSO** — `--external-browser` flow for gateways that require web login.
11. **Launch at login** (`SMAppService.mainApp`) and **connect on launch** per profile.
12. **Trusted networks** — don't auto-connect (or disconnect) on listed SSIDs.
13. **Split tunnel / custom routing** — per-profile vpnc-script path (e.g. `vpn-slice`)
    and extra routes; per-profile DNS override.
14. **Statistics** — bytes in/out, connection history.
15. **Global hotkey** to toggle the default profile.

### Phase 3 (nice to have)

16. Kill switch (pf rules blocking non-tunnel traffic while "connected" is desired).
17. Import profiles from AnyConnect XML / openconnect command lines.
18. Ad-hoc signed app per architecture, published by CI to a GitHub release and the Homebrew tap
    `ofsazib/tap` (cask); updates through `brew upgrade` _(Amended A2, 2026-11-30)_.
19. CLI companion (`ocui connect work`) talking to the same helper.

## Non-functional

- **Security:** helper XPC Mach service, peer check (code signature in release builds, UID in
  dev builds) on every message (_Amended (A1, 2026-11-30)_);
  helper only accepts the fixed command set (no arbitrary args/paths from the agent beyond
  validated profile fields); openconnect path pinned and verified.
- **Reliability:** helper survives agent crashes; agent reattaches to a running session on
  restart.
- **Performance:** idle agent < 30 MB RSS, ~0% CPU.
- **Packaging:** `.app` bundle with embedded helper and LaunchDaemon plist; ad-hoc signing, no
  Developer ID or notarization (no paid Apple Developer account; the Developer ID path in
  `make release` stays unused) _(Amended A2, 2026-11-30)_.

## Build and test

- Rust stable via rustup; `cargo fmt`, `cargo clippy -D warnings`, `cargo test`,
  `cargo deny` (licences/advisories) as the gate.
- **Native toolchain, not Docker:** the agent and helper use macOS-only APIs, so `make check`
  must run on the host (keel `docker_toolchain: false`). `core` stays platform-neutral so most
  logic is tested without macOS.
- Integration test against a local `ocserv` (Docker) for connect / reconnect / cookie reuse.

## Walking skeleton

Workspace with the three crates; agent shows a tray icon with a "Quit" item; helper starts,
listens on its socket and answers `ping`; `core` has the IPC types with a round-trip test;
`make check` runs fmt + clippy + tests on macOS.

## Amendments to v1

| Id  | Date       | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Why                                                                                                                                                                                              | Sections                                                             |
| --- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------- |
| A1  | 2026-11-30 | The Agent–Helper transport is an XPC Mach service (`<bundle id>.helper`); the Helper checks the peer's code signature (release) / UID (dev) on every message, not once per Unix-socket connection                                                                                                                                                                                                                                                                                    | A Unix socket cannot name the sender of a frame: a process sharing the socket passes the check (task 030 Known limit 10); ADR 0012                                                               | §Architecture (`helper`, Secrets path), §Non-functional (Security)   |
| A2  | 2026-11-30 | Distribution without an Apple Developer account: ad-hoc signed app per architecture via CI to a GitHub release and the Homebrew tap `ofsazib/tap` (cask), updates through `brew upgrade` (no Sparkle); the app installs and updates the Helper on first launch through the administrator prompt (no SMAppService); no Developer ID or notarization                                                                                                                                   | No paid Apple Developer account; the official homebrew/cask requires signed and notarized apps; ADR 0013                                                                                         | §Architecture (`helper`), §Features F18, §Non-functional (Packaging) |
| A3  | 2026-12-01 | The Agent's windows and menu share one modern macOS style: a Settings window with sidebar navigation and grouped rows, a light/dark theme that follows the macOS appearance live, and a menu-bar popover with a status card in place of the native menu. Look only: no action, keyboard shortcut or accessibility label is lost                                                                                                                                                      | The default egui look and the plain native menu read as dated; a status card shows the Connection state at a glance                                                                              | §F1, §Non-functional (usability)                                     |
| A4  | 2026-12-01 | Minimum macOS follows the bundled openconnect: the release app's minimum is the highest minos of its bundled openconnect tree (at least 13); the cask states it per architecture                                                                                                                                                                                                                                                                                                     | Homebrew bottles of openconnect's dependencies exist only for macOS 14+ (Apple Silicon) and are built from source on the oldest Intel runner (task 034 P1); approved by the developer 2026-12-01 | §Users and scope                                                     |
| A5  | 2026-12-06 | Visual refresh of A3's style: larger type (body text at least 15 pt, titles 22–24 pt), a dark-first palette that still follows the macOS appearance live (light variant derived from the same tokens), cards for the connection summary, Profile rows with status dots, credentials shown as "In Keychain", a monospace face for hosts, timers and fingerprints; design reference: the OpenConnect UI redesign canvas. Look only: no action, shortcut or accessibility label is lost | The A3 look still read as dated and the type was too small                                                                                                                                       | §F1, §Non-functional (usability)                                     |
| A6  | 2026-12-06 | Window life cycle: while any Agent window is open the app shows a Dock icon (activation policy regular); closing the last window removes it (accessory) and the Agent keeps running in the menu bar; Quit is only from the popover or the Dock menu. Adding a Profile keeps the Settings window open, in front, with the new Profile selected                                                                                                                                        | The Settings window vanished after adding a Profile and could only be reached again from the menu bar                                                                                            | §F1, §F2                                                             |
| A7  | 2026-12-08 | With the Homebrew cask, `brew install` and `brew upgrade` install the Helper through the cask's postflight as root (sudo prompt in the terminal), running the bundle's own `Contents/Resources/helper/install.sh`; the app's first-launch administrator prompt stays as the fallback (zip/DMG installs, cask step skipped or failed); the cask needs sudo rights to install                                                                                                          | Upgrades left no Helper until the next launch (no Tunnel, kill switch off); SMAppService needs Developer ID (ADR 0013)                                                                           | §Architecture (`helper`), §Features F18, §Non-functional (Packaging) |
| A8  | 2026-12-10 | Linux build for Ubuntu 24.04 x86_64 with the core feature set: Profiles, credentials in the Secret Service (libsecret), connect/disconnect/auto-reconnect through the Helper, Session cookie reuse, Server fingerprint, OTP/TOTP, notifications and logs. The tray is a native libappindicator menu with the popover's actions; egui windows unchanged. Kill switch, Trusted networks, launch at login, global hotkey and update check stay macOS-only and are hidden on Linux. The Helper is a root systemd service (transport per the task 050 ADR, peer uid checked on every message); openconnect comes from Ubuntu's apt package, pinned at `/usr/sbin/openconnect`. Distribution: a `.deb` on the GitHub release, later a signed apt repository on GitHub Pages. The macOS build's behaviour, gate and release do not change | Users asked for Ubuntu; approved by the developer 2026-12-10 | §Users and scope, §Architecture (`helper`), §Non-functional (Platform, Security, Packaging) |
