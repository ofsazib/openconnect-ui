//! The Agent's OS calls. Only this module touches the OS directly. Every submodule forbids
//! `unsafe` except `login_item` (ADR 0006), `power` (ADR 0007), `ifstats` (ADR 0009), `wifi`
//! (ADR 0010), `reopen` (ADR 0016), `dock` (ADR 0018) and `xpc` (ADR 0012).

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
pub use codesign::{control_signature, peer_audit_token};
#[cfg(target_os = "macos")]
pub use dock::{DockGuard, install as install_dock};
pub use helper_install::MacHelperInstaller;
#[cfg(target_os = "macos")]
pub use hotkey::{MacHotkeys, install_handler as install_hotkey_handler, main_hotkeys};
#[cfg(target_os = "macos")]
pub use ifstats::MacInterfaceTable;
#[cfg(target_os = "macos")]
pub use instance::{InstanceLock, MacAlert, NotRespondingAlert};
#[cfg(target_os = "macos")]
pub use keychain::{KeychainOpenError, KeychainStore};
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
#[cfg(target_os = "macos")]
pub use xpc::XpcConnector;

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the agent's platform module has only a macOS adapter (event_loop, home_var, app_support_dir, files, debug_assert_off_main, activate_app, MacDesktop, KeychainStore, MacLoginItem, EguiWindow, MacPowerMonitor, MacNetworkMonitor, MacNotifier, PinnedLauncher, MacInterfaceTable, MacLocalZone, MacWifiInfo, MacWifiMonitor, MacLocationAccess, MacHotkeys, install_hotkey_handler, main_hotkeys, XpcConnector, MacHelperInstaller, control_signature, peer_audit_token, InstanceLock, MacAlert, install_reopen_handler, status_item_autosave_name, MacAppRemover, MacDockPresence, install_dock); add one for this OS"
);
