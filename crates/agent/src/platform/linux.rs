//! The Linux stubs of the Agent's platform module (task 051, ADR 0020): the same item names the
//! shared code takes from `crate::platform` on macOS, each returning the value of task 051's stub
//! table (`Unsupported`, or the port's refusing value). No Linux behaviour yet: [`event_loop`]
//! refuses, so a menu-bar launch exits 1 before any window, worker or file; the Helper link
//! ([`xpc::XpcConnector`]) opens nothing (tasks 052–054 add Linux adapters). Compiled on Linux,
//! and in macOS test builds so its tests run in `make check`; it makes no OS call.

#![allow(
    clippy::unused_self,
    reason = "each stub keeps its macOS adapter's signature, so the shared callers compile on both"
)]

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ocui_core::Unsupported;
use ocui_core::credentials::{CredentialError, CredentialStore, Password, SessionCookie, status};
use ocui_core::dock::{DockPresence, Policy};
use ocui_core::helper_setup::{
    AdminArgv, AllowedUid, CheckedScript, HelperInstaller, InstallOutcome, Refusal, ScriptKind,
};
use ocui_core::history::LocalZone;
use ocui_core::hotkey::{HotkeyError, Hotkeys, Shortcut};
use ocui_core::instance::{LockProblem, LockTry};
use ocui_core::login_item::{AppLocation, LoginItem, LoginItemError};
use ocui_core::notify::{AuthAnswer, Notice, Notifier};
use ocui_core::openconnect::sso::AuthArgs;
use ocui_core::popover::Rect;
use ocui_core::profile::{ProfileId, Username};
use ocui_core::totp::TotpSecret;
use ocui_core::traffic::{IfEntry, IfError, InterfaceTable};
use ocui_core::trust::{LocationAccess, LocationAuth, SsidRead, WifiInfo, WifiReading};
use ocui_core::trust_model::MismatchChoice;
use ocui_core::ui_model::QuitChoice;
use ocui_core::uninstall::{AppRemover, RemoveError, TrashError, UserDir};
use winit::event_loop::EventLoop;

use crate::runtime::UiSink;
use crate::runtime::control::{ControlSignature, Token};
use crate::runtime::sso::{KillCell, LaunchError, Launcher, SignInChild};
use crate::runtime::system::{MonitorError, MonitorGuard, SystemMonitor, SystemSink};
use crate::ui::controller::Desktop;
use crate::ui::tray::UserEvent;

/// Linux: refused (no menu-bar adapter yet).
///
/// # Errors
/// Always [`Unsupported`].
pub fn event_loop() -> Result<EventLoop<UserEvent>, Unsupported> {
    Err(Unsupported)
}

/// Linux: no main-thread desktop (`None`).
#[must_use]
pub fn main_desktop() -> Option<UnsupportedDesktop> {
    None
}

/// Linux: no screen area (`None`).
#[must_use]
pub fn primary_visible_area() -> Option<Rect> {
    None
}

/// Linux: no autosave name (`None`).
#[must_use]
pub fn status_item_autosave_name(_tray: &tray_icon::TrayIcon) -> Option<String> {
    None
}

/// Linux: the builder with `icon` as a plain image (unreachable: no item is built while
/// [`event_loop`] refuses).
#[must_use]
pub fn with_tray_icon(
    builder: tray_icon::TrayIconBuilder,
    icon: tray_icon::Icon,
) -> tray_icon::TrayIconBuilder {
    builder.with_icon(icon)
}

/// Linux: sets `icon` as a plain image (unreachable: no item is built while [`event_loop`]
/// refuses).
///
/// # Errors
/// tray-icon's error.
pub fn set_tray_icon(tray: &tray_icon::TrayIcon, icon: tray_icon::Icon) -> tray_icon::Result<()> {
    tray.set_icon(Some(icon))
}

/// Linux: nothing is installed; `sink` is never called.
pub fn install_app_handlers(_sink: &dyn Fn() -> Arc<dyn UiSink>) -> Option<AppHandlers> {
    None
}

