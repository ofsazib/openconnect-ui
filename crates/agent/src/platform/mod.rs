//! The Agent's OS calls. Only this module touches the OS directly.

#[cfg(target_os = "macos")]
pub mod egui_window;
#[cfg(target_os = "macos")]
pub mod files;
#[cfg(target_os = "macos")]
mod keychain;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use keychain::{KeychainOpenError, KeychainStore};
#[cfg(target_os = "macos")]
pub use macos::{
    HomeError, activate_app, app_support_dir, debug_assert_off_main, event_loop, home_var,
    main_desktop,
};

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the agent's platform module has only a macOS adapter (event_loop, home_var, app_support_dir, files, debug_assert_off_main, activate_app, MacDesktop, KeychainStore, EguiWindow); add one for this OS"
);
