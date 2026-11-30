//! The Helper's OS calls. Only this module touches the OS directly.

#[cfg(target_os = "macos")]
pub mod codesign;
pub(crate) mod copy_check;
pub(crate) mod copy_install;
pub(crate) mod ifaces;
#[cfg(target_os = "macos")]
mod macos;
pub mod openconnect;
pub(crate) mod pf;
pub mod process;
pub(crate) mod state_file;
#[cfg(target_os = "macos")]
pub use macos::{console_uid, euid, fchown_root_wheel, is_root, lchown, open_dir_nofollow};

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the helper's platform module has only a macOS adapter (console_uid, euid, is_root, open_dir_nofollow, lchown, fchown_root_wheel, and codesign: the peer's audit token and signature check); add one for this OS"
);
