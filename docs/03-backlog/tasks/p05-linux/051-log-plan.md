# 051 — development plan

task: 051 · branch: task/051-platform-ports-cfg-gating · risk: high · run: quick · round: 1 ·
plan review: yes

## Plan review round 1 (051-log-rev-r1-plan.md) — what changed

| finding | fix in this plan |
| --- | --- |
| F1 | G1 also refuses, outside platform files, path / `use` / `extern crate` roots in the crate's macOS dependency table, `extern` blocks and `link` attributes; T2 rows with a test-defined crate; AC1 row cites G1 (the `rg` is evidence only) |
| F2 | orchestrator option 1: `pf`, `state_file`, `installed_by`, `removal`, `copy_install` macOS-gated, Linux stubs (Helper section, stub table, Test table F2 row, Known limit 11) |
| F3 | closed entry-point table (every binary and clap mode, Linux outcome, test), P11, Siblings rows |
| F4 | C1 scoping: one-keychain-per-call construction, the existing tests, and a second-file survival test; D2 kept, conditional on F4 |
| F5 | `make linux-check` defaults to the Kiri context, unsets `DOCKER_HOST`, refuses OrbStack (exit 2); T16, P12, D4, Known limit 16 |
| F6 | applied by the orchestrator (ec4a41ef); D1 dropped |
| F7 | T15 diffs `scripts/release/` too |
| notes | G4 mechanism reworded (per-row assertions; `dead_code` only a backstop); C2 runs in `make check` and fails loudly without a launchd session; Known limit 6 names 053; Known limit 15 (Linux `deny` coverage → 054) |

## Research done for this plan (not code)

| what | result |
| --- | --- |
| `cargo check --target x86_64-unknown-linux-gnu -p ocui-core` (macOS host, target added with rustup) | passes today |
| same for `-p helper` | fails: `block2` (→ `objc2`, Apple only) is an untargeted Helper dependency; `platform::xpc`, `console_uid`, `euid`, `is_root`, `fchown_root_wheel` are macOS-only and `platform/mod.rs` ends in `compile_error!` |
| same, scratch copy with `block2` moved to the macOS table and a 40-line stub of those five items | Helper compiles for Linux (only unused-variable warnings from an uninhabited `NewPeer`; the plan uses an inhabited, never-built one instead) |
| `-p agent` in an `ubuntu:24.04` Kiri container (aarch64) with `libgtk-3-dev` + `pkg-config`, `PKG_CONFIG_ALLOW_CROSS=1`, target `x86_64-unknown-linux-gnu` | every external crate builds (gtk-sys, tray-icon, winit, egui); the Agent fails only on: the `compile_error!`, the ungated `pub use helper_install::MacHelperInstaller`, `crate::{KeychainStore, MacLoginItem}` (uninstall.rs), `nix` (instance.rs, controller.rs) and `libc` (runtime/handover.rs) being macOS-only deps, `accesskit_winit` (ui/tray.rs `UserEvent`) macOS-only, `objc2::MainThreadMarker` in ui/tray.rs `resumed` |
| `crates/agent/tests/build_config.rs` G7 (`xpc_connector_violations`) | pins `platform/mod.rs`: `XpcConnector` declared only by one file-level `use xpc::XpcConnector`, no glob `use` anywhere in the file, one file-level `mod xpc;` without `#[path]`. The plan keeps all three. |
| `deny.toml` `[graph] targets` | Apple targets only: moving a dependency between tables doesn't change `cargo deny` |

## Architecture & Design

**Rule (unchanged in kind, extended to Linux):** OS selection happens only by `cfg(target_os)` and
only in files of a `platform` module (a path component `platform/`, or `crates/core/src/platform.rs`).
macOS adapters keep their files and content; each crate's `platform/mod.rs` selects per OS:
`target_os = "macos"` → the existing adapters, `target_os = "linux"` → `platform/linux.rs` (stubs),
any other OS → `compile_error!` naming the missing adapter. No runtime OS detection.

**Ports (closed list; each is the existing trait or surface, renamed nowhere, so no test changes):**

| task name | port (owner, shared code) | macOS adapter (unchanged file) | Linux stub (`platform/linux.rs`) |
| --- | --- | --- | --- |
| `CredentialStore` | `ocui_core::credentials::CredentialStore` (trait) | `platform/keychain.rs` `KeychainStore` | `UnsupportedStore` |
| `HelperLink` | `agent::runtime::link::Connector` (trait; also re-exported as `agent::runtime::HelperLink`, a `pub use` in `runtime/mod.rs`, so `link.rs` and its G7 pin stay byte-identical) | `platform/xpc.rs` `XpcConnector` | `linux::xpc::XpcConnector` (the name G7's pinned `use xpc::XpcConnector` needs) |
| `HelperInstall` | `ocui_core::helper_setup::HelperInstaller` (trait) | `platform/helper_install.rs` `MacHelperInstaller` | `UnsupportedInstaller` |
| `PowerEvents` | `agent::runtime::system::SystemMonitor` (trait; sleep/wake, network, Wi-Fi) | `MacPowerMonitor`, `MacNetworkMonitor`, `MacWifiMonitor` | `UnsupportedMonitor { name }` (×3, the same names `power`, `network`, `wifi`) |
| `TrayUi` | `agent::ui::controller::Desktop` (trait), `ocui_core::dock::DockPresence` (trait) and the closed list of main-thread items of `platform` below | `platform/macos.rs`, `egui_window.rs`, `hotkey.rs`, `reopen.rs`, `dock.rs` + new `platform/adapters.rs` | the same item names in `linux.rs` |
| `PlatformCapabilities` | `ocui_core::PlatformCapabilities` (new value, ADR 0020) | `PlatformCapabilities::MACOS` (5 × `true`) | `PlatformCapabilities::LINUX` (5 × `false`) |

Other adapters the composition needs (not task-named; Linux gets a stub of each, needed to
compile): `LoginItem`, `Notifier`, `Launcher`, `WifiInfo`, `LocationAccess`, `InterfaceTable`,
`LocalZone`, `AppRemover`, `Hotkeys`, `NotRespondingAlert`, `InstanceLock`, `files`,
`control_signature`, `peer_audit_token`, `home_var`, `app_support_dir`, `debug_assert_off_main`,
`running_app_translocated`.

**TrayUi surface (closed list of `crate::platform` items shared code calls):** `event_loop`,
`main_desktop`, `primary_visible_area`, `status_item_autosave_name`, `install_hotkey_handler`,
`main_hotkeys`, `egui_window::{EguiWindow, appearance_change}`, `install_app_handlers` (new),
`ReopenGuard`, `DockGuard`, `PlatformDockPresence` (new alias).

**New shared types (core, `crates/core/src/platform.rs`, re-exported at the crate root):**

- `PlatformCapabilities { kill_switch, trusted_networks, launch_at_login, global_hotkey, update_check: bool }`,
  `const MACOS` (all `true`), `const LINUX` (all `false`), `fn current()`: `cfg(target_os = "macos")` →
  `MACOS`, `cfg(not(target_os = "macos"))` → `LINUX` (every non-macOS OS gets the all-false set).
  051 adds the value and its tests only; no UI reads it yet (ADR 0020: hiding is tasks 053/054).
- `Unsupported` (unit struct, `thiserror`, `"not supported on this OS yet"`, `Debug, Clone, Copy,
  PartialEq, Eq`): what the Linux entry points return.

**Agent composition moves into `platform` (the only shared-code edits besides wiring lines):**

- New `platform/adapters.rs` (macOS, `#[forbid(unsafe_code)]`): `pub struct Adapters { store:
  Arc<dyn CredentialStore>, login_item: Arc<dyn LoginItem>, monitors: Vec<Box<dyn SystemMonitor>>,
  notifier: Box<dyn Notifier>, launcher: Arc<dyn Launcher>, wifi: Arc<dyn WifiInfo>, location:
  Box<dyn LocationAccess>, table: Arc<dyn InterfaceTable>, zone: Arc<dyn LocalZone>, installer:
  Arc<dyn HelperInstaller>, translocated: bool }` and `pub fn adapters() -> Adapters`, built with the
  exact constructors and order `ui/tray.rs` `run` uses today (`LazyStore::new(KeychainStore::login)`,
  `MacLoginItem`, `[MacPowerMonitor, MacNetworkMonitor, MacWifiMonitor]`, `MacNotifier::new()`,
  `PinnedLauncher::production()`, `MacWifiInfo`, `MacLocationAccess::default()`, `MacInterfaceTable`,
  `MacLocalZone`, `MacHelperInstaller::production()`, `uninstall::running_app_translocated()`);
  `pub struct UninstallAdapters { store: Option<Box<dyn CredentialStore>>, remover: Box<dyn AppRemover>,
  login_item: Box<dyn LoginItem> }` and `pub fn uninstall_adapters()` (`KeychainStore::login().ok()`,
  `MacAppRemover::production()`, `MacLoginItem`; called inside the `ocui-uninstall` thread as today);
  `pub struct AppHandlers { reopen: ReopenGuard, presence: MacDockPresence, dock_guard: DockGuard }` and
  `pub fn install_app_handlers(sink: &dyn Fn() -> Arc<dyn UiSink>) -> Option<AppHandlers>`: the body of
  today's `TrayApp::resumed` (`MainThreadMarker::new()` → `install_reopen_handler(mtm, sink())` →
  `MacDockPresence::new(mtm)` → `install_dock(mtm, sink())`; two sink instances, as today);
  `pub type PlatformDockPresence = MacDockPresence; pub use instance::MacAlert as PlatformAlert`.
