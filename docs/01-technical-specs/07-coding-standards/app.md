# Coding standards — app (`.`)

Read `docs/01-technical-specs/07-coding-standards/general.md` first; the language baseline below applies. This file describes app
**as it is built**; a task that changes a rule here updates it in the same change, and a new
library or pattern needs an ADR in `docs/01-technical-specs/01-architecture/decisions/`.

## Stack

A native desktop app in one Cargo workspace, macOS first: `tray-icon` + `muda` for the
menu-bar item and its menus, `egui` for windows (`egui-winit` + `egui-wgpu` on the Agent's
own winit loop, ADR 0005; `eframe` owns its loop, so the Agent doesn't use it) (Slint is the
alternative when the windows need a declarative UI or a designer workflow; a webview UI such as Tauri is a different
stack and needs its own pack), the `objc2` crates (`objc2-app-kit`, `objc2-foundation`, …) for
AppKit and Foundation calls the cross-platform crates don't cover, `security-framework` for the
Keychain, tokio for async work, `tracing` for logs, serde for config and messages, `global-hotkey`
for the toggle shortcut (Carbon `RegisterEventHotKey`, no Accessibility permission; task 024,
ADR 0011). Packaging:
a `.app` bundle (`packaging/bundle.sh`), `codesign` with the hardened runtime, `notarytool`.
The toolchain runs on macOS itself (`process.docker_toolchain: false`): AppKit, codesign and
notarytool don't exist in a Linux container.

## Layout

```text
./
  Cargo.toml                 workspace: members, [workspace.dependencies], [workspace.lints]
  rust-toolchain.toml        pinned stable toolchain, with the aarch64-apple-darwin and x86_64-apple-darwin targets
  .cargo/config.toml         MACOSX_DEPLOYMENT_TARGET = 13.0 (forced) for every build
  deny.toml                  licence allow-list, bans, advisory and source policy
  crates/core/               OS-neutral library: domain types, state machines (incl. the menu, Settings, password prompt and OTP dialog view models, the TOTP auto-answer state and the Helper install model `helper_setup`), config, IPC messages, parsers, the TOTP code generator, the traffic counters, the session history, the global hotkey's shortcut type, toggle rule and debounce, and the single-instance claim loop (instance, task 037)
                             (package `ocui-core`, imported as `ocui_core`: a crate named `core` would shadow Rust's own)
  crates/agent/              the menu-bar binary + lib: main.rs (event loop on the main thread), cli.rs, ui/ (tray, menus, windows),
                             instance.rs (start: the lock or the hand-over, task 037), platform/ (the only place with OS-specific code; codesign.rs: control-socket peer audit token and SecCode check, task 036; instance.rs: the agent.lock flock and the not-responding alert, task 037; reopen.rs: the kAEReopenApplication handler, ADR 0016, task 037), runtime/ (tokio tasks, Helper client over link.rs's HelperEndpoint, control.rs: the Agent control socket server, task 036; handover.rs: the second launch's Activate client, task 037),
                             keys.rs (the toggle shortcut's key tables for winit, muda and global-hotkey; task 024)
  crates/helper/             the Helper binary + lib: main.rs, cli.rs, server/ (listener, connection, signature, xpc), tunnel/ (the Tunnel actor), platform/ (incl. codesign: audit token and SecCode check, task 030; xpc.rs: libxpc, the Helper's only unsafe, task 030.01; copy_check and copy_install: the openconnect copy, task 031)
  crates/cli/                 the ocui command-line companion (package cli, task 036): args.rs (clap), run.rs, helper.rs (Status and Disconnect over the agent library's HelperEndpoint), app_link.rs (the Agent control-socket client), output.rs
  crates/test-support/       dev-only: capture_logs() for log assertions, the fake-openconnect binary and its FakeDir fixture (package ocui-test-support)
  crates/it/                 test-only, its own workspace (not built by make check): the make it ocserv client (package ocui-it)
  tests/it/                  make it fixtures: ocserv Dockerfile and conf, the fixture user, kill-openconnect.sh
  packaging/                 bundle.sh, bundle-id.sh, app-meta.sh, check-bundle.sh, sign.sh, notarize.sh, dmg.sh, release.sh, check-release.sh, lib.sh, helper-install.sh, app-helper-install.sh, app-helper-uninstall.sh, vpnc-wrapper.sh, bundle-openconnect.sh, bundled-licences.txt, bundled-imports.txt, bundled-paths.txt, third-party-header.md, entitlements (incl. openconnect.entitlements), icon-1024.png
  scripts/                   check-tools.sh, check-workers.sh, check-x86.sh, app-test.sh, app-related.mjs, app-security.sh, app-perf.sh, it.sh,
                             tests/ (node --test) (plus the workflow scripts)
  tools.versions             pinned host-tool versions, read by the Makefile and scripts/check-tools.sh
  .config/nextest.toml       nextest profile (JUnit output)
  bacon.toml                 the make dev job
  clippy.toml                test code may unwrap/expect/panic; doc idents
  .cargo/audit.toml, osv-scanner.toml   the scanners' advisory exceptions (closed lists, each with its reason;
                                        each excepted crate is in deny.toml [bans] deny: in the macOS graph it fails make security)
```

