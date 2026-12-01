//! The pin rule: what a pinned file and its parent directory must be before it runs. Since task
//! 031 its one user is the Agent's SSO sign-in (task 020), on the root-owned copy's
//! `bin/openconnect` and `bin/`; the root Helper checks the whole copy against its manifest
//! instead (`copy`).
//!
//! Passes only (closed list): the file is [`FileKind::Regular`], owned by the root uid, with no
//! group or world write bit (`mode & 0o022 == 0`) and no extended ACL ([`FileMeta::acl`] is
//! `false`); its parent is [`FileKind::Directory`], owned by the root uid, with no group or world
//! write bit and no extended ACL. Every other shape is refused with the first [`PinReason`] in the
//! order of [`check_pinned`].
//!
//! On macOS a non-root user gets write access to a file, or to a directory's entries, through its
//! owner, its mode bits or its extended ACL; the rule pins all three. It refuses every ACL entry,
//! whatever it allows or denies, so no ACL entry is judged. Not covered (stated limit): the
//! directories above the parent.

use std::fmt;

/// What `lstat` found at a path (never following a symlink).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A regular file.
    Regular,
    /// A directory.
    Directory,
    /// A symlink.
    Symlink,
    /// Anything else: fifo, socket, device.
    Other,
}

/// The `lstat` fields the rule reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileMeta {
    /// The kind.
    pub kind: FileKind,
    /// The owner uid.
    pub uid: u32,
    /// `st_mode` (only the permission bits are read).
    pub mode: u32,
    /// `true` unless the path's extended ACL was read and has no entry: an ACL with any entry,
    /// or one that could not be read, is `true`.
    pub acl: bool,
}

/// Which pinned file a refusal is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinnedFile {
    /// The openconnect copy.
    Openconnect,
    /// The vpnc-script copy.
    VpncScript,
    /// The vpnc-wrapper (task 025).
    VpncWrapper,
}

impl PinnedFile {
    /// The log / error label: `openconnect`, `vpnc_script` or `vpnc_wrapper`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Openconnect => "openconnect",
            Self::VpncScript => "vpnc_script",
            Self::VpncWrapper => "vpnc_wrapper",
        }
    }
}

impl fmt::Display for PinnedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a pinned file was refused (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinReason {
    /// No file at the path.
    Missing,
    /// `lstat` failed for another reason.
    Stat,
    /// The path is a symlink.
    Symlink,
    /// The path is a directory, fifo, socket or device.
    NotRegular,
    /// The file is not owned by root.
    NotRootOwned,
    /// The file is group- or world-writable.
    Writable,
    /// The parent is missing, a symlink or not a directory.
    ParentNotDirectory,
    /// The parent directory is not owned by root.
    ParentNotRootOwned,
    /// The parent directory is group- or world-writable.
    ParentWritable,
    /// The file carries an extended ACL (any entry), or its ACL could not be read.
    Acl,
    /// The parent directory carries an extended ACL (any entry), or its ACL could not be read.
    ParentAcl,
}

impl PinReason {
    /// The `snake_case` label used in logs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Stat => "stat",
            Self::Symlink => "symlink",
            Self::NotRegular => "not_regular",
            Self::NotRootOwned => "not_root_owned",
            Self::Writable => "writable",
            Self::ParentNotDirectory => "parent_not_directory",
            Self::ParentNotRootOwned => "parent_not_root_owned",
            Self::ParentWritable => "parent_writable",
            Self::Acl => "acl",
            Self::ParentAcl => "parent_acl",
        }
    }
}

impl fmt::Display for PinReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const WRITE_BY_OTHERS: u32 = 0o022;

/// Checks a pinned file (`None` = nothing there) and its parent directory (`None` = nothing
/// there) against the rule in the module docs, with `root_uid` as the required owner (0 in
/// production). Order: file missing, file kind, file owner, file mode, file ACL, parent kind,
/// parent owner, parent mode, parent ACL.
///
/// # Errors
///
/// The first [`PinReason`] the shape hits.
pub fn check_pinned(
    file: Option<FileMeta>,
    parent: Option<FileMeta>,
    root_uid: u32,
) -> Result<(), PinReason> {
    let file = file.ok_or(PinReason::Missing)?;
    match file.kind {
        FileKind::Regular => {}
        FileKind::Symlink => return Err(PinReason::Symlink),
        FileKind::Directory | FileKind::Other => return Err(PinReason::NotRegular),
    }
    if file.uid != root_uid {
        return Err(PinReason::NotRootOwned);
    }
    if file.mode & WRITE_BY_OTHERS != 0 {
        return Err(PinReason::Writable);
    }
    if file.acl {
        return Err(PinReason::Acl);
    }
    let parent = match parent {
        Some(p) if p.kind == FileKind::Directory => p,
        _ => return Err(PinReason::ParentNotDirectory),
    };
    if parent.uid != root_uid {
        return Err(PinReason::ParentNotRootOwned);
    }
    if parent.mode & WRITE_BY_OTHERS != 0 {
        return Err(PinReason::ParentWritable);
    }
    if parent.acl {
        return Err(PinReason::ParentAcl);
    }
    Ok(())
}

