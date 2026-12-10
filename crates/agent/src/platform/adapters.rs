//! The macOS composition of the platform adapters (task 051): what `ui::tray::run`, the
//! uninstall's post-quit steps and `TrayApp::resumed` take from the platform, built with the same
//! constructors in the same order as before the move. The Linux module builds the same structs
//! from its stubs.

use std::sync::Arc;

use objc2::MainThreadMarker;
use ocui_core::credentials::CredentialStore;
use ocui_core::helper_setup::HelperInstaller;
use ocui_core::history::LocalZone;
use ocui_core::login_item::LoginItem;
use ocui_core::notify::Notifier;
use ocui_core::traffic::InterfaceTable;
use ocui_core::trust::{LocationAccess, WifiInfo};
use ocui_core::uninstall::AppRemover;

use super::{
    DockGuard, KeychainStore, MacAppRemover, MacDockPresence, MacHelperInstaller,
    MacInterfaceTable, MacLocalZone, MacLocationAccess, MacLoginItem, MacNetworkMonitor,
    MacNotifier, MacPowerMonitor, MacWifiInfo, MacWifiMonitor, PinnedLauncher, ReopenGuard,
};
use crate::runtime::UiSink;
use crate::runtime::lazy_store::LazyStore;
use crate::runtime::sso::Launcher;
use crate::runtime::system::SystemMonitor;

/// The menu-bar item's builder with `icon` drawn as a template image (task 043's
/// `with_icon_templated`, moved here from `ui::tray` in task 051).
#[must_use]
pub fn with_tray_icon(
    builder: tray_icon::TrayIconBuilder,
    icon: tray_icon::Icon,
) -> tray_icon::TrayIconBuilder {
    builder.with_icon_templated(icon)
}

/// Sets the menu-bar item's icon as a template image (`set_icon_templated`, moved here from
/// `ui::tray` in task 051).
///
/// # Errors
/// tray-icon's error.
pub fn set_tray_icon(tray: &tray_icon::TrayIcon, icon: tray_icon::Icon) -> tray_icon::Result<()> {
    tray.set_icon_templated(Some(icon))
}

/// The Dock presence adapter `ui::tray` drives (`DockDriver<PlatformDockPresence>`).
pub type PlatformDockPresence = MacDockPresence;

/// The adapters `ui::tray::run` hands to the controller.
pub struct Adapters {
    /// The credential store (the login keychain, opened on first use off the main thread).
    pub store: Arc<dyn CredentialStore>,
    /// The login item.
    pub login_item: Arc<dyn LoginItem>,
    /// The sleep/wake, network and Wi-Fi monitors, in that order.
    pub monitors: Vec<Box<dyn SystemMonitor>>,
    /// The notification adapter.
    pub notifier: Box<dyn Notifier>,
    /// The SSO sign-in launcher.
    pub launcher: Arc<dyn Launcher>,
    /// The Wi-Fi name reader.
    pub wifi: Arc<dyn WifiInfo>,
    /// The Location authorization adapter.
    pub location: Box<dyn LocationAccess>,
    /// The interface counter reader.
    pub table: Arc<dyn InterfaceTable>,
    /// The local time zone.
    pub zone: Arc<dyn LocalZone>,
    /// The Helper installer.
    pub installer: Arc<dyn HelperInstaller>,
    /// Whether the running app is translocated.
    pub translocated: bool,
}

/// The macOS adapters, built as `ui::tray::run` built them before task 051.
#[must_use]
pub fn adapters() -> Adapters {
    Adapters {
        store: Arc::new(LazyStore::new(KeychainStore::login)),
        login_item: Arc::new(MacLoginItem),
        monitors: vec![
            Box::new(MacPowerMonitor),
            Box::new(MacNetworkMonitor),
            Box::new(MacWifiMonitor),
        ],
        notifier: Box::new(MacNotifier::new()),
        launcher: Arc::new(PinnedLauncher::production()),
        wifi: Arc::new(MacWifiInfo),
        location: Box::new(MacLocationAccess::default()),
        table: Arc::new(MacInterfaceTable),
        zone: Arc::new(MacLocalZone),
        installer: Arc::new(MacHelperInstaller::production()),
        translocated: super::uninstall::running_app_translocated(),
    }
}

/// What the uninstall's post-quit steps use.
pub struct UninstallAdapters {
    /// The login keychain store, when it opens.
    pub store: Option<Box<dyn CredentialStore>>,
    /// The data folders' and the app's remover.
    pub remover: Box<dyn AppRemover>,
    /// The login item.
    pub login_item: Box<dyn LoginItem>,
}

/// The macOS uninstall adapters; call it on the uninstall thread (it opens the login keychain).
#[must_use]
pub fn uninstall_adapters() -> UninstallAdapters {
    UninstallAdapters {
        store: KeychainStore::login()
            .ok()
            .map(|s| Box::new(s) as Box<dyn CredentialStore>),
        remover: Box::new(MacAppRemover::production()),
        login_item: Box::new(MacLoginItem),
    }
}

/// The main-thread handlers `TrayApp::resumed` installs once the loop runs.
pub struct AppHandlers {
    /// The reopen Apple event handler (task 037).
    pub reopen: ReopenGuard,
    /// The Dock presence adapter (task 046).
    pub presence: PlatformDockPresence,
    /// The Dock menu and quit handler (task 046).
    pub dock_guard: DockGuard,
}

/// Installs the reopen handler, then makes the Dock presence and installs the Dock handlers, each
/// handler with its own `sink()`; `None` off the main thread (nothing installed).
pub fn install_app_handlers(sink: &dyn Fn() -> Arc<dyn UiSink>) -> Option<AppHandlers> {
    let mtm = MainThreadMarker::new()?;
    let reopen = super::install_reopen_handler(mtm, sink());
    let presence = MacDockPresence::new(mtm);
    let dock_guard = super::install_dock(mtm, sink());
    Some(AppHandlers {
        reopen,
        presence,
        dock_guard,
    })
}