/// Linux: does nothing; `on_press` is never called.
pub fn install_hotkey_handler(on_press: impl Fn() + Send + Sync + 'static) {
    drop(on_press);
}

/// Linux: no hotkey manager (`None`).
#[must_use]
pub fn main_hotkeys() -> Option<UnsupportedHotkeys> {
    None
}

/// Linux: no Agent home until task 052 (`None`: logs go to stderr).
#[must_use]
pub fn home_var() -> Option<OsString> {
    None
}

/// Linux: no data directory until task 052.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("HOME is unset, empty or not an absolute path")]
pub struct HomeError;

/// Linux: no data directory (`Err(HomeError)`): no Profile or settings file is read or written.
///
/// # Errors
/// Always [`HomeError`].
pub fn app_support_dir() -> Result<PathBuf, HomeError> {
    Err(HomeError)
}

/// Linux: does nothing (no main-thread notion without `AppKit`).
pub fn debug_assert_off_main(_what: &str) {}

/// Linux: `None`, which makes the controller refuse the control socket
/// (`control_socket_unavailable kind=requirement`).
#[must_use]
pub fn control_signature() -> Option<ControlSignature> {
    None
}

/// Linux: refused (`Unsupported`).
///
/// # Errors
/// Always `io::ErrorKind::Unsupported`.
pub fn peer_audit_token(_socket: &impl std::os::fd::AsFd) -> io::Result<Token> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The main-thread handlers (never built on Linux: their parts are uninhabited).
#[cfg_attr(
    test,
    allow(dead_code, reason = "never built: its parts are uninhabited")
)]
pub struct AppHandlers {
    /// The reopen handler.
    pub reopen: ReopenGuard,
    /// The Dock presence adapter.
    pub presence: PlatformDockPresence,
    /// The Dock handlers.
    pub dock_guard: DockGuard,
}

/// No reopen handler exists on Linux (uninhabited).
#[derive(Debug)]
pub enum ReopenGuard {}

/// No Dock handlers exist on Linux (uninhabited).
#[derive(Debug)]
pub enum DockGuard {}

/// The Dock presence adapter `ui::tray` drives.
pub type PlatformDockPresence = NoDock;

/// Linux: no Dock; every policy change is refused (`false`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoDock;

impl DockPresence for NoDock {
    fn set(&self, _policy: Policy) -> bool {
        false
    }
}

/// Linux: the menu's OS side refuses every question.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedDesktop;

impl Desktop for UnsupportedDesktop {
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::Cancel
    }
    fn open_folder(&self, _dir: &Path) -> bool {
        false
    }
    fn mismatch_alert(&self, _name: &str) -> MismatchChoice {
        MismatchChoice::Cancel
    }
    fn choose_xml_file(&self) -> Option<PathBuf> {
        None
    }
    fn app_in_front(&self) -> bool {
        false
    }
}

/// Linux: every hotkey call fails (`ManagerFailed`).
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedHotkeys;

impl Hotkeys for UnsupportedHotkeys {
    fn register(&mut self, _shortcut: Shortcut) -> Result<(), HotkeyError> {
        Err(HotkeyError::ManagerFailed)
    }
    fn unregister(&mut self) -> Result<(), HotkeyError> {
        Err(HotkeyError::ManagerFailed)
    }
    fn probe(&mut self, _shortcut: Shortcut) -> Result<(), HotkeyError> {
        Err(HotkeyError::ManagerFailed)
    }
}

/// The single-instance lock: never held on Linux (uninhabited).
#[derive(Debug)]
pub enum InstanceLock {}

impl InstanceLock {
    /// Linux: `Unavailable(NoHome)` (no data directory).
    #[must_use]
    pub fn acquire(_dir: &Path) -> LockTry<Self> {
        LockTry::Unavailable(LockProblem::NoHome)
    }
}

/// Shows the not-responding alert (the macOS port's shape, declared again here because
/// `platform/instance.rs` is macOS-only and not edited; task 051 Known limit 7).
pub trait NotRespondingAlert {
    /// Shows `text` and returns when it is dismissed.
    fn show(&self, text: &str);
}

