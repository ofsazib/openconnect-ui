//! The Helper's OS calls. Only this module touches the OS directly.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{console_uid, is_root};

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the helper's platform module has only a macOS adapter (console_uid, is_root); add one for this OS"
);
