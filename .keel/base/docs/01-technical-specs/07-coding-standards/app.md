# Coding standards — app (`.`)

Read `docs/01-technical-specs/07-coding-standards/general.md` first; the language baseline below applies. This file describes app
**as it is built**; a task that changes a rule here updates it in the same change, and a new
library or pattern needs an ADR in `docs/01-technical-specs/01-architecture/decisions/`.

## Stack

A native desktop app in one Cargo workspace, macOS first: `tray-icon` + `muda` for the
menu-bar item and its menus, `eframe`/`egui` for windows (Slint is the alternative when the
windows need a declarative UI or a designer workflow; a webview UI such as Tauri is a different
stack and needs its own pack), the `objc2` crates (`objc2-app-kit`, `objc2-foundation`, …) for
AppKit and Foundation calls the cross-platform crates don't cover, `security-framework` for the
Keychain, tokio for async work, `tracing` for logs, serde for config and messages. Packaging:
a `.app` bundle (cargo-bundle or a script), `codesign` with the hardened runtime, `notarytool`.
The toolchain runs on macOS itself (`process.docker_toolchain: false`): AppKit, codesign and
notarytool don't exist in a Linux container.

## Layout

```text
./
  Cargo.toml                 workspace: members, [workspace.dependencies], [workspace.lints]
  rust-toolchain.toml        pinned stable toolchain
  deny.toml                  licence allow-list, bans, advisory and source policy
  crates/core/               OS-neutral library: domain types, state machines, config, IPC messages, parsers
  crates/<app>/              the binary: main.rs (event loop on the main thread), ui/ (tray, menus, windows),
                             platform/ (the only place with OS-specific code), runtime/ (tokio tasks, workers)
  crates/<helper>/           optional privileged helper or background agent: its own binary, same core crate
  packaging/                 Info.plist template, entitlements, icons, launchd plists, bundle/sign/notarize scripts
```

## Rules

- **Thin platform module.** Every OS call (AppKit, Keychain, launchd, notifications, network
  reachability, sleep/wake) lives in `platform/`, behind a trait the rest of the app owns
  (`trait Keychain`, `trait Notifier`, …). `core` never depends on a platform crate and its tests
  run on any OS; app logic is tested against fakes of those traits. Platform-specific items are
  gated with `#[cfg(target_os = "macos")]` in `platform/` only, with a compile-time stub or error
  for other targets, so `cargo check` on another OS still explains what is missing.
- **Main thread.** On macOS the event loop runs on the main thread, and AppKit objects, the tray
  icon and its menus are created and touched only there — the tray icon after the loop has
  started (with winit, at `StartCause::Init` at the earliest). Code that needs the main thread
  takes `objc2::MainThreadMarker` (or runs through the event-loop proxy), never assumes it.
- **Never block the UI thread.** I/O, IPC, subprocesses, Keychain prompts and anything that can
  take more than a frame run on the tokio runtime (owned by `main`, on its own threads) or
  `spawn_blocking`; results come back as messages through the event-loop proxy or a channel the
  UI drains each frame. No `block_on` on the main thread after start-up.
- **One state model.** UI state (menu items enabled/checked, icon, window contents) is derived
  from one state value updated by messages; the tray and windows render from it. Transitions are
  tested on the state model, not by driving the UI.
- **Menu-bar app.** `LSUIElement = true` in Info.plist (no Dock icon) or the accessory
  activation policy; a single instance (a second launch hands over to the first and exits);
  "Quit" always present and exits cleanly (stops workers, closes the IPC socket, restores what
  the app changed).
- **Config and data** in the platform's directories (`~/Library/Application Support/<bundle id>/`
  via the `directories` crate), as versioned serde files with a migration for each old version;
  written atomically (temp file + rename). No secrets in them.
- **Keychain.** Secrets only in the Keychain through `security-framework`: generic-password items
  with service = the bundle id and a stable account name; read only when needed, held as
  `SecretString`, never cached to disk; a missing or denied item is a normal, handled state.
- **No secrets in argv or env.** A secret passed to a child process goes over its stdin or a
  pipe, never as an argument or environment variable (both are visible to other processes and
  crash reports).

## Privileged helper and IPC

When work needs root (a network tunnel, routes, a system daemon), it goes in a separate helper
binary, never the UI app:

- The helper is a LaunchDaemon installed through `SMAppService` (or an installer that asks for
  admin rights in development builds); it never shows UI and never reads the Keychain — the app
  sends it only what one operation needs.
- They talk over a Unix domain socket in a root-owned directory, mode `0600`/`0660` with a
  dedicated group; on every connection the helper checks the peer with `getpeereid` /
  `LOCAL_PEERCRED` (uid) and, for release builds, the peer's code signature (team id and
  bundle id through the Security framework's code-signing APIs).