/// Linux: shows nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlatformAlert;

impl NotRespondingAlert for PlatformAlert {
    fn show(&self, _text: &str) {}
}

/// The Linux credential store: every call refused with `errSecUnimplemented` (no item is
/// stored or read; task 052 adds the Secret Service store).
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedStore;

const UNSUPPORTED_STORE: CredentialError = CredentialError::Other(status::UNIMPLEMENTED);

impl CredentialStore for UnsupportedStore {
    fn get(&self, _id: ProfileId, _username: &Username) -> Result<Password, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn set(
        &self,
        _id: ProfileId,
        _username: &Username,
        _password: &Password,
    ) -> Result<(), CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn delete(&self, _id: ProfileId, _username: &Username) -> Result<(), CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn has_password(&self, _id: ProfileId, _username: &Username) -> Result<bool, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn delete_all_for_profile(&self, _id: ProfileId) -> Result<usize, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn get_cookie(&self, _id: ProfileId) -> Result<SessionCookie, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn set_cookie(&self, _id: ProfileId, _cookie: &SessionCookie) -> Result<(), CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn delete_cookie(&self, _id: ProfileId) -> Result<(), CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn get_totp(&self, _id: ProfileId) -> Result<TotpSecret, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn set_totp(&self, _id: ProfileId, _secret: &TotpSecret) -> Result<(), CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn delete_totp(&self, _id: ProfileId) -> Result<(), CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
    fn has_totp(&self, _id: ProfileId) -> Result<bool, CredentialError> {
        Err(UNSUPPORTED_STORE)
    }
}

/// Linux: no login item (status 0, every change refused).
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedLoginItem;

impl LoginItem for UnsupportedLoginItem {
    fn status(&self) -> isize {
        0
    }
    fn register(&self) -> Result<(), LoginItemError> {
        Err(LoginItemError::Other(status::UNIMPLEMENTED as isize))
    }
    fn unregister(&self) -> Result<(), LoginItemError> {
        Err(LoginItemError::Other(status::UNIMPLEMENTED as isize))
    }
    fn open_login_items(&self) {}
    fn location(&self) -> AppLocation {
        AppLocation::NotBundled
    }
}

/// Linux: a monitor the OS refuses (named as its macOS counterpart).
#[derive(Debug, Clone, Copy)]
pub struct UnsupportedMonitor {
    name: &'static str,
}

impl SystemMonitor for UnsupportedMonitor {
    fn start(&self, _sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError> {
        Err(MonitorError::Refused)
    }
    fn name(&self) -> &'static str {
        self.name
    }
}

/// Linux: no notifications (authorization `Unavailable`, posts dropped).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn request_authorization(&self, answer: Box<dyn FnOnce(AuthAnswer) + Send>) {
        answer(AuthAnswer::Unavailable);
    }
    fn post(&self, _notice: &Notice) {}
}

/// Linux: no SSO sign-in (nothing spawned).
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedLauncher;

impl Launcher for UnsupportedLauncher {
    fn launch(&self, _args: &AuthArgs, _cell: &KillCell) -> Result<SignInChild, LaunchError> {
        Err(LaunchError::Spawn(io::ErrorKind::Unsupported))
    }
}

/// Linux: no Wi-Fi reading.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoWifi;

impl WifiInfo for NoWifi {
    fn read(&self, _want_ssid: bool) -> WifiReading {
        WifiReading {
            auth: LocationAuth::Unknown,
            ssid: SsidRead::NotRead,
        }
    }
}

/// Linux: no Location authorization.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoLocation;

impl LocationAccess for NoLocation {
    fn request(&self) {}
    fn open_settings(&self) -> bool {
        false
    }
}

/// Linux: no interface table (`ENOSYS`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoInterfaces;

impl InterfaceTable for NoInterfaces {
    fn entries(&self) -> Result<Vec<IfEntry>, IfError> {
        Err(IfError::Os(libc::ENOSYS))
    }
}

