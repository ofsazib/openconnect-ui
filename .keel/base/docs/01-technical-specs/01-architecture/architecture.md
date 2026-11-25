# Architecture — OpenConnect UI

Style: **hexagonal**. Patterns: ports and adapters, state machine, message passing.

One Cargo workspace: crates/core (OS-neutral domain: Profile, Connection state machine, Reconnect policy, IPC messages, openconnect argument builder and log parser), crates/agent (menu-bar app: tray-icon + muda, eframe/egui windows, macOS adapters in platform/), crates/helper (root LaunchDaemon that owns the Tunnel). OS services (Keychain, launchd/SMAppService, notifications, network change, sleep/wake, the openconnect process) are ports owned by core/agent and implemented in platform/; logic is tested against fakes. Logs stay local (rolling tracing file, secrets redacted); no telemetry.

This file is the map every task follows. `/keel-init` fills the sections below from the interview;
keep it short and change it only with an ADR in `docs/01-technical-specs/01-architecture/decisions/`.

## Components

- `app` (`.`, desktop) — Rust native desktop / menu-bar app (macOS first): tray-icon + muda, eframe/egui windows, objc2 AppKit interop, security-framework Keychain, tokio; .app bundle, codesign + notarytool. Layout and layering: `docs/01-technical-specs/07-coding-standards/app.md`.

## Boundaries and dependencies

<Which module may import which; where I/O lives; what is shared and what never is.>

## Data

<Stores, ownership per module, migrations, retention.>

## Cross-cutting

<Auth and sessions, errors, logging/tracing, configuration and secrets, background jobs, caching.>

## Security

Threat model: `docs/01-technical-specs/05-security/threat-model.md`. Invariants: `AGENTS.md` → _Non-negotiable invariants_.
