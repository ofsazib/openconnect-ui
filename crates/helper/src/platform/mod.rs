//! The Helper's OS calls. Only this module touches the OS directly. Selected by
//! `cfg(target_os)` (task 051): on macOS the adapters below; on Linux [`linux`]'s stubs, which
//! return `Unsupported` or the port's refusing value and run nothing (task 053 adds the Linux
//! transport); every other OS is a `compile_error!`. `pf`, `state_file`, `installed_by`,
//! `removal` and `copy_install` run a macOS tool or write a macOS-only location, so they are
//! macOS-only, with `ifaces` (its one caller is `pf`) and `fchown_root_wheel` (its callers are
//! `installed_by` and `state_file`); `copy_check`, `openconnect` and `process` are POSIX code
//! compiled on both (unreachable on Linux behind [`serve_supported`]). Every submodule forbids `unsafe` except
//! `xpc` (ADR 0012, task 030.01).

#[forbid(unsafe_code)]
pub(crate) mod copy_check;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub(crate) mod copy_install;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub(crate) mod ifaces;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub(crate) mod installed_by;
#[cfg(any(target_os = "linux", test))]
#[forbid(unsafe_code)]
mod linux;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod macos;
#[forbid(unsafe_code)]
pub mod openconnect;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub(crate) mod pf;
#[forbid(unsafe_code)]
pub mod process;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub(crate) mod removal;
#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
pub(crate) mod state_file;
#[cfg(target_os = "macos")]
pub mod xpc;
#[cfg(target_os = "linux")]
pub use linux::{console_uid, euid, is_root, serve_supported, xpc};
#[cfg(target_os = "linux")]
pub(crate) use linux::{copy_install, installed_by, pf, removal, state_file};
#[cfg(target_os = "macos")]
pub use macos::{console_uid, euid, fchown_root_wheel, is_root, serve_supported};

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
compile_error!(
    "the helper's platform module has a macOS adapter and Linux stubs only (console_uid, euid, is_root, serve_supported, xpc, pf, state_file, installed_by, removal, copy_install); add one for this OS"
);