/// [`FileMeta`] of `lstat` metadata (`m` must come from `symlink_metadata`, so a symlink is
/// [`FileKind::Symlink`]) and the ACL answer `acl` (task 020).
#[cfg(unix)]
#[must_use]
pub fn file_meta(m: &std::fs::Metadata, acl: bool) -> FileMeta {
    use std::os::unix::fs::MetadataExt as _;
    let t = m.file_type();
    let kind = if t.is_symlink() {
        FileKind::Symlink
    } else if t.is_dir() {
        FileKind::Directory
    } else if t.is_file() {
        FileKind::Regular
    } else {
        FileKind::Other
    };
    FileMeta {
        kind,
        uid: m.uid(),
        mode: m.mode(),
        acl,
    }
}

/// `lstat` of `path` plus its ACL answer: `Ok(None)` when nothing is there, `Err(())` on any
/// other `lstat` error.
#[cfg(unix)]
fn lstat(
    path: &std::path::Path,
    has_acl: &dyn Fn(&std::path::Path) -> bool,
) -> Result<Option<FileMeta>, ()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(file_meta(&m, has_acl(path)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

/// The pin check of a path, shared by the Helper (task 005) and the Agent's SSO sign-in (task
/// 020): `lstat`s `path` and its parent directory (never following a symlink), reads each one's
/// extended ACL through `has_acl` (the caller's OS adapter: `true` when the path's own ACL has
/// an entry or could not be read), and applies [`check_pinned`] with `root_uid` as the required
/// owner. An `lstat` error of the file is [`PinReason::Stat`]; of the parent,
/// [`PinReason::ParentNotDirectory`].
///
/// # Errors
///
/// The first [`PinReason`] the shape hits.
#[cfg(unix)]
pub fn check_pinned_path(
    path: &std::path::Path,
    root_uid: u32,
    has_acl: &dyn Fn(&std::path::Path) -> bool,
) -> Result<(), PinReason> {
    let meta = lstat(path, has_acl).map_err(|()| PinReason::Stat)?;
    let parent = match path.parent() {
        Some(dir) => lstat(dir, has_acl).map_err(|()| PinReason::ParentNotDirectory)?,
        None => None,
    };
    check_pinned(meta, parent, root_uid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(
        clippy::unnecessary_wraps,
        reason = "the table's rows hold Option<FileMeta>"
    )]
    const fn meta(kind: FileKind, uid: u32, mode: u32) -> Option<FileMeta> {
        Some(FileMeta {
            kind,
            uid,
            mode,
            acl: false,
        })
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "the table's rows hold Option<FileMeta>"
    )]
    const fn with_acl(kind: FileKind, uid: u32, mode: u32) -> Option<FileMeta> {
        Some(FileMeta {
            kind,
            uid,
            mode,
            acl: true,
        })
    }

    const FILE_OK: Option<FileMeta> = meta(FileKind::Regular, 0, 0o100_755);
    const DIR_OK: Option<FileMeta> = meta(FileKind::Directory, 0, 0o040_755);

    type Row = (
        &'static str,
        Option<FileMeta>,
        Option<FileMeta>,
        Result<(), PinReason>,
    );

    #[test]
    #[allow(
        clippy::enum_glob_use,
        clippy::too_many_lines,
        reason = "one row per shape, with the kinds and reasons in scope"
    )]
    fn check_pinned_table() {
        use FileKind::{Directory, Other, Regular};
        use PinReason::*;
        let rows: &[Row] = &[
            ("root 0755 in root 0755", FILE_OK, DIR_OK, Ok(())),
            ("0555", meta(Regular, 0, 0o555), DIR_OK, Ok(())),
            (
                "setuid 4755 (no write bit)",
                meta(Regular, 0, 0o4755),
                DIR_OK,
                Ok(()),
            ),
            ("parent 0700", FILE_OK, meta(Directory, 0, 0o700), Ok(())),
            ("missing", None, DIR_OK, Err(Missing)),
            (
                "symlink",
                meta(FileKind::Symlink, 0, 0o755),
                DIR_OK,
                Err(Symlink),
            ),
            (
                "directory",
                meta(Directory, 0, 0o755),
                DIR_OK,
                Err(NotRegular),
            ),
            (
                "other (fifo/socket)",
                meta(Other, 0, 0o644),
                DIR_OK,
                Err(NotRegular),
            ),
            (
                "uid 501",
                meta(Regular, 501, 0o755),
                DIR_OK,
                Err(NotRootOwned),
            ),
            ("0775", meta(Regular, 0, 0o775), DIR_OK, Err(Writable)),
            ("0757", meta(Regular, 0, 0o757), DIR_OK, Err(Writable)),
            ("0722", meta(Regular, 0, 0o722), DIR_OK, Err(Writable)),
            ("0777", meta(Regular, 0, 0o777), DIR_OK, Err(Writable)),
            ("0765", meta(Regular, 0, 0o765), DIR_OK, Err(Writable)),
            ("parent missing", FILE_OK, None, Err(ParentNotDirectory)),
            (
                "parent symlink",
                FILE_OK,
                meta(FileKind::Symlink, 0, 0o755),
                Err(ParentNotDirectory),
            ),
            (
                "parent regular",
                FILE_OK,
                meta(Regular, 0, 0o755),
                Err(ParentNotDirectory),
            ),
            (
                "parent other",
                FILE_OK,
                meta(Other, 0, 0o755),
                Err(ParentNotDirectory),
            ),
            (
                "parent uid 501",
                FILE_OK,
                meta(Directory, 501, 0o755),
                Err(ParentNotRootOwned),
            ),
            (
                "parent 0777",
                FILE_OK,
                meta(Directory, 0, 0o777),
                Err(ParentWritable),
            ),
            (
                "parent 0775",
                FILE_OK,
                meta(Directory, 0, 0o775),
                Err(ParentWritable),
            ),
            (
                "parent 1777",
                FILE_OK,
                meta(Directory, 0, 0o1777),
                Err(ParentWritable),
            ),
            (
                "parent 0757",
                FILE_OK,
                meta(Directory, 0, 0o757),
                Err(ParentWritable),
            ),
            (
                "file ACL, mode 0755",
                with_acl(Regular, 0, 0o755),
                DIR_OK,
                Err(Acl),
            ),
            (
                "file ACL, mode 0555",
                with_acl(Regular, 0, 0o555),
                DIR_OK,
                Err(Acl),
            ),
            (
                "parent ACL, mode 0755",
                FILE_OK,
                with_acl(Directory, 0, 0o755),
                Err(ParentAcl),
            ),
            (
                "parent ACL, mode 0700",
                FILE_OK,
                with_acl(Directory, 0, 0o700),
                Err(ParentAcl),
            ),
            (
                "file and parent ACL: file first",
                with_acl(Regular, 0, 0o755),
                with_acl(Directory, 0, 0o755),
                Err(Acl),
            ),
            (
                "writable file with an ACL: mode first",
                with_acl(Regular, 0, 0o777),
                DIR_OK,
                Err(Writable),
            ),
            (
                "writable parent with an ACL: mode first",
                FILE_OK,
                with_acl(Directory, 0, 0o777),
                Err(ParentWritable),
            ),
            (
                "symlink with an ACL: kind first",
                with_acl(FileKind::Symlink, 0, 0o755),
                DIR_OK,
                Err(Symlink),
            ),
            (
                "symlink in a writable parent: file first",
                meta(FileKind::Symlink, 501, 0o777),
                meta(Directory, 501, 0o777),
                Err(Symlink),
            ),
            (
                "user file in a user dir: owner first",
                meta(Regular, 501, 0o777),
                meta(Directory, 501, 0o777),
                Err(NotRootOwned),
            ),
        ];
        for &(name, file, parent, want) in rows {
            assert_eq!(check_pinned(file, parent, 0), want, "{name}");
        }
        // The owner is the one passed in, not a hard-coded 0.
        assert_eq!(
            check_pinned(meta(Regular, 501, 0o755), meta(Directory, 501, 0o755), 501),
            Ok(())
        );
        assert_eq!(check_pinned(FILE_OK, DIR_OK, 501), Err(NotRootOwned));
    }

    #[test]
    fn labels() {
        assert_eq!(PinnedFile::Openconnect.to_string(), "openconnect");
        assert_eq!(PinnedFile::VpncScript.to_string(), "vpnc_script");
        assert_eq!(PinnedFile::VpncWrapper.to_string(), "vpnc_wrapper");
        let all = [
            (PinReason::Missing, "missing"),
            (PinReason::Stat, "stat"),
            (PinReason::Symlink, "symlink"),
            (PinReason::NotRegular, "not_regular"),
            (PinReason::NotRootOwned, "not_root_owned"),
            (PinReason::Writable, "writable"),
            (PinReason::ParentNotDirectory, "parent_not_directory"),
            (PinReason::ParentNotRootOwned, "parent_not_root_owned"),
            (PinReason::ParentWritable, "parent_writable"),
            (PinReason::Acl, "acl"),
            (PinReason::ParentAcl, "parent_acl"),
        ];
        for (r, s) in all {
            assert_eq!(r.to_string(), s);
        }
    }
}