/// Linux: UTC.
#[derive(Debug, Default, Clone, Copy)]
pub struct UtcZone;

impl LocalZone for UtcZone {
    fn offset_secs(&self, _unix: u64) -> i32 {
        0
    }
}

/// Linux: no Helper install (no bundle).
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedInstaller;

impl HelperInstaller for UnsupportedInstaller {
    fn locate(&self, _kind: ScriptKind) -> Result<CheckedScript, Refusal> {
        Err(Refusal::NotBundled)
    }
    fn uid(&self) -> Option<AllowedUid> {
        None
    }
    fn run(&self, _argv: &AdminArgv) -> InstallOutcome {
        InstallOutcome::Refused(Refusal::NotBundled)
    }
}

/// Linux: nothing is removed.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoRemover;

impl AppRemover for NoRemover {
    fn remove_user_dir(&self, _dir: UserDir) -> Result<(), RemoveError> {
        Err(RemoveError::NoHome)
    }
    fn trash_app(&self) -> Result<(), TrashError> {
        Err(TrashError::NotBundled)
    }
}

/// The adapters `ui::tray::run` hands to the controller (the macOS struct's shape).
pub struct Adapters {
    /// The credential store.
    pub store: Arc<dyn CredentialStore>,
    /// The login item.
    pub login_item: Arc<dyn LoginItem>,
    /// The monitors.
    pub monitors: Vec<Box<dyn SystemMonitor>>,
    /// The notification adapter.
    pub notifier: Box<dyn Notifier>,
    /// The SSO launcher.
    pub launcher: Arc<dyn Launcher>,
    /// The Wi-Fi reader.
    pub wifi: Arc<dyn WifiInfo>,
    /// The Location adapter.
    pub location: Box<dyn LocationAccess>,
    /// The interface table.
    pub table: Arc<dyn InterfaceTable>,
    /// The time zone.
    pub zone: Arc<dyn LocalZone>,
    /// The Helper installer.
    pub installer: Arc<dyn HelperInstaller>,
    /// Whether the app is translocated.
    pub translocated: bool,
}

/// The Linux stubs, in the macOS adapters' order.
#[must_use]
pub fn adapters() -> Adapters {
    Adapters {
        store: Arc::new(UnsupportedStore),
        login_item: Arc::new(UnsupportedLoginItem),
        monitors: ["power", "network", "wifi"]
            .into_iter()
            .map(|name| Box::new(UnsupportedMonitor { name }) as Box<dyn SystemMonitor>)
            .collect(),
        notifier: Box::new(NoNotifier),
        launcher: Arc::new(UnsupportedLauncher),
        wifi: Arc::new(NoWifi),
        location: Box::new(NoLocation),
        table: Arc::new(NoInterfaces),
        zone: Arc::new(UtcZone),
        installer: Arc::new(UnsupportedInstaller),
        translocated: uninstall::running_app_translocated(),
    }
}

/// What the uninstall's post-quit steps use (the macOS struct's shape).
pub struct UninstallAdapters {
    /// The credential store: none on Linux.
    pub store: Option<Box<dyn CredentialStore>>,
    /// The remover.
    pub remover: Box<dyn AppRemover>,
    /// The login item.
    pub login_item: Box<dyn LoginItem>,
}

/// The Linux uninstall stubs: no store, nothing removed.
#[must_use]
pub fn uninstall_adapters() -> UninstallAdapters {
    UninstallAdapters {
        store: None,
        remover: Box::new(NoRemover),
        login_item: Box::new(UnsupportedLoginItem),
    }
}

/// The marker and history files' open calls: refused on Linux.
pub mod files {
    use std::fs::File;
    use std::io;
    use std::path::Path;

