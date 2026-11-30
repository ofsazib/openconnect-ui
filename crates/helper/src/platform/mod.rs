//! The Helper's OS calls. Only this module touches the OS directly. Every submodule forbids
//! `unsafe` except `xpc` (ADR 0012, task 030.01).

#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub mod codesign;
#[forbid(unsafe_code)]
pub(crate) mod copy_check;
#[forbid(unsafe_code)]
pub(crate) mod copy_install;
#[forbid(unsafe_code)]
pub(crate) mod ifaces;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod macos;
#[forbid(unsafe_code)]
pub mod openconnect;
#[forbid(unsafe_code)]
pub(crate) mod pf;
#[forbid(unsafe_code)]
pub mod process;
#[forbid(unsafe_code)]
pub(crate) mod state_file;
#[cfg(target_os = "macos")]
pub mod xpc;
#[cfg(target_os = "macos")]
pub use macos::{console_uid, euid, fchown_root_wheel, is_root, lchown, open_dir_nofollow};

#[cfg(not(target_os = "macos"))]
compile_error!(
    "the helper's platform module has only a macOS adapter (console_uid, euid, is_root, open_dir_nofollow, lchown, fchown_root_wheel, codesign: the peer's audit token and signature check, and xpc: the libxpc listener); add one for this OS"
);