- `ui/tray.rs`: `run` takes its adapters from `crate::platform::adapters()`; `resumed` calls
  `crate::platform::install_app_handlers` (no `objc2` left outside `platform/`); the `dock` field is
  `Option<DockDriver<crate::platform::PlatformDockPresence>>`. Nothing else in tray.rs changes.
- `uninstall.rs`: `finish_after_quit` takes `crate::platform::uninstall_adapters()` inside the thread.
- `main.rs`: `&agent::MacAlert` → `&agent::PlatformAlert`.
- `lib.rs`: `pub use platform::{InstanceLock, …, PinnedLauncher};` → `pub use platform::reexports::*;`,
  where `platform/mod.rs` declares `pub mod reexports` with one explicit `pub use super::{…}` list per OS
  (macOS: today's 17 names + `PlatformAlert`; Linux: `InstanceLock`, `NotRespondingAlert`,
  `PlatformAlert`). Explicit lists inside `platform/mod.rs`, so G7's no-glob rule there holds; tests keep
  `agent::KeychainStore`, `agent::MacLoginItem`, `agent::{InstanceLock, NotRespondingAlert}` unchanged.

**Agent `platform/mod.rs` after the change:** every existing `#[cfg(target_os = "macos")]` line stays;
the one ungated line `pub use helper_install::MacHelperInstaller;` gets the cfg; the file-level
`pub use xpc::XpcConnector;` loses its cfg (one declaration, both OSes); added: `#[cfg(target_os =
"macos")] #[forbid(unsafe_code)] mod adapters;` + its `pub use`; `#[cfg(any(target_os = "linux",
test))] #[forbid(unsafe_code)] mod linux;` (compiled in macOS test builds so its tests run in
`make check`; no OS call in it); `#[cfg(target_os = "linux")] pub use linux::{xpc, egui_window, files,
uninstall, <the closed item list>};`; `#[cfg(all(test, target_os = "macos"))] #[forbid(unsafe_code)] mod
contract_tests;`; `compile_error!` only under `not(any(macos, linux))`.

**Agent Linux stub table (`platform/linux.rs`; each returns the refusing value, never panics):**