    /// Linux: refused (`Unsupported`).
    ///
    /// # Errors
    /// Always `io::ErrorKind::Unsupported`.
    pub fn open_read_nofollow(_path: &Path) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Linux: refused (`Unsupported`).
    ///
    /// # Errors
    /// Always `io::ErrorKind::Unsupported`.
    pub fn open_dir_nonblock(_path: &Path) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Linux: `false` (no open call is made, so no refusal is a symlink one).
    #[must_use]
    pub fn is_symlink_refusal(_e: &io::Error) -> bool {
        false
    }
}

/// The uninstall's platform queries.
pub mod uninstall {
    /// Linux: `false` (no app bundle).
    #[must_use]
    pub fn running_app_translocated() -> bool {
        false
    }
}

/// The Helper link on Linux: opens nothing (the name `xpc::XpcConnector` is the one
/// `runtime/link.rs` and its pinned copy in `tests/build_config.rs` use; task 053 adds the Linux
/// transport).
pub mod xpc {
    use std::io;

    use ocui_core::ipc::MachServiceName;

    use crate::runtime::helper_client::ClientError;
    use crate::runtime::link::{Connector, Link};

    /// The Linux stand-in for the libxpc connector.
    #[derive(Debug)]
    pub struct XpcConnector {
        service: MachServiceName,
    }

    impl XpcConnector {
        /// Holds `service`; nothing is looked up.
        #[must_use]
        pub fn new(service: MachServiceName, _privileged: bool) -> Self {
            Self { service }
        }
    }

    impl Connector for XpcConnector {
        fn open(&self) -> Result<Link, ClientError> {
            Err(ClientError::Io(io::ErrorKind::Unsupported))
        }

        fn name(&self) -> String {
            self.service.to_string()
        }
    }
}

/// The egui window on Linux: never opened.
pub mod egui_window {
    use std::time::Instant;

    use ocui_core::theme::Appearance;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
    use winit::window::{WindowAttributes, WindowId};

    use crate::ui::tray::UserEvent;

    /// Why a window could not be opened on Linux (closed list of one).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
    pub enum WindowError {
        /// No Linux window adapter yet.
        #[error("not supported on this OS yet")]
        Unsupported,
    }

    /// No window exists on Linux (uninhabited: no method can be called).
    pub enum EguiWindow {}

    #[cfg_attr(
        test,
        allow(
            dead_code,
            reason = "uninhabited: no value exists, so no method is called"
        )
    )]
    impl EguiWindow {
        /// Linux: refused.
        ///
        /// # Errors
        /// Always [`WindowError::Unsupported`].
        pub fn open(
            _event_loop: &ActiveEventLoop,
            _attrs: WindowAttributes,
            _proxy: EventLoopProxy<UserEvent>,
        ) -> Result<Self, WindowError> {
            Err(WindowError::Unsupported)
        }

        /// Unreachable (uninhabited).
        #[must_use]
        pub fn id(&self) -> WindowId {
            match *self {}
        }

        /// Unreachable (uninhabited).
        #[must_use]
        pub fn egui_ctx(&self) -> &egui::Context {
            match *self {}
        }

        /// Unreachable (uninhabited).
        #[must_use]
        pub fn appearance(&self) -> Appearance {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn set_title(&self, _title: &str) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn request_redraw(&self) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn focus(&self) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        #[must_use]
        pub fn outer_frame(&self) -> Option<ocui_core::popover::Rect> {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn set_outer_position(&self, _at: winit::dpi::LogicalPosition<f64>) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn request_inner_size(&self, _size: winit::dpi::LogicalSize<f64>) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn on_event(&mut self, _event: &WindowEvent) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn on_accesskit(&mut self, _event: &accesskit_winit::WindowEvent) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        #[must_use]
        pub fn repaint_at(&self) -> Option<Instant> {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn poll_repaint(&self, _now: Instant) {
            match *self {}
        }

        /// Unreachable (uninhabited).
        pub fn frame(&mut self, _run_ui: impl FnMut(&mut egui::Ui)) {
            match *self {}
        }
    }

    /// Linux: no appearance change (`None`).
    #[must_use]
    pub const fn appearance_change(_event: &WindowEvent) -> Option<Appearance> {
        None
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
