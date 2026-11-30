//! The kill switch's state file `killswitch.toml` (task 032, Guard 2).
//!
//! The directory passes only when `lstat` finds a real directory (not a symlink) owned by the
//! required uid with no group or other permission bit (`mode & 0o077 == 0`); [`StateDir::ensure`]
//! creates a missing one with mode 0700 (root:wheel when the Helper is root). The file is
//! trusted only when it opens with `O_NOFOLLOW | O_NONBLOCK` and its `fstat` is a regular file
//! owned by the required uid, mode exactly 0600, one link, at most `MAX_STATE_BYTES`, and its text
//! passes `ocui_core::killswitch::state::decode`; every other shape is `Tampered`. A write goes
//! to `killswitch.toml.new` (`O_CREAT | O_EXCL | O_NOFOLLOW`, 0600, a leftover one unlinked
//! first), is synced, then renamed over the file (a symlink there is replaced, its target left
//! alone).

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::PathBuf;

use nix::fcntl::OFlag;
use ocui_core::killswitch::state::{decode, encode};
use ocui_core::killswitch::{MAX_STATE_BYTES, StateRead, StateRecord};

/// The state file's name.
pub(crate) const FILE_NAME: &str = "killswitch.toml";
const TEMP_NAME: &str = "killswitch.toml.new";

/// The state directory and the owner its contents must have.
#[derive(Debug, Clone)]
pub(crate) struct StateDir {
    dir: PathBuf,
    required_owner: u32,
}

/// What checking the directory found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    Missing,
    Ok,
    Refused,
}

impl StateDir {
    pub(crate) const fn new(dir: PathBuf, required_owner: u32) -> Self {
        Self {
            dir,
            required_owner,
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    fn check_dir(&self) -> Dir {
        match fs::symlink_metadata(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Dir::Missing,
            Ok(m)
                if m.file_type().is_dir()
                    && m.uid() == self.required_owner
                    && matches!(m.mode() & 0o077, 0) =>
            {
                Dir::Ok
            }
            _ => Dir::Refused,
        }
    }

    /// Creates the directory (0700, root:wheel as root) when missing, then checks it.
    ///
    /// # Errors
    /// `PermissionDenied` for a refused directory; the creation's own error.
    pub(crate) fn ensure(&self) -> io::Result<()> {
        if self.check_dir() == Dir::Missing {
            fs::DirBuilder::new().mode(0o700).create(&self.dir)?;
            if super::is_root() {
                std::os::unix::fs::lchown(&self.dir, Some(0), Some(0))?;
            }
        }
        match self.check_dir() {
            Dir::Ok => Ok(()),
            Dir::Missing | Dir::Refused => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        }
    }

    /// Reads and checks the file (see the module docs).
    pub(crate) fn read(&self) -> StateRead {
        match self.check_dir() {
            Dir::Missing => return StateRead::Absent,
            Dir::Refused => return StateRead::DirRefused,
            Dir::Ok => {}
        }
        let opened = OpenOptions::new()
            .read(true)
            .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK).bits())
            .open(self.file());
        let mut f = match opened {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return StateRead::Absent,
            Err(_) => return StateRead::Tampered,
        };
        let Ok(m) = f.metadata() else {
            return StateRead::Tampered;
        };
        let max = u64::try_from(MAX_STATE_BYTES).unwrap_or(u64::MAX);
        if !m.file_type().is_file()
            || m.uid() != self.required_owner
            || m.mode() & 0o7777 != 0o600
            || m.nlink() != 1
            || m.len() > max
        {
            return StateRead::Tampered;
        }
        match super::pf::read_capped(&mut f).map(|b| decode(&b)) {
            Ok(Ok(record)) => StateRead::Valid(record),
            _ => StateRead::Tampered,
        }
    }

    /// Writes `record` through the temp file and a rename.
    ///
    /// # Errors
    /// A refused directory, or the I/O error of a step.
    pub(crate) fn write(&self, record: &StateRecord) -> io::Result<()> {
        self.ensure()?;
        let temp = self.dir.join(TEMP_NAME);
        match fs::remove_file(&temp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(OFlag::O_NOFOLLOW.bits())
            .open(&temp)?;
        if super::is_root() {
            super::fchown_root_wheel(&f)?;
        }
        f.write_all(encode(record).as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, self.file())
    }

    /// Deletes the file; a missing one is fine.
    ///
    /// # Errors
    /// The unlink's error.
    pub(crate) fn delete(&self) -> io::Result<()> {
        match fs::remove_file(self.file()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    /// The directory, for tests.
    #[cfg(test)]
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.dir
    }
}

#[cfg(test)]
#[path = "state_file_tests.rs"]
mod tests;
