//! The Agent's OS calls. Only this module touches the OS directly.

#[cfg(target_os = "macos")]
mod keychain;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use keychain::{KeychainOpenError, KeychainStore};
#[cfg(target_os = "macos")]
pub use macos::{HomeError, app_support_dir, event_loop, home_var};

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the agent's platform module has only a macOS adapter (event_loop, home_var, app_support_dir, KeychainStore); add one for this OS"
);