## Ignore rules

`.gitignore`: `/target/`, `/crates/it/target/`, `/.security-db/`, `/.test-evidence*`, `*.profraw`, `.DS_Store`.

## Heavy-run lock

The targets that take `scripts/heavy-lock.sh`: `check`, `test`, `test-related` (closed list); `test` and
`test-related` skip it when `HEAVY_LOCK_HELD` is set (inside `check`).
`test-related` selects the workspace members the diff touches plus every member that depends on them
through a cargo dependency or a `[package.metadata.app] test-uses-bins` entry (a member whose tests run
another member's binary).
`TEST_WORKERS` is `0` (serial) or a whole number up to this host's cap (cores minus the reserve in
`.claude/PARALLEL.md`); in a parallel worktree a value that is not a whole number stops make
(`scripts/check-workers.sh`).

## Rules

- **Thin platform module.** Every OS call (AppKit, Keychain, launchd, notifications, network
  reachability, sleep/wake) lives in `platform/`, behind a trait the rest of the app owns
  (`ocui_core::credentials::CredentialStore`, `ocui_core::notify::Notifier`, …). `core` never depends on a platform crate and its tests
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
  activation policy; a single instance (task 037: an exclusive non-blocking flock on agent.lock in the data directory, taken before start-up; a second launch sends Activate to the first over the control socket and exits 0, or shows "OpenConnect UI is already running but not responding" and exits 1 when no Activated comes within 2 s; a LaunchServices reopen of the running app (double-click, open -a) opens its menu through a kAEReopenApplication handler);
  "Quit" always present and exits cleanly (stops workers, closes the IPC socket, restores what
  the app changed).
- **Config and data** in the platform's directories (`~/Library/Application Support/<bundle id>/`,
  from `$HOME` in the Agent's `platform/` module), as versioned serde files with a migration for each old version;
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

- The helper is a LaunchDaemon the app installs, updates and removes through the macOS
  administrator prompt (`/usr/bin/osascript -e 'do shell script … with administrator privileges'`
  running the bundled `Contents/Resources/helper/install.sh <uid>` / `uninstall.sh`, which exec
  the bundled copy of `packaging/helper-install.sh`; task 029, ADR 0013); `make helper-install`
  runs the same script with sudo. It never shows UI and never reads the Keychain — the app
  sends it only what one operation needs.