| item | Linux stub returns |
| --- | --- |
| `event_loop()` | `Err(Unsupported)` (type `Result<EventLoop<UserEvent>, Unsupported>`; tray.rs's `.context(...)` works on both) |
| `main_desktop()` | `None` |
| `primary_visible_area()`, `status_item_autosave_name(&TrayIcon)` | `None` |
| `install_app_handlers(_)` | `None` |
| `install_hotkey_handler(_)` | does nothing |
| `main_hotkeys()` | `None` (type `Option<UnsupportedHotkeys>`) |
| `UnsupportedHotkeys::{register, unregister, probe}` | `Err(HotkeyError::ManagerFailed)` |
| `egui_window::EguiWindow` | uninhabited `enum {}`; `open(..)` → `Err(egui_window::WindowError::Unsupported)` (the Linux module's own error enum: one variant, with the `kind()`/`Display` tray.rs uses); every other method `match *self {}` |
| `egui_window::appearance_change(_)` | `None` |
| `ReopenGuard`, `DockGuard` | uninhabited `enum {}` |
| `PlatformDockPresence` = `NoDock`: `set(_)` | `false` |
| `UnsupportedDesktop` (`Desktop`) | `ask_quit` → `QuitChoice::Cancel`, `open_folder` → `false`, `mismatch_alert` → `MismatchChoice::Cancel`, `choose_xml_file` → `None`, `app_in_front` → `false` |
| `home_var()` | `None` (no Agent log or data dir on Linux until 052) |
| `app_support_dir()` | `Err(HomeError)` (the Linux module's own unit `HomeError`, same message) |
| `debug_assert_off_main(_)` | does nothing |
| `files::open_read_nofollow`, `files::open_dir_nonblock` | `Err(io::ErrorKind::Unsupported)`; `is_symlink_refusal(_)` → `false` |
| `uninstall::running_app_translocated()` | `false` |
| `control_signature()` | `None` (the controller's existing `None` branch refuses: `control_socket_unavailable kind=requirement`, socket removed) |
| `peer_audit_token(_)` | `Err(io::ErrorKind::Unsupported)` |
| `xpc::XpcConnector::new(service, privileged)` | holds the name; `Connector::open` → `Err(ClientError::Io(io::ErrorKind::Unsupported))`; `name()` → the service name (as macOS) |
| `InstanceLock` | uninhabited `enum {}` (`Debug`); `acquire(_)` → `LockTry::Unavailable(LockProblem::NoHome)` |
| `NotRespondingAlert` | the same trait shape as `platform/instance.rs` declares (that file is not edited, §9b); `PlatformAlert` = `NoAlert`, `show(_)` does nothing |
| `adapters()` | `Adapters` of the stubs below |
| `UnsupportedStore` (`CredentialStore`) | every method → `Err(CredentialError::Other(status::UNIMPLEMENTED))`, a new const `-4` (`errSecUnimplemented`) in `ocui_core::credentials::status` |
| `UnsupportedLoginItem` (`LoginItem`) | `status` → `0`, `register`/`unregister` → `Err(LoginItemError::Other(status::UNIMPLEMENTED))`, `open_login_items` nothing, `location` → `AppLocation::NotBundled` |
| `UnsupportedMonitor` (`SystemMonitor`) | `start` → `Err(MonitorError::Refused)`, `name` → its name |
| `NoNotifier` (`Notifier`) | `request_authorization` answers `AuthAnswer::Unavailable`, `post` nothing |
| `UnsupportedLauncher` (`Launcher`) | `Err(LaunchError::Spawn(io::ErrorKind::Unsupported))` |
| `NoWifi` (`WifiInfo`) | `WifiReading { auth: LocationAuth::Unknown, ssid: SsidRead::NotRead }` |
| `NoLocation` (`LocationAccess`) | `request` nothing, `open_settings` → `false` |
| `NoInterfaces` (`InterfaceTable`) | `Err(IfError::Os(libc::ENOSYS))` |
| `UtcZone` (`LocalZone`) | `0` |
| `UnsupportedInstaller` (`HelperInstaller`) | `locate` → `Err(Refusal::NotBundled)`, `uid` → `None`, `run` → `InstallOutcome::Refused(Refusal::NotBundled)` |
| `uninstall_adapters()` | `store: None`, `NoRemover` (`remove_user_dir` → `Err(RemoveError::NoHome)`, `trash_app` → `Err(TrashError::NotBundled)`), `UnsupportedLoginItem` |

"Returns `Unsupported`" (§8, §13) = `Unsupported` where the item's type is ours; inside a port trait
whose error enum is fixed, the value in this table (no new enum variants: a new variant would change
existing closed-list tests, against AC 2). The task doc's §1, §2, §8 and §13 say so since ec4a41ef.

**Helper:** `platform/mod.rs` (round-1 plan review F2, orchestrator option 1): the five modules that
run a macOS tool or write a macOS-only location get `#[cfg(target_os = "macos")]` on their existing
`mod` lines, files unchanged — `pf` (runs `/sbin/pfctl`, `/usr/sbin/sysctl -n kern.bootsessionuuid`),
`state_file` (the kill-switch state file under `/Library/Application Support/<bundle id>/`, root:wheel),
`installed_by` (the `/Library/Application Support/<bundle id>/installed-by.toml` record),
`removal` (the self-removal's file steps and `/bin/launchctl bootout`), `copy_install` (the root:wheel
openconnect copy under `/Library/PrivilegedHelperTools/`). The four POSIX modules stay ungated:
`ifaces` (`getifaddrs`), `process` (spawns the `Verified` binary, signals), `copy_check` (`fstat`/ACL
checks of a path it is given), `openconnect` (`verify`: runs `copy_check` and `--version` on a path
from core); they bind no macOS API and run no macOS tool themselves (the macOS paths they get are core
data, Known limit 10), and on Linux nothing reaches them (gate, F3 table). Added `#[cfg(any(target_os =
"linux", test))] #[forbid(unsafe_code)] mod linux;`, `#[cfg(target_os = "linux")] pub use linux::{console_uid,
euid, fchown_root_wheel, is_root, serve_supported, xpc};` and `#[cfg(target_os = "linux")] pub(crate) use
linux::{copy_install, installed_by, pf, removal, state_file};` (so `crate::platform::xpc`, `::pf`, … name
the stubs and the `use` lines in `server/`, `lib.rs`, `killswitch.rs`, `self_check.rs` stay as they
are), `compile_error!` only for other OSes; macOS
`platform/macos.rs` gains `pub fn serve_supported() -> Result<(), Unsupported> { Ok(()) }`.
`lib.rs`: `start()` calls `platform::serve_supported()?` first; `install_openconnect()` refuses with
exit 1 (`helper: not supported on this OS yet`) after its `?` on the flag, when the gate refuses.
`Cargo.toml`: `block2` → `[target.'cfg(target_os = "macos")'.dependencies]`.

| Helper Linux item | returns |
| --- | --- |
| `serve_supported()` | `Err(Unsupported)` |
| `console_uid()`, `fchown_root_wheel(_)` | `Err(io::ErrorKind::Unsupported)` |
| `is_root()` | `false` (so `log_sink` picks stderr; nothing under `/Library` is written) |
| `euid()` | `nix::unistd::geteuid()` (POSIX; only read after the gate) |
| `xpc::Listener::start(..)` | a `Listener` that reports `XpcErrorKind::Invalid` once through `on_error` and never calls `on_peer`; `stop()` nothing |
| `xpc::NewPeer` | a struct with a private field, never built by the stub; `serve(_)` → an `XpcConnection` stub, handler never called |
| `xpc::XpcConnection` (`FrameTransport`) | `send` → `Err(LinkClosed)`, `cancel` nothing; `XpcConnRef::cancel` nothing |
| `xpc::ListenOn` | `Service(&MachServiceName)` (as macOS, without the `cfg(test)` variant) |
| `xpc::check_requirement(_)` | `Err(-1)` |
| `pf::PlatformOps::new(pfctl, sysctl, state)` (`PfOps`) | `resolve` → `Err(ResolveFailed)`, `lan_ifaces` → empty, `pf` → `Err(PfError::Spawn(io::ErrorKind::Unsupported))`, `read_state` → `StateRead::DirRefused`, `write_state`/`delete_state` → `Err(io::ErrorKind::Unsupported)`, `boot_id` → `None`, `now` → `Instant::now()` (no process runs) |
| `state_file::StateDir::new(dir, owner)` | holds nothing; no method besides `new` (only `PlatformOps` reads it) |
| `installed_by::read(_, _)` | `Err(Refusal::Missing)` (the self-check stays disabled); `write`, `drop_record` → `Err(io::ErrorKind::Unsupported)` |
| `removal::remove_files(_, _)` | `RemovalReport::default()` with no step run and `go_on` never asked; `spawn_bootout(_, _)` → `Err(io::ErrorKind::Unsupported)`; `RemovalReport` = the same field shape `self_check.rs` reads |
| `copy_install::install_copy(_, _, _)` | `Err(copy_install::InstallError::Unsupported)` (the Linux module's own one-variant enum; `lib.rs` only prints it with `{e}`) |

**Every Linux entry point (F3, closed list from the clap definitions: `crates/helper/src/cli.rs`,
`crates/agent/src/cli.rs`, `crates/cli/src/args.rs`, and the workspace `[[bin]]`s):**

| binary | mode / flag | Linux outcome | test |
| --- | --- | --- | --- |
| `helper` | `--help`, `--version` (clap) | prints, exit 0; no platform code | T14 smoke (`--help` → exit 0) |
| `helper` | bad or unknown flag, install-mode conflict (`parse_checked`) | clap error, exit 2, before any platform code | T14 smoke (`--socket x` → exit 2) |
| `helper` | `--install-openconnect <dir>` (+ debug `--test-install-root`) | gate → stderr `helper: not supported on this OS yet`, exit 1, before `install_target` | T14 smoke |
| `helper` | every other flag set = serve (`--allowed-uid`, `--log-level`, the hidden debug `--read-timeout-ms`, `--test-openconnect-dir`, `--test-version-deadline-secs`, `--test-killswitch-dir`, `--test-self-check-root`, `--test-mach-service`, `--test-peer-requirement`) | `main` → `log_sink(is_root() = false)` (stderr) → `start()` → gate first → exit 1, same line; `resolve_allowed_uid`, `xpc_plan`, kill switch, self-check, tunnel config never built | T14 smoke (`--allowed-uid 1000`, and with `--test-killswitch-dir /tmp`) |
| `agent` | `--help`, `--version`, bad flag | clap, exit 0 / 2 | T14 smoke (`--bogus` → exit 2) |
| `agent` | `--ping-helper` (+ `--timeout-ms`, debug `--test-mach-service`) | stub `XpcConnector::open` → `ClientError::Io(Unsupported)`, exit 1 | T14 smoke |
| `agent` | menu-bar launch: no flag, `--settings`, `--self-test-quit`, `--self-test-popover`, `--self-test-tray-place`, `--test-tray-fail`, `--perf-quit-after-secs` | logging to stderr (`home_var` → `None`), `instance::start(None)` → `Unlocked(NoHome)` (no file), `profiles`/`app_settings` open → `HomeError` (no file), then `tray::run` → `event_loop()` → exit 1 `cannot create the event loop: not supported on this OS yet`. Everything else (control socket, workers, Keychain, uninstall's `finish_after_quit`) runs only after the loop starts: unreachable | T14 smoke (no flag, `--self-test-quit`) |
| `ocui` | `status`, `disconnect` | Helper link stub → `I/O error (Unsupported)`, ocui's error exit | T14 smoke (`ocui status` → non-zero, no panic) |
| `ocui` | `list`, `connect <name>` | connects to the Agent socket path built from `HOME` (core data, a macOS path); no Agent → its existing "not running" error; connect only, nothing written | T14 smoke (`ocui list` → non-zero, no panic) |
| `ocui` | `--help`, bad args | clap | — |
| `xpc-probe` (test-support) | any | `xpc-probe: macOS only`, exit 2 | T14 smoke |
| `fake-openconnect`, `helper-imports` (test-support, dev-only) | — | compile only (T14 step 1); run by no Linux step in 051 | Known limit 12 |
| default | any flag not above | clap refuses it (exit 2) in all three binaries; no binary reads argv outside clap | clap |

**test-support:** `src/bin/xpc-probe.rs` → `src/platform/xpc_probe/macos.rs` (content unchanged except
`fn main` → `pub(super) fn main`); bin root `src/platform/xpc_probe/main.rs`: `#[cfg(target_os =
"macos")] mod macos; fn main()` calls `macos::main()` on macOS, and on Linux prints
`xpc-probe: macOS only` to stderr and exits 2. `Cargo.toml` `[[bin]] xpc-probe` path updated; binary
name unchanged (`xpc_probe_bin()` and the Helper tests unchanged).

**Cargo tables (agent):** `nix` (features `socket`), `libc`, `accesskit_winit` move from the macOS table
to `[dependencies]` (POSIX or cross-platform; shared code uses them). Same crates and features on
macOS: `cargo tree` for both Apple targets and `Cargo.lock` unchanged (checked, Test table T15).
No `cfg(target_os = "linux")` dependency table is added anywhere.

**Linux check (`make linux-check`, new, not in `make check`):** `scripts/linux-check.sh` runs, in a
Docker container (`ubuntu:24.04` pinned by digest) with `pkg-config` and `libgtk-3-dev`, on the
Kiri Docker context (F5): the script sets `DOCKER_CONTEXT="${DOCKER_CONTEXT:-kiri}"`, unsets
`DOCKER_HOST` for its own `docker` calls (so the context decides), and refuses a context whose name
is `orbstack` or starts with `orbstack` with the one line `linux-check: Docker context <name> is not
allowed; use kiri` on stderr and exit 2, before any `docker` call. With the pinned toolchain of
`rust-toolchain.toml` plus target `x86_64-unknown-linux-gnu`: (1) `cargo check --workspace --locked
--target x86_64-unknown-linux-gnu` with `PKG_CONFIG_ALLOW_CROSS=1` (no link); (2) a native-arch smoke:
`cargo build -p agent -p helper`, then `helper --allowed-uid 1000` → exit 1 and stderr
`helper: not supported on this OS yet`; `helper --install-openconnect /tmp` → exit 1, same line;
`agent` → exit 1, stderr ending `cannot create the event loop: not supported on this OS yet`;
`agent --ping-helper` → exit 1; plus every smoke row of the entry-point table above. Host libs documented in app.md: `pkg-config`, `libgtk-3-dev`
(pulls glib, gdk, cairo, pango, atk, gdk-pixbuf) — what tray-icon's gtk-sys build scripts probe; the
smoke's link may add `libayatana-appindicator3-dev` / `libxdo-dev` if the link names them (recorded
in the impl log if so).

**Threads:** unchanged. `adapters()` runs on the main thread inside `run` as the struct literal did;
`uninstall_adapters()` on the `ocui-uninstall` thread; `install_app_handlers` in `resumed` (main).
**IPC:** unchanged; no message, frame or command changes.

## Guards

| id | guard | mechanism | invariant | threat line | closed allow-list | default branch |
| --- | --- | --- | --- | --- | --- | --- |
| G1 | OS selection only in platform files | parsed: new test `crates/core/tests/platform_gating.rs` walks every `crates/*/src/**/*.rs` (dir listing, so `crates/it` too), skips files with a `platform` path component or named `platform.rs`, `syn::parse_file`s the rest and visits every attribute (`cfg`, `cfg_attr` incl. nested `cfg`s in its attribute list), every `cfg!` macro, every path (expression, type, pattern, macro path, `impl` trait), every `use` tree, every `extern crate`, every `extern` block (`ItemForeignMod`) and every attribute path (round-1 F1) | outside platform files: (a) no cfg predicate names anything but the allow-list; (b) no path ends in `consts::OS` / `consts::FAMILY`; (c) no path, `use` tree or `extern crate` starts with a crate of the file's macOS set = the names (`-` → `_`) of its crate's `cfg(target_os = "macos")` normal and dev dependencies from `cargo metadata`; for a `crates/<dir>` that is not a workspace member (`crates/it`), the union over all members (closed because G3 pins those tables). Today: agent `block2 core_foundation exacl global_hotkey egui_wgpu egui_winit objc2 objc2_app_kit objc2_foundation objc2_service_management objc2_user_notifications objc2_core_wlan objc2_core_location security_framework security_framework_sys system_configuration wgpu`; helper `block2`; test-support `block2`; core and cli none, with or without a leading `::`, so `use block2 as b;` is refused at the `use`; (d) no `extern` block and no `#[link]`, `#[link_name]` attribute (FFI only in platform files) | protects against an OS binding or FFI used, or OS selection done, outside `platform/`; not against: tokens inside `macro_rules!` bodies or macro arguments (e.g. a path inside `tracing::info!(…)`), proc-macro output, other runtime detection (`uname`, file probes), `build.rs`, `tests/` (macOS-only test files), a POSIX crate (`libc`, `nix`) used for a macOS-only call, a macOS tool run as a subprocess (Known limit 12) | cfg leaves `test`, `debug_assertions`, `doc`, `unix`, `feature = "<str>"`; combinators `all`, `any`, `not`; path roots: anything not in the macOS set | any other cfg leaf (incl. `made_up_key` defined in the test), a predicate that doesn't parse as `syn::Meta`, a path root in the macOS set, any `extern` block or `link` attribute, a file that doesn't parse → a violation line `path:line: …` |
| G2 | Linux Helper serves nothing | by construction + one gate: `start()` and `install_openconnect()` call `platform::serve_supported()` first; Linux `xpc::Listener` never calls `on_peer` and `NewPeer` has a private field the stub never fills | on Linux no listener, kill-switch, self-check, file or install step runs | protects against a Linux Helper (root) running macOS paths (pfctl, `/Library`); not against a future Linux adapter that drops the gate (053 replaces it) | `serve_supported` passes only on macOS (`Ok(())`) | Linux → `Err(Unsupported)`, exit 1 |
| G3 | target-gated dependency tables | parsed: `cargo metadata` JSON in `platform_gating.rs`, the `outside_closed_list` shape of `boundaries.rs` | agent, helper, cli each depend on exactly their closed untargeted list and macOS list; no other target table | protects against an Apple-only crate in an untargeted table (breaks Linux) and a Linux-only crate reaching Apple builds; not against a crate's own internal target deps | agent untargeted: `ocui-core anyhow clap egui thiserror tokio tracing tray-icon winit accesskit_winit libc nix`; agent macOS: `block2 core-foundation exacl global-hotkey egui-wgpu egui-winit objc2 objc2-app-kit objc2-foundation objc2-service-management objc2-user-notifications objc2-core-wlan objc2-core-location security-framework system-configuration wgpu`; helper untargeted: `ocui-core anyhow clap exacl thiserror nix sha2 tokio tracing`; helper macOS: `block2`; cli untargeted: `ocui-core agent clap nix serde_json thiserror tokio` | an unlisted `(name, target)` pair, any target string other than `cfg(target_os = "macos")` → named in the failure |
| G4 | Linux stubs refuse | by construction: stub types implement the port traits (the compiler requires every method); the per-row assertions in `platform/linux_tests.rs` (agent, helper) are the check: one assertion per stub-table row, values as in the tables. `dead_code` (clippy `-D warnings` in the macOS test build) additionally flags an unused free function, inherent method or type of the stub module, but not an unused trait-impl method, so it is a backstop, not the check | every Linux stub item returns its table value, never panics | protects against a stub that fails open (e.g. `control_signature` serving unchecked, a stub store returning data); not against call-site drift on Linux (that's `make linux-check`) | the stub table above | n/a (no input) |
| G7 | shipped `HelperEndpoint` holds only the libxpc connector | existing `tests/build_config.rs`, unchanged | as today, for macOS builds | unchanged; on Linux `crate::platform::xpc` names the stub module (Known limit 6). A macOS build can't use the same trick: `use linux::xpc` and `mod xpc` would clash; `use linux::xpc` exists only under `cfg(target_os = "linux")` | unchanged | unchanged |
| NFR-SEC-002/003 | XPC peer check per message, fixed command set | existing; `platform/xpc.rs` (both crates) and `server/` not edited | unchanged | §8b: a move drops the per-message check | unchanged | unchanged |

## Test Table

| source | test | status |
| --- | --- | --- |
| AC1 OS calls only in `platform/` under cfg | G1 `platform_gating::os_selection_only_in_platform_files`: real tree → `[]`; red before steps 6–7: `crates/agent/src/ui/tray.rs:1499: path root objc2` (rule c) and `crates/test-support/src/bin/xpc-probe.rs:45: path root block2`, `:53: extern block` (rules c, d). G1 is the AC1 check in `make check`; the reviewer grep below is extra evidence only: `rg -n 'objc2\|security_framework\|xpc_\|SMAppService\|CoreWLAN\|core_wlan\|pfctl\|NSWorkspace' crates/*/src -g '!**/platform/**' -g '!**/platform.rs'` lists only doc comments, string data and names (closed list in impl log) | planned |
| AC1 guard rule 5 | T2 `platform_gating::cfg_check_refuses_each_unknown_construct`: table of sources defined in the test → exact violation lines: `#[cfg(target_os = "macos")] fn a(){}`, `#[cfg(made_up_key)] fn a(){}`, `#[cfg(all(test, target_arch = "x86_64"))] fn a(){}`, `#[cfg_attr(target_os = "linux", allow(dead_code))] fn a(){}`, `#[cfg_attr(test, cfg(target_vendor = "apple"))] fn a(){}`, `fn a() -> bool { cfg!(target_os = "linux") }`, `fn a() -> &'static str { std::env::consts::OS }`, `use std::env::consts::FAMILY as F;`, `#[cfg(feature)] fn a(){}` (bare `feature`), `#[cfg = "x"] fn a(){}`, an unparseable file; F1 rows, with a macOS set defined in the test (`["test_os_crate"]`, so no real name is needed): `use test_os_crate::Thing;`, `fn a() { test_os_crate::f() }`, `fn a() { ::test_os_crate::f() }`, `use test_os_crate as t;`, `extern crate test_os_crate as t;`, `fn a(_: test_os_crate::T) {}`, `impl test_os_crate::Tr for X {}`, `fn a() { test_os_crate::m!() }`, `unsafe extern "C" { fn f(); }`, `extern "C" {}`, `#[link(name = "x")] unsafe extern "C" {}`, `#[link_name = "y"] fn a(){}`; passing controls: `#[cfg(test)]`, `#[cfg(not(debug_assertions))]`, `#[cfg(any(test, unix))]`, `#[cfg(feature = "x")]`, `#[cfg(doc)]`, `#[cfg_attr(test, allow(dead_code))]`, `use libc::ENOTCONN;`, `use crate::test_os_crate::X;` (a local module, root `crate`), `fn a() { other_crate::f() }` → `[]`; T2b `platform_gating::macos_set_comes_from_metadata`: the agent's set computed from real metadata == the list in G1 (so a table change shows up here and in G3) | planned |
| AC1 file selection | T3 `platform_gating::platform_file_classifier`: `crates/agent/src/platform/x.rs`, `crates/agent/src/platform/sub/y.rs`, `crates/core/src/platform.rs` skipped; `crates/agent/src/ui/platformish.rs`, `crates/agent/src/platforms/x.rs`, `crates/agent/src/platform_x.rs` checked | planned |
| AC1 deps | G3 `platform_gating::dependency_tables_are_closed_lists` (real metadata → no outside entry) + `closed_list_refuses_each_unlisted_shape` (table: untargeted Apple crate, Linux-table crate, `cfg(unix)` table, unlisted crate → refused; listed pairs → pass) | planned |
| AC2 existing tests unchanged | `git diff origin/dev...HEAD -- '*tests*' '*_tests.rs' 'crates/*/tests/**'`: only `use`-path lines changed (expected: none at all; xpc-probe's moved file is a non-test source whose `mod tests` is unchanged) — recorded in impl log | planned |
| AC3 CredentialStore contract | C1 `crates/agent/tests/port_contracts.rs` `credential_store_contract_matches_the_fake` (macOS, worker thread): one script through `&dyn CredentialStore` — `get` missing → `NotFound`; `set`+`get` → same bytes; `set` twice → `has_password` true and one item; `set_cookie`/`get_cookie`; `set_totp`/`get_totp`; `delete_all_for_profile` → `3`; `delete_all_items` → exactly the items the script created on A, then `0`; recorded outcomes on `KeychainStore::in_file(throwaway A)` == outcomes on `MemoryCredentialStore`. **Scoping (F4):** the service stays the bundle id (task doc §4c: stored data unchanged), so the test must never reach another keychain: (1) by construction, every adapter call names one keychain (`platform/keychain.rs:6` module doc; `query()` at `:268-272` passes `.keychains(std::slice::from_ref(keychain))`, i.e. `kSecMatchSearchList` = that file only, and adds go to that keychain); (2) existing tests already run `delete_all_items` / `delete_all_for_profile` with the bundle-id service on a throwaway file on every `make check` (`delete_all_items_removes_only_our_service`, `delete_all_for_profile_removes_only_that_profile`) and `throwaway_keychain_stays_off_the_search_list` keeps the files off the user search list; (3) C1 adds `contract_touches_only_its_keychain_file`: a second throwaway keychain B is opened, the same profile id's password, cookie and TOTP plus an item of no Profile shape are planted in B under the bundle-id service, the whole script runs on A, then B holds exactly those 4 items with their exact bytes; profile ids are fresh v4 UUIDs, so `delete_all_for_profile` can't name a real Profile | planned |
| AC3 HelperLink contract | C2 `port_contracts.rs` `helper_link_pings_the_test_helper_over_xpc` (macOS, debug, login session as `xpc_helper_e2e.rs`): test Helper as a launchd job (`ocui_test_support::launchd`), `HelperEndpoint::test_service(service)` → `open()` through `Connector` → `Hello` then `Ping` → `Pong` with the Helper crate version. Runs in `make check` (not `#[ignore]`d), like `xpc_helper_e2e.rs`; it does not skip: without a `gui/<uid>` or `user/<uid>` launchd domain `ocui_test_support::launchd` panics (`no gui/<uid> or user/<uid> launchd domain: the XPC tests need a login session`), so the test fails loudly (task 030.01 Known limit 11) | planned |
| AC3 HelperInstall contract | C3 `platform/contract_tests.rs` `helper_install_adapter_outside_a_bundle`: `adapters().installer.locate(ScriptKind::Install)` from the test binary == `Err(Refusal::NotBundled)` (what `MacHelperInstaller::production()` returns outside a bundle; checked against `helper_install_tests.rs` before writing) and `uid()` == `Some(AllowedUid` of `getuid())` | planned |
| AC3 PowerEvents contract | C4 `contract_tests.rs` `power_events_wiring_and_start`: `adapters().monitors` names in order == `["power", "network", "wifi"]`; the first (`MacPowerMonitor`) `start(sink)` → `Ok(_)`. Event delivery: existing `platform/power.rs` `observer_forwards_will_sleep_and_did_wake` (unchanged; posting needs `unsafe`, allowed only in that ADR 0007 module) | planned |
| AC3 TrayUi contract | C5 `contract_tests.rs` `tray_ui_off_main_thread`: on a test thread `main_desktop()`, `main_hotkeys()`, `install_app_handlers(..)` are `None` (as before: they need the main thread); on the main thread: existing `tests/tray_quit.rs` (`--self-test-quit`) and the `--self-test-popover` test run the binary through `event_loop`, `main_desktop`, `install_app_handlers` (unchanged) | planned |
| AC4 PlatformCapabilities | T6 `ocui_core::platform` unit tests: `MACOS` all five `true` and `LINUX` all five `false`, by an exhaustive destructure (no `..`, so a new field breaks the test); `#[cfg(target_os = "macos")] current() == MACOS`; `Unsupported` `Display` == `"not supported on this OS yet"` (whole message) | planned |
| AC4 rows unchanged | existing popover, settings and render tests (`crates/core/src/popover/tests.rs`, `settings_model/tests.rs`, `crates/agent/src/ui/render_tests.rs`) unchanged and green; no diff under `crates/core/src/{popover,settings_model,ui_model}` or `crates/agent/src/ui/*_view.rs` | planned |
| AC5 Linux check | T14 `make linux-check` step 1: `cargo check --workspace --locked --target x86_64-unknown-linux-gnu` exit 0 | planned |
| AC5 / §8 Linux wiring | T14 step 2 smoke: exits and stderr lines in Design → exit 1 each, no panic message (`panicked` absent) | planned |
| F5 Kiri context | T16 `scripts/tests/linux-check.test.mjs` (node --test, run by `scripts/app-test.sh:73` in `make test`): the script run with a stub `docker` first on `PATH` that records its argv and environment: `DOCKER_CONTEXT=orbstack` → exit 2, stderr exactly `linux-check: Docker context orbstack is not allowed; use kiri`, stub never called; no `DOCKER_CONTEXT` → every recorded call has `DOCKER_CONTEXT=kiri`; `DOCKER_HOST=tcp://x` set → recorded calls have no `DOCKER_HOST`; `DOCKER_CONTEXT=kiri` → proceeds | planned |
| AC6 macOS gate | `make check` green (reviewer; implementer runs the final writing `make test` only) | planned |
| AC6 release untouched | T15 `git diff --stat origin/dev...HEAD -- .github/workflows/release.yml packaging/ scripts/release/` → empty (`scripts/release/` holds the cask's sources: `render-cask.mjs`, `local-cask.mjs`, `cask-source-check.rb`, `cask-sudo-check.mjs`; the template is `packaging/homebrew/openconnect-ui.rb.in`; F7) | planned |
| AC6 no Linux crate in Apple graph | T15 `cargo tree --workspace --locked -e normal,build,dev --prefix none --target {aarch64,x86_64}-apple-darwin` sorted, at the plan commit vs HEAD → identical; `Cargo.lock` unchanged; G3 (no Linux table) | planned |
| AC7 manual macOS smoke | human, on a `make bundle` build (connect, disconnect, auto-reconnect after Wi-Fi off/on, Keychain credentials, Helper install/uninstall, popover, Settings, hotkey, kill switch toggle) | N/A — human QA step (task §11), listed for QA |
| §8 Linux stub never panics, returns Unsupported | G4 agent `platform/linux_tests.rs` `every_stub_item_refuses` (one assertion per stub-table row, values above; `event_loop()` → `Err(Unsupported)` checked with `matches!`; `XpcConnector::open` → `ClientError::Io(Unsupported)`; `UnsupportedStore` all 16 methods → `Other(-4)`); helper `platform/linux_tests.rs` `every_stub_item_refuses` (`serve_supported` → `Err(Unsupported)`, `console_uid`/`fchown_root_wheel` → `Unsupported` kind, `is_root` → `false`, `Listener::start` reports `Invalid` once and never calls `on_peer`, `NewPeer::serve` never calls its handler, `XpcConnection::send` → `Err(LinkClosed)`, `check_requirement` → `Err(-1)`, every `pf::PlatformOps` method's value with `pfctl`/`sysctl` set to a path that doesn't exist and no process spawned, `installed_by::read` → `Err(Refusal::Missing)`, `write`/`drop_record` → `Unsupported` kind on a temp dir that stays empty, `removal::remove_files` → default report with `go_on` never called, `spawn_bootout` → `Unsupported` kind, `copy_install::install_copy` → `Err(InstallError::Unsupported)` with the destination temp dir still empty) | planned |
| F2 macOS-only Helper modules gated | the five `mod` lines carry `#[cfg(target_os = "macos")]` (read in review; on Linux T14 step 1 compiles the stubs in their place, so a missing gate or stub fails there); `git diff origin/dev...HEAD -- crates/helper/src/platform/{pf,state_file,installed_by,removal,copy_install}.rs` and their `_tests.rs` → empty | planned |
| §8 Known limit (Linux does nothing useful) | Known limit 1; smoke T14 | planned |
| §8b refusals unchanged | `crates/helper/tests/hostile.rs` (`each_hostile_shape_gets_its_error_and_helper_keeps_serving`, `other_uid_is_dropped_without_a_reply`, `other_uid_subscribe_is_dropped`), `crates/helper/tests/xpc_e2e.rs` (`other_uid_allowed_refuses_every_message`, `wrong_identifier_is_refused`, `team_clause_refuses_identifier_match`, `unsigned_x86_64_peer_is_refused`), `crates/helper/src/server/xpc_tests.rs` (`wrong_uid_message_cancels_and_is_not_served`, `other_uid_is_refused_in_process`, `removal_requests_are_unknown_commands`), core `ipc` version/unknown-command tests: unchanged files, green; `git diff origin/dev...HEAD -- crates/helper/src/platform/xpc.rs crates/helper/src/server crates/agent/src/platform/xpc.rs` empty | planned |
| §13 Refusals | same row as §8b | planned |
| §13 State transitions | N/A — no state machine changes (no diff under `crates/core/src/{tunnel.rs,reconnect,ipc}`) | N/A — no state machine changes |
| §13 Races | N/A — no new shared state; existing race tests unchanged | N/A — no new shared state |
| §13 Secrets | C1 continued `port_value_types_debug_redacted`: `format!("{:?}")` of the `Password`, `SessionCookie` and `TotpSecret` returned by `KeychainStore` through the port contains none of the planted secret strings; `format!("{:?}", UnsupportedStore)` names no field | planned |
| §13 Error paths (Linux stub) | G4 rows above | planned |
| §13 make check green, no assertion changed | AC6 + AC2 rows | planned |
| §13 contract tests | C1–C5 | planned |
| §13 OS API search | AC1 rows | planned |
| §13 cargo tree Apple | T15 | planned |
| §13 cargo check Linux | T14 | planned |
| §13 manual smoke | AC7 row | N/A — human QA step |
| §9b xpc.rs, codesign.rs, instance.rs, dock.rs, popover moved not edited | `git diff origin/dev...HEAD --stat -- crates/{agent,helper}/src/platform/{xpc,codesign,instance,dock,reopen}.rs crates/core/src/popover` → empty; their tests unchanged | planned |
| §9b `deny.toml` | `make security` (in `make check`) green; graph targets Apple-only so the table moves don't change it | planned |
| G7 unchanged | `tests/build_config.rs` `shipped_helper_endpoint_holds_only_xpc` green with `platform/mod.rs` edited | planned |
| unsafe policy | no `unsafe` added; `linux`, `adapters`, `contract_tests` modules `#[forbid(unsafe_code)]`; xpc-probe's moved file keeps its `#[allow(unsafe_code, reason)]` items (dev-only, ADR 0012) | planned |

## Threat & Probe Matrix (tested first)

| probe | shape | expected | test |
| --- | --- | --- | --- |
| P1 | the move drops the Helper's per-message peer check | `platform/xpc.rs` and `server/` have no diff; refusal tests green | §8b row |
| P2 | a Linux stub fails open (`control_signature` → `None` read as "no check") | `None` takes the controller's refusing branch (socket removed, `control_socket_unavailable kind=requirement`); existing test of that branch named in impl log; stub test asserts `None` | G4 |
| P3 | Linux Helper (root) reaches pfctl / `/Library` | gate first in `start` and `install_openconnect`; `is_root()` false on Linux | G2, G4, T14 smoke |
| P4 | a macOS build silently uses a Linux stub (cfg typo, wrong `pub use`) | C1 gets real Keychain values (not `Other(-4)`), C4 starts a real observer, T6 `current() == MACOS`, `reexports` lists compile only with the macOS names | C1, C4, T6 |
| P5 | a stub panics | every stub item called by G4 tests; clippy denies `unwrap`/`expect`/`panic` | G4 |
| P6 | G7 bypass through the `use linux::xpc` shape on macOS | clashes with `mod xpc` (E0255) unless cfg-exclusive; the line exists only under `cfg(target_os = "linux")`; G7 test green | G7 row |
| P7 | composition order or thread changes in `run` / uninstall | `adapters()` keeps constructor order; `uninstall_adapters()` called inside the thread (KeychainStore on that thread, main-thread debug check in `lazy_store` / `off_main_thread` test unchanged) | read in review + `tests/off_main_thread.rs`, `tray_quit.rs` |
| P8 | dependency move changes the macOS graph | T15 identical trees, lock unchanged | T15 |
| P9 | OS selection added outside `platform/` later | G1 | G1, T2 |
| P11 | a Helper or Agent mode on Linux reaches root-file, pfctl or Keychain code before the gate / event loop (F3) | every clap mode is a row of the entry-point table with its outcome; the five macOS-only Helper modules are Linux stubs that run nothing even if reached | T14 smoke rows, G4 helper rows |
| P12 | `make linux-check` runs on OrbStack or a `DOCKER_HOST` daemon (F5) | default context `kiri`, `DOCKER_HOST` unset for the script's calls, an `orbstack*` context refused with exit 2 before any `docker` call | T16 |
| P10 | `accesskit_winit` without its unix adapter fails on Linux | T14 step 1 (if it fails: keep it macOS-only and give the Linux module a stub `UserEvent` path — escalate before doing so, it would touch `ui/tray.rs` beyond wiring) | T14 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `crates/agent/src/main.rs` (alert, endpoint) | composition | yes (`PlatformAlert`) | T14 smoke, `single_instance.rs` |
| `crates/agent/src/uninstall.rs` | composition | yes (`uninstall_adapters`) | existing UF tests, P7 |
| `crates/agent/src/ui/tray.rs` `run`, `resumed` | composition, TrayUi | yes | C5, `tray_quit.rs` |
| `crates/agent/src/instance.rs` | `InstanceLock`, alert trait | yes (same names per OS) | `single_instance.rs`, G4 |
| `crates/agent/src/profiles.rs`, `app_settings.rs` | `app_support_dir`, `HomeError` | yes | G4, T14 |
| `runtime/{marker_file,history_file}.rs` | `platform::files` | yes | G4 |
| `runtime/{lazy_store,settings_worker,helper_client}.rs` | `debug_assert_off_main` | yes | G4, `off_main_thread.rs` |
| `runtime/control.rs` `OsPeers::token` | `peer_audit_token` | yes | G4 |
| `ui/controller.rs` `start_control_socket` | `control_signature` | yes | P2 |
| `runtime/link.rs` | `XpcConnector` | yes (file unchanged) | G7, C2, G4 |
| `crates/cli` (`HelperEndpoint::production`) | HelperLink | yes (through agent) | T14 step 1 |
| `crates/it` (excluded workspace) | HelperLink | not built by `--workspace` | Known limit 4 |
| `crates/helper/src/{lib.rs,server/}` | platform::xpc, console_uid, euid, is_root | yes | G2, G4 |
| `crates/helper/src/killswitch.rs` | `platform::pf::PlatformOps`, `state_file::StateDir` | yes (Linux stubs, file unchanged) | G4 helper, T14 |
| `crates/helper/src/self_check.rs` | `installed_by`, `removal`, `copy_check::has_acl` | yes (stubs for the first two; `copy_check` POSIX) | G4 helper, T14 |
| `crates/helper/src/lib.rs` `install_openconnect` | `copy_install::install_copy` | yes (gate + stub) | G2, G4, T14 |
| `crates/helper/src/tunnel/` | `openconnect::verify`, `process` (POSIX, ungated) | unreachable on Linux (gate) | Known limit 11 |
| every binary / clap mode | entry points | yes (entry-point table in Design) | T14 smoke |
| `crates/test-support/src/bin/xpc-probe.rs` | libxpc FFI outside `platform/` | yes (moved) | T14, helper xpc tests (binary name unchanged) |
| `crates/test-support/src/launchd.rs`, `fake_pf.rs`, `helper_imports.rs` | run `launchctl`, `mkfifo`, `otool`-class tools for tests | no (subprocess paths, not OS API bindings; dev-only) | Known limit 12 |
| core constants `PFCTL`, `SYSCTL`, `OSASCRIPT`, `openconnect::paths`, `logging::spec` | macOS paths as data | no (data, not calls) | Known limit 10 |

## Outbound order

N/A — no outbound calls or jobs change.

## Known limits

1. The Linux build compiles but does nothing useful until 052–054: the Agent exits 1 at
   `event_loop` (`cannot create the event loop: not supported on this OS yet`), the Helper exits 1 at
   start and at `--install-openconnect`, `agent --ping-helper` and `ocui` report the Helper link's
   `I/O error (Unsupported)`.
2. Linux stub ↔ call-site parity is checked only by `make linux-check` (Docker), not by `make check`
   (054 adds Linux CI).
3. `make linux-check` checks `x86_64-unknown-linux-gnu` from a container of the host's architecture
   with `PKG_CONFIG_ALLOW_CROSS=1`: nothing is linked for x86_64; the smoke builds and runs
   native-architecture binaries (aarch64 on Apple silicon). Needs network (image, rustup, crates).
4. Only libraries and binaries are checked on Linux (`cargo check --workspace`, no `--all-targets`);
   `tests/` files stay macOS-only. `crates/it` (own workspace) is not checked.
5. G1 does not read `macro_rules!` bodies or proc-macro output, `build.rs`, or runtime OS detection
   other than `std::env::consts::{OS, FAMILY}`.
6. On Linux, `crate::platform::xpc` and `XpcConnector` name the stub (the names G7's pinned
   `use xpc::XpcConnector` requires); G7's guarantee is stated for macOS builds. Linux ships nothing
   in 051; task 053 (the Linux socket transport) restates G7 for Linux.
7. `NotRespondingAlert` is declared twice, once per OS (`platform/instance.rs`, not edited per §9b,
   and `platform/linux.rs`); a later task may lift it into shared code.
8. "Returns `Unsupported`" inside port traits is the port's existing error value (stub table), not a
   new variant.
9. `PlatformCapabilities` is not read by any UI model yet (053/054 hide rows); the TrayUi "popover vs
   menu" choice is 054's.
10. macOS path and program constants in `core` (`PFCTL`, `SYSCTL`, `OSASCRIPT`, `openconnect::paths`,
    `logging::spec`) stay as data; Linux equivalents come with 052–055.
11. Four Helper platform modules stay ungated POSIX code on Linux (`ifaces`, `process`, `copy_check`,
    `openconnect`): they bind no macOS API and run no macOS tool themselves, and are unreachable on
    Linux behind the start gate; task 053 replaces the pin check and spawn for Linux (ADR 0020). The
    five that run a macOS tool or write a macOS-only location are macOS-gated (F2).
12. test-support's `launchd.rs`, `fake_pf.rs` and `helper_imports.rs` run macOS developer programs as
    subprocesses (dev-only); not moved.
13. `EguiWindow`, `ReopenGuard`, `DockGuard` and `InstanceLock` are uninhabited on Linux: their methods
    can't be called, so G4 covers their constructors (`open`, `acquire`, `install_app_handlers`) only.
14. The manual macOS smoke test is a human step.
15. `deny.toml` `[graph] targets` lists the Apple targets only, so crates that only the Linux build
    pulls in (for example `accesskit_winit`'s or gtk's Linux-only dependencies) get no licence or
    advisory check in 051; task 054 adds the Linux target there.
16. `make linux-check` needs the Kiri Docker context (or another non-OrbStack context named in
    `DOCKER_CONTEXT`); it refuses an OrbStack context.
17. `ocui list` / `connect` on Linux look for the Agent socket at the macOS data path built from
    `HOME`; with no Agent they end in ocui's existing "not running" error (connect only).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| D2 task doc §6 AC3 (orchestrator; apply only once the reviewer accepts F4's fix, the C1 scoping rows) | `Keychain round trip with a test service name` | `Keychain round trip on a throwaway keychain file, scoped to that file (service stays the bundle id, §4c)` |
| D1 | dropped: applied by the orchestrator in ec4a41ef (§1, §2, §8, §13) | — |
| D3 `docs/01-technical-specs/07-coding-standards/app.md:75-76` | `gated with \`#[cfg(target_os = "macos")]\` in \`platform/\` only, with a compile-time stub or error for other targets, so \`cargo check\` on another OS still explains what is missing.` | `gated with \`#[cfg(target_os = "macos")]\` in \`platform/\` only; Linux gets \`platform/linux.rs\` stubs under \`#[cfg(target_os = "linux")]\` that return \`ocui_core::Unsupported\` or the port's refusing value (task 051), every other OS a \`compile_error!\`. Outside platform files a \`cfg\` names only \`test\`, \`debug_assertions\`, \`doc\`, \`unix\` or \`feature\`, no path starts with a crate of the crate's macOS dependency table, and there is no \`extern\` block or \`link\` attribute (\`crates/core/tests/platform_gating.rs\`, G1).` |
| D4 `app.md:7-21` Stack | (no ports sentence) | add: `The platform ports (task 051): CredentialStore, HelperLink (\`runtime::link::Connector\`), HelperInstall (\`helper_setup::HelperInstaller\`), PowerEvents (\`runtime::system::SystemMonitor\`), TrayUi (\`ui::controller::Desktop\`, \`dock::DockPresence\` and the platform module's main-thread items) and \`ocui_core::PlatformCapabilities\`. \`make linux-check\` (not in \`check\`) checks the Linux stubs in Docker on the Kiri context (\`DOCKER_CONTEXT\` defaults to \`kiri\`; an OrbStack context is refused with exit 2); host libs \`pkg-config\` and \`libgtk-3-dev\`.` |
| D5 `app.md:31` core layout | `… and the Dock presence rule (dock, task 046)` | `… the Dock presence rule (dock, task 046) and \`platform\` (\`PlatformCapabilities\`, \`Unsupported\`; its \`current()\` is core's only \`cfg(target_os)\`, task 051)` |
| D6 `app.md:34` agent platform | `platform/ (the only place with OS-specific code; …` | `platform/ (the only place with OS-specific code; adapters.rs: the composition of the macOS adapters, task 051; linux.rs: the Linux stubs, task 051; …` |
| D7 `app.md:36` helper platform | `platform/ (incl. xpc.rs: …` | `platform/ (pf, state_file, installed_by, removal, copy_install and xpc macOS-only; linux.rs: their Linux stubs and the start gate, task 051; incl. xpc.rs: …` |
| D8 `app.md:38` test-support | `the fake-openconnect binary and its FakeDir fixture` | `the fake-openconnect binary and its FakeDir fixture, platform/xpc_probe/ (the macOS-only xpc-probe binary, task 051)` |
| D9 `app.md:42` scripts | `check-x86.sh,` | `check-x86.sh, linux-check.sh (make linux-check, task 051),` |
| D10 `app.md:247` unsafe | ``ocui-test-support` only in `src/bin/xpc-probe.rs` (dev-only)`` | ``ocui-test-support` only in `src/platform/xpc_probe/macos.rs` (dev-only)`` |
| D11 `crates/test-support/Cargo.toml:48-49` | `only the dev-only src/bin/xpc-probe.rs allows it (libxpc)` | `only the dev-only src/platform/xpc_probe/macos.rs allows it (libxpc)` |
| D12 `crates/agent/src/platform/mod.rs:1-3` doc, `:92-95` | `The Agent's OS calls. … compile_error!(… only a macOS adapter …)` | doc names the per-OS selection and the Linux stub; `compile_error!` for OSes other than macOS and Linux |
| D13 `crates/helper/src/platform/mod.rs:1-2`, `:30-33` | same shape | same |
| D14 `docs/01-technical-specs/01-architecture/architecture.md:34` | `platform/     macOS adapters for the ports (security-framework, objc2 incl. ServiceManagement, SystemConfiguration)` | `platform/     macOS adapters for the ports (security-framework, objc2 incl. ServiceManagement, SystemConfiguration); Linux stubs (task 051)` |
| D15 `architecture.md:37` | `platform/     TunnelRunner adapter: spawns pinned openconnect, writes secrets to stdin, signals` | `… signals; macOS-only modules (pf, state file, installed-by record, removal, copy install) with Linux stubs and the start gate (task 051)` |
| D16 `architecture.md` core listing | (no platform row) | `platform      PlatformCapabilities, Unsupported (task 051)` |
| D17 `crates/agent/src/lib.rs:1-25` module doc | lists macOS adapters only | adds: `On Linux the same names come from platform::linux's stubs (task 051).` |
| D18 requirements register NFR-PLAT-004 (orchestrator) | status `Planned` | per orchestrator |

## Step-by-Step Instructions

1. **core** — `crates/core/src/platform.rs` (new): `PlatformCapabilities`, `MACOS`, `LINUX`,
   `current()`, `Unsupported`; unit tests T6. `crates/core/src/lib.rs`: `pub mod platform; pub use
   platform::{PlatformCapabilities, Unsupported};`. `credentials/mod.rs` `status`: add
   `UNIMPLEMENTED: i32 = -4` (`errSecUnimplemented`; `map_status` maps it to `Other(-4)` by its
   existing default arm).
2. **G1/G3** — `crates/core/tests/platform_gating.rs` (new): T2, T3 first (red: the checker doesn't
   exist), then the real-tree test (red until steps 6–7: `ui/tray.rs` `objc2`, xpc-probe's `block2` and
   `extern` block), and G3 (red: the Helper's untargeted `block2`).
3. **Helper** — `Cargo.toml` (`block2` → macOS table); `platform/linux.rs` (incl. the `pf`,
   `state_file`, `installed_by`, `removal`, `copy_install` and `xpc` stub modules) +
   `platform/linux_tests.rs` (G4 helper, red first); `platform/macos.rs` `serve_supported`;
   `platform/mod.rs`: `#[cfg(target_os = "macos")]` on the five `mod` lines, selection; `lib.rs` gate in
   `start` and `install_openconnect`.
4. **Agent deps** — `Cargo.toml`: `nix` (features `socket`), `libc`, `accesskit_winit` →
   `[dependencies]`; keep their comments.
5. **Agent platform** — `platform/adapters.rs` (macOS composition, `install_app_handlers`,
   aliases); `platform/linux.rs` + `platform/linux_tests.rs` (G4 agent, red first); `platform/mod.rs`
   (selection, `reexports`, cfg on `MacHelperInstaller`, ungated `pub use xpc::XpcConnector`,
   `contract_tests`); `runtime/mod.rs` `pub use link::Connector as HelperLink;`.
6. **Agent shared wiring** — `ui/tray.rs` (`run`, `resumed`, `dock` field type), `uninstall.rs`,
   `main.rs`, `lib.rs` (`pub use platform::reexports::*;`, doc D17).
7. **test-support** — move `src/bin/xpc-probe.rs` → `src/platform/xpc_probe/macos.rs`
   (`git mv`, then `pub(super) fn main`); add `src/platform/xpc_probe/main.rs`; `Cargo.toml` path +
   comment D11.
8. **Contract tests** — `crates/agent/tests/port_contracts.rs` (C1, C2, secrets row),
   `crates/agent/src/platform/contract_tests.rs` (C3–C5).
9. **Linux check** — `scripts/linux-check.sh` (bash, `set -euo pipefail`, `PATH` fixed, no secrets,
   image by digest, toolchain from `rust-toolchain.toml`), `Makefile` `linux-check:` target with `##`
   help (not a prerequisite of `check`); context handling as Design (F5); run it (T14, T16).
10. **Docs** — D3–D17.
11. **Evidence** — T15 (`cargo tree` at the plan commit, from a `git archive` copy in a temp dir, vs
    HEAD; `git diff --stat` rows), AC2 diff, `node scripts/claims-scan.mjs`, `node
    scripts/merge-recheck.mjs --pre-review`, then the final writing run `make test` on a clean tree,
    lint/fmt/typecheck of touched crates through `make x CMD="..."`; round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 and G7 each have invariant, threat line, closed allow-list, default branch; G1 now checks AC1's own claim (path roots of the macOS tables, `extern` blocks, `link` attributes; F1), not only cfgs; G2's reach is the closed entry-point table (F3); §8b covered by the unchanged refusal tests named in the Test table; the new refusal (G2) exits 1 with the whole message asserted in T14 and G4 |
| 2 Kinds | pass | cfg leaves: closed list of 5 + 3 combinators, unlisted → violation (T2 `made_up_key`); dependency targets: untargeted / macOS only, any other target string refused (G3); OS selection: macOS / Linux / other → `compile_error!`; stub table rows are a closed list per item; path roots: the macOS set from metadata, everything else passes (T2 rows with `test_os_crate`); Helper modules: macOS-gated five vs POSIX four, each named (F2). Searched `rg -o 'cfg\(([a-z_]+)' -r '$1' crates/*/src -g '!**/platform/**'`: `any, config, debug_assertions, doc, feature, not, test, unix`; `config` is the call `spawn(cfg(config))` in `helper/src/tunnel/killswitch_tests.rs:69` (a function named `cfg`, not an attribute or `cfg!`, so G1 doesn't read it); the rest are in the list |
| 3 Locks | N/A — no locks added or changed |
| 4 Tests | pass | every AC, §8, §8b, §9b and §13 line has a row; human-run AC7 marked N/A with reason |
| 5 Known limits | pass | 17 limits, each uncovered sibling (it crate, test-support subprocesses, core constants, ocui's socket path) and unverified item (cross-arch link, accesskit_winit on Linux → P10, Linux deny coverage → 054) listed |
| 6 Siblings | pass | `rg -n 'platform::' crates/agent/src crates/cli/src -g '!**/platform/**'` → 39 non-comment lines in 15 files (`app_settings, instance, lib, profiles, uninstall, ui/{controller,tray}, runtime/{control,helper_client,history_file,lazy_store,link,marker_file,settings_worker,system}`; `runtime/system.rs` only in doc comments, `lib.rs` = the `reexports` change in Design); every other file is a Siblings row; `crates/cli/src` has none (it reaches the platform only through `HelperEndpoint`); `rg -n 'platform::' crates/helper/src -g '!**/platform/**'` → lib.rs, server/, killswitch.rs, self_check.rs, tunnel/; each a Siblings row (killswitch.rs, self_check.rs added in round 1; tunnel/ → Known limit 11); clap definitions read for the entry-point table (`crates/helper/src/cli.rs:45-116`, `crates/agent/src/cli.rs:27-78`, `crates/cli/src/args.rs:53-68`); `rg -ln 'objc2\|block2\|extern "C"' crates/*/src -g '!**/platform/**'` → `ui/tray.rs`, `test-support/src/bin/xpc-probe.rs` (both moved) |
| 7 Doc fixes | pass | searched `rg -n 'compile_error\|compile-time stub\|only a macOS adapter\|xpc-probe.rs\|macOS adapters for the ports\|TunnelRunner adapter' docs/01-technical-specs README.md crates/*/Cargo.toml crates/*/src/{lib.rs,platform/mod.rs}` → D3, D10–D15; layout lines D5–D9; ADR 0012's xpc-probe path is a dated record (not edited) |
| 8 Outbound order | N/A — no outbound calls or jobs |
| 4b Destructive steps | pass | C1's `delete_all_*` on the production service: scoping by construction (one keychain per call) plus a second-file survival test (F4) |
| 9 Stale text | pass | no open decision; D1 dropped (applied in ec4a41ef); P10 states the one escalation trigger instead of a guess |