- Messages are serde types in `core`, length-prefixed, with a protocol version in the first
  message; an unknown version, an oversize frame or an unknown command closes the connection.
  The helper accepts only its fixed command set with validated fields — never a path, a program
  or free-form arguments from the app.
- Each side survives the other restarting: the app reconnects with backoff and asks for the
  current state; the helper keeps running when the app quits.

## Packaging and release

`make bundle` builds a launchable `.app` (ad-hoc signed) from the release build; `make sign`
signs it inside-out with the Developer ID certificate, `--options runtime` and the entitlements in
`packaging/`; `make notarize` submits it with `xcrun notarytool submit --wait` and staples
the ticket. Bundle id, version and build number come from one place (the workspace version plus
a build number). `sign` and `notarize` need release credentials (a keychain profile, never a
password in the Makefile or env) and run only by a human or the release job; none of them is
part of `check`.

## Security

- The hardened runtime stays on; each entitlement in `packaging/` has a comment saying why it is
  needed; no `com.apple.security.cs.disable-library-validation` or `allow-unsigned-executable-memory`
  without an ADR.
- Any external program the app or helper runs is found at a pinned absolute path, checked
  (owner, permissions, signature where it has one) before use, and run with `Command` and an
  argument list — never through a shell.
- URL schemes, files opened with the app and IPC messages are external input: parsed into types
  and validated before use.
- Logs go to a rolling file in `~/Library/Logs/<bundle id>/` with secrets redacted by type (see
  the baseline's _Secrets_), not by string search.

## Tests

`core` has the bulk of the tests (state machines, parsers, message round trips with proptest);
the app's logic is tested through fakes of the platform traits; `platform/` has a few
`#[cfg(target_os = "macos")]` tests that touch the real OS where it is safe (a Keychain item under
a test-only service name, removed after). Coverage 80 % lines, with `platform/` and `main.rs`
excluded from the gate (`--ignore-filename-regex`) and kept thin enough that review can check
them by reading.

## Rust baseline (all Rust components)

- **Toolchain.** `rust-toolchain.toml` pins the stable channel to an exact version with `rustfmt` and `clippy`; the workspace sets `rust-version` (the MSRV), and CI builds with that pinned toolchain. Bumping it is its own change.
- **Workspace.** One Cargo workspace (`resolver = "3"`, or the edition default); shared versions in `[workspace.dependencies]` and members take them with `dep = { workspace = true }`; shared `[workspace.package]` (edition, rust-version, license) and `[workspace.lints]` inherited by every member with `lints.workspace = true`. `Cargo.lock` is committed.
- **Lints.** `cargo clippy --all-targets --all-features -- -D warnings` is clean. `[workspace.lints.clippy]` turns on `pedantic` at warn, plus `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro`, `print_stdout` and `undocumented_unsafe_blocks`; a pedantic lint the project turns off is listed there with a reason. An `#[allow(...)]` sits on the smallest item and has a `// reason:` comment (or `#[expect(..., reason = "...")]`).
- **Errors.** Library crates return typed errors (`thiserror`, one enum per module boundary, no `Box<dyn Error>` in public APIs); binaries add context at the edge with `anyhow` (`.context("…")`). No `unwrap`/`expect` outside tests, except an invariant the code proves, written `expect("<why this cannot fail>")` with the lint allowed on that line and the reason. No `panic!` for expected failures.
- **`unsafe`.** Only where a safe API can't do it, as small as possible, each block with a `// SAFETY:` comment saying which invariants hold and why; crates without FFI set `#![forbid(unsafe_code)]`. A diff that adds or changes `unsafe` is flagged for review in the PR description.
- **Logging.** `tracing` everywhere (no `println!`/`eprintln!` outside the CLI's own output); one subscriber set up in `main`; structured fields, not formatted strings; spans around operations that cross threads or processes.
- **Secrets.** Held as `secrecy::SecretString` / `SecretBox` (zeroized on drop); never in `Debug`, `Display`, logs, error messages, panics, argv or environment variables. A type that holds one implements `Debug` by hand with the field redacted.
- **Features.** Cargo features are additive (no feature removes behaviour); default features stay minimal; `cargo check --all-features` and `--no-default-features` both build in `check`. Dependencies take `default-features = false` and name what they use when the default set pulls in more than needed.
- **Async.** One runtime (tokio) owned by the binary; libraries are runtime-agnostic where they can be; no blocking call (`std::fs`, `std::thread::sleep`, a mutex held across `.await`) inside async code — use `spawn_blocking` or the async API.
- **API shape.** Public items documented (`missing_docs` warn in libs); newtypes for ids and units; `#[non_exhaustive]` on public enums and structs that will grow; no `pub` fields that bypass an invariant.
- **Dependencies.** Each new crate has a reason in the PR and passes `cargo deny` (licences, advisories, bans, sources: crates.io only unless an ADR says otherwise); no `*` or git dependencies.
- **Licences:** MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0 or MPL-2.0 (in `deny.toml`); anything else needs an ADR.
