//! The Agent's OS calls. Only this module touches the OS directly. Selected by
//! `cfg(target_os)` (task 051): on macOS the adapters below and their composition (`adapters`);
//! on Linux [`linux`]'s stubs under the same names, which return `Unsupported` or the port's
//! refusing value (tasks 052–054 add Linux adapters); every other OS is a `compile_error!`.
//! Every submodule forbids `unsafe` except `login_item` (ADR 0006), `power` (ADR 0007),
//! `ifstats` (ADR 0009), `wifi` (ADR 0010), `reopen` (ADR 0016), `dock` (ADR 0018) and `xpc`
//! (ADR 0012).

#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod adapters;

#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod codesign;
#[cfg(target_os = "macos")]
mod dock;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub mod egui_window;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub mod files;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod helper_install;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod hotkey;
#[cfg(target_os = "macos")]
mod ifstats;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod instance;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod keychain;
#[cfg(any(target_os = "linux", test))]
#[forbid(unsafe_code)]
mod linux;
#[cfg(target_os = "macos")]
mod login_item;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod macos;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod network;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod notifications;
#[cfg(target_os = "macos")]
mod power;
#[cfg(target_os = "macos")]
mod reopen;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod sso;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub mod uninstall;
#[cfg(target_os = "macos")]
mod wifi;
#[cfg(target_os = "macos")]
mod xpc;
#[cfg(target_os = "macos")]
pub use adapters::{
    PlatformDockPresence, adapters, install_app_handlers, set_tray_icon, uninstall_adapters,
    with_tray_icon,
};
#[cfg(target_os = "macos")]
pub use codesign::{control_signature, peer_audit_token};
#[cfg(target_os = "macos")]
pub use dock::{DockGuard, install as install_dock};
#[cfg(target_os = "macos")]
pub use helper_install::MacHelperInstaller;
#[cfg(target_os = "macos")]
pub use hotkey::{MacHotkeys, install_handler as install_hotkey_handler, main_hotkeys};
#[cfg(target_os = "macos")]
pub use ifstats::MacInterfaceTable;
#[cfg(target_os = "macos")]
pub use instance::{InstanceLock, MacAlert, MacAlert as PlatformAlert, NotRespondingAlert};
#[cfg(target_os = "macos")]
pub use keychain::{KeychainOpenError, KeychainStore};
#[cfg(target_os = "linux")]
pub use linux::{
    DockGuard, HomeError, InstanceLock, NotRespondingAlert, PlatformAlert, PlatformDockPresence,
    ReopenGuard, adapters, app_support_dir, control_signature, debug_assert_off_main, egui_window,
    event_loop, files, home_var, install_app_handlers, install_hotkey_handler, main_desktop,
    main_hotkeys, peer_audit_token, primary_visible_area, set_tray_icon, status_item_autosave_name,
    uninstall_adapters, with_tray_icon, xpc,
};
#[cfg(target_os = "macos")]
pub use login_item::MacLoginItem;
#[cfg(target_os = "macos")]
pub use macos::{
    HomeError, MacDockPresence, MacLocalZone, activate_app, app_support_dir, debug_assert_off_main,
    event_loop, home_var, main_desktop, primary_visible_area, status_item_autosave_name,
};
#[cfg(target_os = "macos")]
pub use network::MacNetworkMonitor;
#[cfg(target_os = "macos")]
pub use notifications::MacNotifier;
#[cfg(target_os = "macos")]
pub use power::MacPowerMonitor;
#[cfg(target_os = "macos")]
pub use reopen::{ReopenGuard, install as install_reopen_handler};
#[cfg(target_os = "macos")]
pub use sso::PinnedLauncher;
#[cfg(target_os = "macos")]
pub use uninstall::MacAppRemover;
#[cfg(target_os = "macos")]
pub use wifi::{MacLocationAccess, MacWifiInfo, MacWifiMonitor};
pub use xpc::XpcConnector;

/// The crate-root re-exports (`lib.rs`: `pub use platform::reexports::*`), one closed list per OS.
pub mod reexports {
    #[cfg(target_os = "macos")]
    pub use super::{
        InstanceLock, KeychainOpenError, KeychainStore, MacAlert, MacHelperInstaller, MacHotkeys,
        MacInterfaceTable, MacLocalZone, MacLocationAccess, MacLoginItem, MacNetworkMonitor,
        MacNotifier, MacPowerMonitor, MacWifiInfo, MacWifiMonitor, NotRespondingAlert,
        PinnedLauncher, PlatformAlert,
    };
    #[cfg(target_os = "linux")]
    pub use super::{InstanceLock, NotRespondingAlert, PlatformAlert};
}

#[cfg(all(test, target_os = "macos"))]
#[forbid(unsafe_code)]
mod contract_tests;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
compile_error!(
    "the agent's platform module has a macOS adapter and Linux stubs only (event_loop, main_desktop, adapters, uninstall_adapters, install_app_handlers, XpcConnector, …); add one for this OS"
);
