//! macOS adapter.

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;

/// The UID of the console user: the owner of `/dev/console`.
pub fn console_uid() -> io::Result<u32> {
    std::fs::metadata("/dev/console").map(|m| m.uid())
}

/// The Helper's effective UID (0 under launchd).
pub fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// Sets the owner and group of the open file to root:wheel (0:0).
pub fn fchown_root_wheel(file: &File) -> io::Result<()> {
    std::os::unix::fs::fchown(file, Some(0), Some(0))
}

/// Whether the Helper runs as root (effective UID 0).
pub fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}

/// macOS serves the Helper's XPC Mach service (the Linux stub refuses; task 051).
///
/// # Errors
/// None on macOS.
#[allow(
    clippy::unnecessary_wraps,
    reason = "the same signature as the Linux stub, which refuses"
)]
pub fn serve_supported() -> Result<(), ocui_core::Unsupported> {
    Ok(())
}
