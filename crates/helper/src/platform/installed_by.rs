//! The self-removal record `installed-by.toml` (task 029.01, G2).
//!
//! [`read`] trusts the record only when, in this order: `lstat` finds its directory a real
//! directory (not a symlink) owned by the required uid with no group or other permission bit
//! (`mode & 0o077 == 0`; else `BadDir`); the file opens with `O_RDONLY | O_NOFOLLOW |
//! O_NONBLOCK` (`ELOOP` → `Symlink`, `ENOENT` → `Missing`); its `fstat` is a regular file
//! (`NotRegular`) owned by the required uid (`NotRootOwned`), mode exactly 0644 (`BadMode`), one
//! link (`Hardlinked`), at most [`MAX_INSTALLED_BY_BYTES`] (`Oversized`); and its bytes (at
//! most one more than the cap are read) pass `ocui_core::self_removal::decode`. Any other I/O
//! error is `Io`.
//!
//! [`write`] (only the Helper's `missing_since` change) goes to `installed-by.toml.new` (a
//! leftover one unlinked first; `O_CREAT | O_EXCL | O_NOFOLLOW`, 0644, `fchmod` 0644,
//! root:wheel as root), syncs it and renames it over the record. It refuses (`PermissionDenied`)
//! a directory [`read`] would refuse, and creates nothing else.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

use nix::errno::Errno;
use nix::fcntl::OFlag;
use ocui_core::self_removal::{
    INSTALLED_BY, InstalledBy, MAX_INSTALLED_BY_BYTES, Refusal, decode, encode,
};

fn dir_ok(dir: &Path, owner: u32) -> bool {
    fs::symlink_metadata(dir)
        .is_ok_and(|m| m.file_type().is_dir() && m.uid() == owner && matches!(m.mode() & 0o077, 0))
}

fn read_capped(f: &mut File) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    f.take(u64::try_from(MAX_INSTALLED_BY_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut out)?;
    Ok(out)
}

/// Reads and checks the record in `dir` (module docs).
///
/// # Errors
/// The [`Refusal`] of the first check that fails.
pub(crate) fn read(dir: &Path, required_owner: u32) -> Result<InstalledBy, Refusal> {
    read_owned(dir, required_owner, required_owner)
}

/// [`read`] with the directory's and the file's required owners apart (tests reach the file
/// owner check without root).
fn read_owned(dir: &Path, dir_owner: u32, required_owner: u32) -> Result<InstalledBy, Refusal> {
    if !dir_ok(dir, dir_owner) {
        return Err(Refusal::BadDir);
    }
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK).bits())
        .open(dir.join(INSTALLED_BY));
    let mut f = match opened {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Refusal::Missing),
        Err(e) if e.raw_os_error() == Some(Errno::ELOOP as i32) => {
            return Err(Refusal::Symlink);
        }
        Err(_) => return Err(Refusal::Io),
    };
    let m = f.metadata().map_err(|_| Refusal::Io)?;
    let max = u64::try_from(MAX_INSTALLED_BY_BYTES).unwrap_or(u64::MAX);
    if !m.file_type().is_file() {
        return Err(Refusal::NotRegular);
    }
    if m.uid() != required_owner {
        return Err(Refusal::NotRootOwned);
    }
    if m.mode() & 0o7777 != 0o644 {
        return Err(Refusal::BadMode);
    }
    if m.nlink() != 1 {
        return Err(Refusal::Hardlinked);
    }
    if m.len() > max {
        return Err(Refusal::Oversized);
    }
    let bytes = read_capped(&mut f).map_err(|_| Refusal::Io)?;
    decode(&bytes)
}

/// Deletes the record in `dir` (round 2, F1: a `Reset` that could not be written); a missing one
/// is fine.
///
/// # Errors
/// The unlink's error.
pub(crate) fn drop_record(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join(INSTALLED_BY)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Writes `record` into `dir` through the temp file and a rename (module docs).
///
/// # Errors
/// `PermissionDenied` for a refused directory; the I/O error of a step.
pub(crate) fn write(dir: &Path, required_owner: u32, record: &InstalledBy) -> io::Result<()> {
    if !dir_ok(dir, required_owner) {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let temp = dir.join(format!("{INSTALLED_BY}.new"));
    match fs::remove_file(&temp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .custom_flags(OFlag::O_NOFOLLOW.bits())
        .open(&temp)?;
    f.set_permissions(fs::Permissions::from_mode(0o644))?;
    if super::is_root() {
        super::fchown_root_wheel(&f)?;
    }
    f.write_all(encode(record).as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&temp, dir.join(INSTALLED_BY))
}

#[cfg(test)]
#[path = "installed_by_tests.rs"]
mod tests;
