//! macOS adapter.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use nix::fcntl::OFlag;

/// The UID of the console user: the owner of `/dev/console`.
pub fn console_uid() -> io::Result<u32> {
    std::fs::metadata("/dev/console").map(|m| m.uid())
}

/// The Helper's effective UID (0 under launchd).
pub fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// Opens `path` read-only as a directory without following a symlink in its last component
/// (`O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK`).
pub fn open_dir_nofollow(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK).bits())
        .open(path)
}

/// Sets the owner of `path` itself (never a symlink's target) to `uid`; the group is unchanged.
pub fn lchown(path: &Path, uid: u32) -> io::Result<()> {
    std::os::unix::fs::lchown(path, Some(uid), None)
}

/// Sets the owner and group of the open file to root:wheel (0:0).
pub fn fchown_root_wheel(file: &File) -> io::Result<()> {
    std::os::unix::fs::fchown(file, Some(0), Some(0))
}

/// Whether the Helper runs as root (effective UID 0).
pub fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}
