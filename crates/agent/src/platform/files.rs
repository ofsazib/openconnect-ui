//! File opens with POSIX flags std has no names for (task 010 r2 F1: the cancelled-drop
//! marker).

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use nix::errno::Errno;
use nix::fcntl::OFlag;

/// Opens `path` read-only with `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`: a symlink in the last
/// component fails the open ([`is_symlink_refusal`]), and a FIFO doesn't block it.
pub fn open_read_nofollow(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_NOCTTY).bits())
        .open(path)
}

/// Opens `path` read-only as a directory with `O_DIRECTORY | O_NONBLOCK`: anything but a
/// directory fails the open without blocking.
pub fn open_dir_nonblock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_DIRECTORY | OFlag::O_NONBLOCK).bits())
        .open(path)
}

/// Whether `e` is the `ELOOP` of an `O_NOFOLLOW` open of a symlink.
pub fn is_symlink_refusal(e: &io::Error) -> bool {
    e.raw_os_error() == Some(Errno::ELOOP as i32)
}
