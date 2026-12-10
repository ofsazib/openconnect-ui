# Architecture — OpenConnect UI

Style: **hexagonal**. Patterns: ports and adapters, state machine, message passing.

One Cargo workspace: crates/core (OS-neutral domain: Profile, Connection state machine, Reconnect policy, IPC messages, openconnect argument builder and log parser), crates/agent (menu-bar app: tray-icon + muda, egui windows, macOS adapters in platform/), crates/helper (root LaunchDaemon that owns the Tunnel), crates/cli (the ocui command-line companion: Helper status/disconnect, connects through the Agent's control socket). OS services (Keychain, launchd (the Helper installed through the administrator prompt, task 029), notifications, network change, sleep/wake, the openconnect process) are ports owned by core/agent and implemented in platform/; logic is tested against fakes. Logs stay local (rolling tracing file, secrets redacted); no telemetry.

This file is the map every task follows. `/keel-init` fills the sections below from the interview;
keep it short and change it only with an ADR in `docs/01-technical-specs/01-architecture/decisions/`.

## Components

- `app` (`.`, desktop) — Rust native desktop / menu-bar app (macOS first): tray-icon + muda, egui windows, objc2 AppKit interop, security-framework Keychain, tokio; .app bundle, codesign + notarytool. Layout and layering: `docs/01-technical-specs/07-coding-standards/app.md`.

## Boundaries and dependencies

```text
crates/core     ← no OS crates, #![forbid(unsafe_code)]
  profile/      Profile model, field types (incl. Server fingerprint), profiles.toml codec and store
  settings/     settings.toml codec and store (Default Profile, Connect on launch, Trusted networks, toggle shortcut, Show in Dock)
  trust         the Trusted network rule and the Wi-Fi / Location ports, pure
  launch        the connect-on-launch rule, pure
  logging/      level, log paths, daily rolling file writer, subscriber setup
  redact        SecretString/SecretBox re-exports, Redacted<T>
  domain/       Connection state, Reconnect policy
  ipc/          versioned, length-prefixed serde messages (Agent ⇄ Helper)
  tunnel        the Helper's Tunnel state machine (Idle → Starting → Running → Stopping → Exited/Idle/Suspended; Suspended → Starting or Idle; Idle/Exited/Suspended → Probing → Idle for a fingerprint probe), pure
  openconnect/  argument builder (never takes a secret) and output/log parser
  credentials/  the Keychain port (`CredentialStore`), `Password`, the account-name rule, an in-memory fake
  login_item    the login-item port (`LoginItem`), SMAppService status and error kinds, the worker rules
  platform      PlatformCapabilities, Unsupported (task 051)
  ports/        traits: Notifier (`ocui_core::notify::Notifier`, task 015), TunnelRunner, Clock (sleep/wake and network change: the Agent's `runtime::system::SystemMonitor`, task 014)
crates/agent    → core          (user process, main-thread event loop; runs the pinned openconnect --authenticate as the user for SSO, task 020)
  ui/           tray + egui popover (ADR 0017), egui windows, rendered from one state value
  runtime/      tokio tasks: Helper client, Reconnect policy driver, event fan-in
  platform/     macOS adapters for the ports (security-framework, objc2 incl. ServiceManagement, SystemConfiguration); Linux stubs (task 051)
crates/helper   → core          (root LaunchDaemon)
  server/       XPC listener (per-message peer check); command dispatch
  platform/     TunnelRunner adapter: spawns pinned openconnect, writes secrets to stdin, signals; macOS-only modules (pf, state file, installed-by record, removal, copy install) with Linux stubs and the start gate (task 051)
crates/cli      → agent, core   (the ocui command-line companion, user process; ADR 0014)
```

- `agent` and `helper` never depend on each other; they share only `ocui_core::ipc` (the `crates/core` package `ocui-core`).
- `cli` imports from the `agent` library its Helper transport (`runtime::link::HelperEndpoint`, `runtime::helper_client`) and `runtime::run_off_main` (ADR 0014); `agent` cannot depend on `cli` (Cargo refuses the cycle), and `tests/build_config.rs` allows `cli`'s normal dependency on `agent` with no feature as the one `agent` dependent besides the Agent's own dev self-entry.
- Only `platform/` modules touch the OS; everything else is tested against fakes of `core::ports`.
- The Helper never reads the Keychain or a config file the Agent writes; it gets one validated
  command at a time.

## Data

- `profiles.toml` in `~/Library/Application Support/<bundle id>/` — owned by the Agent; versioned
  serde (schema_version 5; the v1 → v2 migration adds `auth`, task 020; v2 → v3 adds `routing`,
  task 025; v3 → v4 adds `dns`, task 026; v4 → v5 adds `kill_switch` and `allow_lan`, task 032) with a migration per old
  version; written atomically; no secrets.
- `reconnect.toml` in the same directory — owned by the Agent; the Reconnect policy's
  cancelled-drop marker (a Profile id and a drop time); versioned serde; written atomically; no
  secrets.
- `settings.toml` in the same directory — owned by the Agent; the app settings (the Default
  Profile id and Connect on launch, task 022; the trusted Wi-Fi names and `disconnect_on_trusted`,
  task 023; the toggle shortcut, task 024; `show_in_dock`, task 046); versioned serde (schema_version 4, a migration per old version); written atomically, mode 0600; no secrets; the
  Wi-Fi names are personal data and are never logged.
- `history.jsonl` in the same directory — owned by the Agent; past sessions (Profile id, start,
  end, bytes in/out, end kind), one JSON object per line after a `{"version":1}` header; at most
  200 sessions and 90 days; rewritten atomically; 0600; no secrets, no IP, server, username or
  SSID (task 027).
- `agent.sock` in the same directory — the Agent's control socket for `ocui` (task 036), mode
  0600; removed at quit when it is still the one the Agent bound, replaced at start by the
  stale-socket rule; no file content, no secrets cross it.
- `agent.lock` in the same directory — empty, mode 0600; the Agent holds an exclusive flock on it
  for its lifetime (task 037: one Agent per user); never written.
- `killswitch.toml` in `/Library/Application Support/<bundle id>/` (dir 0700 root:wheel, shared
  with task 029) — owned by the Helper (root:wheel 0600); the active kill switch's Profile id,
  host, gateways, port, `allow_lan`, pf token and boot id (task 032); no secrets.
- Keychain generic-password items (service = bundle id): VPN password, TOTP secret, Session cookie
  — owned by the Agent; removed by "Forget password" or Profile deletion.
- Logs in `~/Library/Logs/<bundle id>/` (Agent) and a root-owned log for the Helper; rolling, a few
  days kept; secrets redacted by type.
- No database, no sync, no telemetry.

## Cross-cutting

- **Auth:** none of its own; the VPN gateway authenticates. The Helper authorizes the Agent by
  peer UID (and code signature in release builds).
- **Errors:** `thiserror` enums in `core`, `anyhow` at binary edges; IPC replies carry a typed
  error code, never a secret or raw openconnect output containing one.
- **Logging:** `tracing`, structured fields, local files only.
- **Config and secrets:** see _Data_; secrets as `SecretString`, reach openconnect only on stdin.
- **Background work:** tokio runtime owned by each binary's `main`; nothing blocks the Agent's
  main thread.
- **OS events:** network change and sleep/wake arrive through the Agent's `runtime::system::SystemMonitor` port (adapters `platform::power`, `platform::network`) and feed the Reconnect policy driver as `SystemEvent` messages (task 014).

## Security

Threat model: `docs/01-technical-specs/05-security/threat-model.md`. Invariants: `AGENTS.md` → _Non-negotiable invariants_.
