//! macOS adapter.

use std::io;
use std::os::unix::fs::MetadataExt;

/// The UID of the console user: the owner of `/dev/console`.
pub fn console_uid() -> io::Result<u32> {
    std::fs::metadata("/dev/console").map(|m| m.uid())
}

/// Whether the Helper runs as root (effective UID 0).
pub fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}