- They talk over the XPC Mach service `<bundle id>.helper` (task 030.01, ADR 0012): each frame is a dictionary with exactly one key `data` holding one encoded frame (1..=65 540 bytes); a team-id build sets 030's requirement with `xpc_connection_set_peer_code_signing_requirement` on each accepted connection before it is resumed (a non-zero return cancels it), and every build checks each message's audit-token euid against the allowed uid; a refused message is dropped and the connection cancelled. A dev build (empty team id) also serves the Unix socket below until task 030.02; a team-id build creates no socket directory and binds no socket.
  The dev-build socket: a Unix domain socket owned by the allowed user with mode `0600`, in a
  root:wheel `0755` directory the helper creates and checks at start; on every connection the helper checks the peer with `getpeereid` /
  `LOCAL_PEERCRED` (uid) and then, in a Helper built with `[workspace.metadata.app] team-id` set (task 030), the peer's code signature: its audit token (`LOCAL_PEERTOKEN`) → `SecCodeCopyGuestWithAttributes` → `SecCodeCheckValidity` against `anchor apple generic and certificate leaf[subject.OU] = "<team id>" and (identifier "<bundle id>" or identifier "<bundle id>.cli")`, within 2 s, at most 4 checks at once (a peer still waiting for one at 2 s is refused); the token is read at accept, before the wait for a check, and read again before each frame sent before `Subscribe` is handled and before each write to a subscribed connection (the only handles `serve_subscriber` holds are a read-only `Reader` and the `Writer` whose one write re-checks; a frame sent after `Subscribe` is answered only with an error, by that write): a token other than the checked one gets `PeerRejected` and the connection closes. After the accept-time check the Helper cannot tell which process on the client side sends or reads a frame: the token names the socket's last user, so the re-read catches only another process that uses write/send-family or recv-family calls on the socket; a peer that execs an allowed binary before the accept-time read, a `sendfile(2)` writer and a reader that waits with `select`/`poll` pass (task 030 Known limit 10). Task 030.01 replaces this check for release builds: a team-id build serves only the XPC Mach service above (per-message audit token and libxpc's code-signing requirement) and binds no socket; a Helper built with an empty team id logs `signature check disabled: dev build` once and checks the uid only. `clippy.toml` refuses these pid and path lookups: every call of `GuestAttributes::set_pid`, `GuestAttributes::set_other`, `UCred::pid`, `SecStaticCode::from_path` and `SecCode::path`, and `sockopt::LocalPeerPid` where it is imported or named as a type.
- Messages are serde types in `core`, length-prefixed, with a protocol version in the first
  message; an unknown version, an oversize frame or an unknown command gets its typed `IpcError`
  reply and closes the connection; on the dev-build socket, a peer of another UID gets `PeerRejected` before anything is read; over XPC, a message from another UID, or (team-id build) one libxpc's code-signing requirement refuses, is dropped and the connection cancelled with no reply (task 030.01, D14).
  The helper accepts only its fixed command set with validated fields — never a path, a program
  or free-form arguments from the app. A command the Helper refuses for the Tunnel's state
  (`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`, `Busy`, `NotAwaitingOtp`, `KillSwitchFailed` (task 032)) gets `Refused` and
  the connection stays open. `Subscribe` turns the connection into a one-way stream of
  `StateChanged` events (the current state first), `CookieIssued` events (task 008), `OtpRequested` events (task 018) and `KillSwitchChanged` events (task 032; `Active`, `Inactive` or `Degraded`; after the first state only when not `Inactive`); at most 4
  subscribers (`TooManySubscribers`), one more than 64 events behind gets `Lagged`; any frame
  after it is refused and the connection closed. openconnect runs with an empty environment plus
  `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, `STDBUF1=L` and `LC_ALL=C` (task 018: its messages in the C locale), plus the Profile's `OCUI_ROUTING_MODE`, `OCUI_INCLUDE_<n>`, `OCUI_EXTRA_<n>` (task 025), `OCUI_DNS_MODE`, `OCUI_DNS_<n>` and `OCUI_SEARCH_<n>` (task 026; `ocui_core::openconnect::ProfileEnv`), its own process group, the password or
  Session cookie on stdin; a cookie run's stdin is then closed, a password run's stays open for one OTP answer and is closed after it, at teardown or at exit (task 018); teardown is SIGINT → 10 s → SIGTERM → 5 s → SIGKILL to that child only; `Suspend` sends SIGHUP → 5 s → SIGTERM → 5 s → SIGKILL, and `Kick` one SIGUSR2 (at most one per 2 s), to that child only (task 014).
  `ProbeFingerprint` (task 013) runs openconnect with no secret flag, the never-matching
  `--servercert` (`PROBE_PIN`) and its stdin closed unwritten, holds the Tunnel slot until it ends
  (20 s deadline from the spawn; a `Connect` or second probe meanwhile gets `Busy`; `Suspend`,
  `Kick` and `Disconnect` get `NotConnected`), then SIGKILLs its child if still unreaped.
- The Helper runs openconnect only from the root-owned copy
  `/Library/PrivilegedHelperTools/<bundle id>/openconnect/` (`bin/openconnect`, `lib/*.dylib`,
  `etc/vpnc-script`, `etc/vpnc-wrapper`, `manifest.sha256`; written by `helper --install-openconnect`,
  task 031; the vpnc-wrapper is `packaging/vpnc-wrapper.sh`, task 025), through the `helper::Verified` handle `helper::verify()` returns, with argv from
  `ocui_core::openconnect::args::build`, whose `--script=` is always the vpnc-wrapper (it re-validates the
  `OCUI_*` routes and DNS values and runs the vpnc-script beside it) and `--external-browser=` always
  `/usr/bin/false` (task 031). `verify()` passes the copy only after the copy check of task 031
  (`platform/copy_check.rs`: every directory from `/` down root-owned without group/world write or
  ACL entry; the manifest root:wheel 0644, one link, no ACL, well-formed; each listed file regular,
  root:wheel, its exact mode, one link, no ACL, SHA-256 equal; no unlisted entry), bounded at 5 s
  (`CopyCheckTimeout`), then `--version` with its own 5 s. The copy's compiled-in path strings are a
  closed list (`packaging/bundled-paths.txt`, task 031 round 2): the bundle step overwrites
  p11-kit's config and module paths, gnutls' `pkcs11.conf` and the default vpnc-script with
  `/System/ocui-none` and fails on every other run holding a `/` in any section (split at bytes
  outside 0x20-0x7e) that is not a `keep` row or, as a whole, `/System/ocui-none` or a path
  under the sealed-volume prefixes `/usr/lib/` and `/System/Library/Frameworks/` (`lib.sh
  system_path`, also the only system dependencies the load graph accepts); check-release item 15
  repeats the check.
- The Helper runs two other programs (task 032): `/usr/sbin/sysctl -n kern.bootsessionuuid`
  (fixed argv, empty environment; its output is used only when it is exactly one UUID) and
  `/sbin/pfctl`, with argv from `ocui_core::killswitch::PfCommand` (closed list of four shapes),
  an empty environment and the rules only on stdin; it reads and writes one state file,
  `/Library/Application Support/<bundle id>/killswitch.toml` (root:wheel 0600, opened with
  `O_NOFOLLOW`).
- Each side survives the other restarting: the app reconnects with backoff and resubscribes (after
  `XPC_ERROR_CONNECTION_INTERRUPTED` too), taking the current state from the first `StateChanged`;
  the helper keeps running when the app quits.
- Wire format: each frame is a 4-byte big-endian length (1..=`ocui_core::ipc::frame::MAX_FRAME_LEN`,
  64 KiB) followed by one serde JSON object, internally tagged by `type` (requests: `type` is the first key), with `deny_unknown_fields`;
  field-less commands are empty struct variants (`Ping {}`) so extra fields are refused. Production
  socket path: `/var/run/<bundle id>/helper.sock` (`ocui_core::ipc::SocketPath::production()`);
  `--socket` overrides it in development and tests. Mach service: `ocui_core::ipc::MACH_SERVICE_NAME`;
  debug-only `--test-mach-service` overrides it for tests (the Agent, the Helper and `ocui`). What the Helper serves
  is the closed table of `server::transports` (task 030.01): a team-id build serves only XPC and
  refuses `--socket` (exit 1); a dev build started by launchd serves XPC and the default socket, a
  dev Helper started with `--socket` only that socket; debug-only `--test-peer-requirement`
  replaces the XPC requirement and needs an XPC listener. The Agent has no `--socket`: it reaches
  the Helper only through `runtime::link::HelperEndpoint`, whose one private field is the closed
  private enum `Transport`; outside the dev-only `test-connector` feature its only variant is
  `Xpc(std::sync::Arc<crate::platform::XpcConnector>)`, so a shipped endpoint holds only the
  libxpc connector however it is built (`tests/build_config.rs` parses both types, task 030.01
  G7). The same test pins `runtime/link.rs`'s shipped code (its `use`s, item names and `impl`
  blocks with every method body in them, closed lists; the `Connector` trait's body,
  `LINK_QUEUE`'s value and `Link`'s fields are not compared), so `HelperEndpoint::open` and `name` dispatch only to that
  connector; a change to that code changes the pinned copy in the test too.
- The Agent control socket (task 036): `~/Library/Application Support/<bundle id>/agent.sock`, mode 0600 in the Agent's 0700 data directory, bound by the Agent at start after the stale-socket rule (absent → bind; a socket nobody accepts on → removed and rebound; a live socket, a symlink, a file, a directory or an inspect error → not served, `control_socket_unavailable` logged, the Agent runs on) and removed at quit only when its `(dev, ino)` is still the bound one. Frames as the Helper IPC (4-byte big-endian length, 1..=64 KiB, JSON tagged by `type`, `deny_unknown_fields`); messages in `ocui_core::control` (closed list: `Hello`, `List {}`, `Connect { profile }`, `Disconnect {}`, `Activate { what: Menu | Settings }` (task 037: sent only by a second Agent launch; the runtime forwards it to the main thread and answers `Activated {}`)), `Hello` first, then one command. Each connection: peer euid equal to the Agent's before any read (`PeerRejected`), in a team-id build the peer's code signature (`identifier "<bundle id>"` or `identifier "<bundle id>.cli"`, that team; 2 s; the Agent's own identifier since task 037), at most 4 connections (`TooManyClients`), a 5 s deadline on every client frame until the command is read (`ReadTimeout`). No message carries a password, cookie, code or pin (schema test in ocui_core::control; task 036 Known limit 14).
- The Helper and Agent flags are parsed by clap into typed values (`SocketPath`, `u32`, bounded
  ranges); a bad value exits 2 before any socket is bound or connected, and a Helper that can't read
  the console user without `--allowed-uid` exits 1.

## Packaging and release

`make bundle` builds a launchable `.app` (ad-hoc signed) from release builds for `aarch64-apple-darwin` and `x86_64-apple-darwin`, joined with `lipo -create` into universal binaries; the deployment target is macOS 13.0 (`.cargo/config.toml` `[env]`, Info.plist `LSMinimumSystemVersion`) and `check-bundle.sh` checks, for `Contents/MacOS/agent`, `Contents/MacOS/helper`, `Contents/MacOS/ocui` (each required) and every other regular file in the bundle that `lipo` reads outside `Contents/Helpers/openconnect/` (task 031: single-arch, Homebrew's `minos`), that the archs are exactly `x86_64 arm64` and each slice has one `LC_BUILD_VERSION` with `minos 13.0`, and that `NSLocationUsageDescription` and `NSLocationWhenInUseUsageDescription` are the strings `OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks.` (task 023); `make perf` (human-run, not in `check`) measures the bundled Agent's idle RSS and CPU; `make sign` (`packaging/sign.sh`) classifies every entry under the app (closed list: plain directories, symlinks, Mach-O files, `#!` scripts, data files without an execute bit; any other entry, a nested bundle or an executable of unknown kind is refused before anything is signed), signs each Mach-O and script alone with `--options runtime` (the Helper with `helper.entitlements`), refuses one left unsigned, then signs the app with `agent.entitlements`; `make bundle` copies `packaging/app-helper-install.sh`, `packaging/app-helper-uninstall.sh` and `packaging/helper-install.sh` into `Contents/Resources/helper/` as `install.sh`, `uninstall.sh` and `helper-install.sh` (0755; task 029) and `check-bundle.sh` checks each is a regular file, 0755 and byte-equal to its source; `make bundle` runs `make bundle-openconnect` (task 031) first and copies its tree into `Contents/Helpers/openconnect/` and its notices into `Contents/Resources/THIRD-PARTY.md`; `sign.sh` signs `Contents/Helpers/openconnect/bin/openconnect` with `openconnect.entitlements`; `check-release.sh` item 15 checks the bundled tree; `make notarize` submits the app or a DMG with `xcrun notarytool submit --wait --timeout 2h --output-format json`, continues only on status `Accepted` and staples the ticket. `make dmg` packs the app and an `Applications` link into `OpenConnect-UI-<version>.dmg` (`-adhoc` when the app's signature is ad-hoc); `make release` (human: `SIGN_IDENTITY` and `NOTARY_PROFILE`, checked before anything runs) is bundle → sign → precheck (`packaging/check-release.sh --app`: plist, archs, `minos`, build, every nested signature and runtime flag, before anything is uploaded) → notarize the app → dmg → sign the DMG → notarize the DMG → `packaging/check-release.sh`; `make release-adhoc` is the same chain with ad-hoc signatures and no notarization.
Bundle id, version and build number come from one place (`[workspace.metadata.app] bundle-id` in
the root `Cargo.toml`, read by `core/build.rs` and `packaging/app-meta.sh`; the workspace version plus
a build number, `BUILD_NUMBER`). `sign`, `notarize` and `release` need release credentials (a keychain profile, never a
password in the Makefile or env) and run only by a human or the release job; none of `sign`, `notarize`,
`dmg`, `release` and `release-adhoc` is part of `check`.

## Security

- The hardened runtime stays on; each entitlement in `packaging/` has a comment saying why it is
  needed; no `com.apple.security.cs.disable-library-validation` (ADR 0015: the bundled openconnect binary only) or
  `allow-unsigned-executable-memory` without an ADR.
- Any external program the app or helper runs is found at a pinned absolute path, checked
  (owner, permissions, signature where it has one) before use, and run with `Command` and an
  argument list — never through a shell. The Agent runs two: `/usr/bin/osascript` (task 029,
  `platform::helper_install`: pin-checked with `check_pinned_path`, the 3-element argv
  `ocui_core::helper_setup::admin_argv` builds, an environment of `PATH` only; the command line `do shell script` hands to
  `/bin/sh` is `/bin/bash` followed by the single-quoted script path and, for an install, the
  single-quoted uid) and the pinned openconnect copy with
  `--authenticate` for SSO (task 020, `platform::sso::PinnedLauncher`), after 020's file check
  (`ocui_core::openconnect::check_pinned_path` on the copy's `bin/openconnect` and `bin/`; the
  Helper's manifest check is not run: the Agent runs it as the user), with `PATH` as its only
  environment variable, stdin and stderr null, its own process group; it is killed when its task
  ends, on `Cancel sign-in`, at the 5-minute deadline and on Quit (`Effect::Exit` and
  `Controller::shutdown` close its `KillCell`), not when the Agent itself is `SIGKILL`ed.
- URL schemes, files opened with the app and IPC messages are external input: parsed into types
  and validated before use.
- Logs go through `ocui_core::logging` to a daily file in `~/Library/Logs/<bundle id>/` (Agent, `0600`) or `/Library/Logs/<bundle id>/` (Helper as root, `0644`; stderr otherwise), 7 kept, 10 MiB cap, with secrets redacted by type (see
  the baseline's _Secrets_), not by string search.

## Tests

`core` has the bulk of the tests (state machines, parsers, message round trips with proptest);
the app's logic is tested through fakes of the platform traits; `platform/` has a few
`#[cfg(target_os = "macos")]` tests that touch the real OS where it is safe (Keychain tests use a
throwaway keychain file the test creates in a temp dir, never the login keychain). Coverage 80 % lines, with `platform/` and `main.rs`
excluded from the gate (`--ignore-filename-regex`) and kept thin enough that review can check
them by reading. Doctests run in `make test` but outside the coverage count (`cargo llvm-cov
--doctests` needs nightly). Test-only core builders: the `ocui-core` feature `test-builders`
(`ProfileFields::with_auth_unchecked`, task 020) is enabled only in the Agent's
`[dev-dependencies]`; release builds don't have it. The Agent's own feature `test-connector` (task 030.01: the `Transport::Test` variant, `HelperEndpoint::new`, the tests' socket `Connector`) is not default, named by no other feature, and enabled only by the Agent's `[dev-dependencies]` self-entry; `tests/build_config.rs` checks all three. Test-only hidden flags (closed list): `agent --self-test-quit`, `agent --perf-quit-after-secs <1..=3600>`
(`make perf`: sends the existing Quit that many seconds after start), `agent --timeout-ms <50..=60000>`, `helper --read-timeout-ms <50..=60000>`, in debug builds only `agent --test-mach-service <name>`, `helper --test-mach-service <name>` and `helper --test-peer-requirement <text>` (task 030.01), and in debug builds only `helper --test-openconnect-dir <absolute dir>` (checks `<dir>` as the copy root, task 031, with the Helper's own euid and egid as the required owner; the directories above `<dir>` are not checked), `helper --test-install-root <absolute dir>` (task 031; with `--install-openconnect`: installs under `<dir>` with the euid and egid as owner), `helper --test-killswitch-dir <absolute dir>` (task 032: pfctl `<dir>/pfctl`, sysctl `<dir>/sysctl`, state dir `<dir>/state`, the Helper's euid as owner, a 20 s kill-switch operation budget in place of 5 s) and `helper --test-version-deadline-secs <5..=120>` (needs `--test-openconnect-dir`; that verify's `--version` deadline in place of 5 s; tests use it to lengthen it), all four compiled out of release builds; each of the first four sets a deadline within that range (default 5000 ms; tests use them to shorten it) or triggers the existing Quit path, and the Agent cannot set the Helper's flags.
The `perf-selftest` feature (not default; `make build` and `make bundle` pass no feature) adds one env var, `OCUI_PERF_SELFTEST_BUSY=1`, which starts a busy thread for the `make perf` self-test.
Integration tests that start the Helper stop it with SIGTERM, so its coverage data is written.

## Rust baseline (all Rust components)

- **Toolchain.** `rust-toolchain.toml` pins the stable channel to an exact version with `rustfmt` and `clippy`; the workspace sets `rust-version` (the MSRV), and CI builds with that pinned toolchain. Bumping it is its own change.
- **Workspace.** One Cargo workspace (`resolver = "3"`, or the edition default); shared versions in `[workspace.dependencies]` and members take them with `dep = { workspace = true }`; shared `[workspace.package]` (edition, rust-version, license) and `[workspace.lints]` inherited by every member with `lints.workspace = true`, except the agent, the helper and ocui-test-support, which copy the table with `unsafe_code = "deny"` (ADR 0006, task 021; ADR 0012, task 030.01). `Cargo.lock` is committed.
- **Lints.** `cargo clippy --all-targets --all-features -- -D warnings` is clean. `[workspace.lints.clippy]` turns on `pedantic` at warn, plus `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro`, `print_stdout` and `undocumented_unsafe_blocks`; a pedantic lint the project turns off is listed there with a reason. An `#[allow(...)]` sits on the smallest item and has a `// reason:` comment (or `#[expect(..., reason = "...")]`).
- **Errors.** Library crates return typed errors (`thiserror`, one enum per module boundary, no `Box<dyn Error>` in public APIs); binaries add context at the edge with `anyhow` (`.context("…")`). No `unwrap`/`expect` outside tests, except an invariant the code proves, written `expect("<why this cannot fail>")` with the lint allowed on that line and the reason. No `panic!` for expected failures.
- **`unsafe`.** Only where a safe API can't do it, as small as possible, each block with a `// SAFETY:` comment saying which invariants hold and why; crates without FFI set `#![forbid(unsafe_code)]`; the Agent library allows it only in `platform/login_item.rs` for the SMAppService calls (ADR 0006), `platform/power.rs` for the NSWorkspace sleep/wake observer (ADR 0007), `platform/ifstats.rs` for `getifaddrs` (ADR 0009) and `platform/wifi.rs` for the CoreWLAN and CoreLocation calls and delegates (ADR 0010), `platform/xpc.rs` for libxpc (ADR 0012) and `platform/reopen.rs` for the reopen Apple event handler (ADR 0016, task 037); the Helper allows it only in `platform/xpc.rs` (ADR 0012, own lint table with `deny`); `ocui-test-support` only in `src/bin/xpc-probe.rs` (dev-only): `main.rs`, each `tests/*.rs` root and the modules declared in `lib.rs` and `platform/mod.rs` (other than `platform`, `login_item`, `power`, `ifstats`, `wifi`, `xpc` and `reopen`) forbid it; the bodies of `lib.rs` and `platform/mod.rs` get the agent's `deny`. A diff that adds or changes `unsafe` is flagged for review in the PR description.
- **Logging.** `tracing` everywhere (no `println!`/`eprintln!` outside the CLI's own output); one subscriber set up in `main`; structured fields, not formatted strings; spans around operations that cross threads or processes.
- **Secrets.** Held as `secrecy::SecretString` / `SecretBox` (zeroized on drop); never in `Debug`, `Display`, logs, error messages, panics, argv or environment variables. A type that holds one implements `Debug` by hand with the field redacted.
- **Features.** Cargo features are additive (no feature removes behaviour); default features stay minimal; `cargo check --all-features` and `--no-default-features` both build in `check`. Dependencies take `default-features = false` and name what they use when the default set pulls in more than needed.
- **Async.** One runtime (tokio) owned by the binary; libraries are runtime-agnostic where they can be; no blocking call (`std::fs`, `std::thread::sleep`, a mutex held across `.await`) inside async code — use `spawn_blocking` or the async API.
- **API shape.** Public items documented (`missing_docs` warn in libs); newtypes for ids and units; `#[non_exhaustive]` on public enums and structs that will grow; no `pub` fields that bypass an invariant.
- **Dependencies.** Each new crate has a reason in the PR and passes `cargo deny` (licences, advisories, bans, sources: crates.io only unless an ADR says otherwise); no `*` or git dependencies.
- **Licences:** MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0 or MPL-2.0 (in `deny.toml`); anything else needs an ADR.
