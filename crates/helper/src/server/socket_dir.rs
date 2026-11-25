//! The socket directory of the default socket path (`/var/run/<bundle id>/`): created when absent,
//! checked and fixed at start, before the bind. A socket path given with `--socket` skips this
//! step (its directory is the starter's choice).
//!
//! The directory is opened once without following a symlink, and every check and fix works on
//! that open descriptor (`fstat`, `fchown`, `fchmod`). After the bind, [`DirGuard::verify_unchanged`]
//! checks that the path still names the same directory.

use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use nix::errno::Errno;

use crate::platform;

/// The mode the socket directory gets.
pub const DIR_MODE: u32 = 0o755;

/// Why the socket directory was refused. Each message carries the path and a uid or an error
/// kind, nothing else.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SocketDirError {
    /// The path is a symlink.
    #[error("socket directory {} is a symlink", .0.display())]
    Symlink(PathBuf),
    /// The path exists and is not a directory (file, fifo, socket, device).
    #[error("socket directory {} is not a directory", .0.display())]
    NotADirectory(PathBuf),
    /// The directory belongs to another uid.
    #[error("socket directory {} is owned by uid {uid}, not {owner}", dir.display())]
    WrongOwner {
        /// The directory.
        dir: PathBuf,
        /// Its owner.
        uid: u32,
        /// The uid it must belong to (the Helper's effective uid).
        owner: u32,
    },
    /// Creating the absent directory failed.
    #[error("socket directory {} cannot be created: {kind:?}", dir.display())]
    Create {
        /// The directory.
        dir: PathBuf,
        /// The error kind.
        kind: io::ErrorKind,
    },
    /// Opening or inspecting it failed in a way not listed above.
    #[error("socket directory {} cannot be opened: {kind:?}", dir.display())]
    Open {
        /// The directory.
        dir: PathBuf,
        /// The error kind.
        kind: io::ErrorKind,
    },
    /// Setting its group or mode failed.
    #[error("socket directory {} cannot be fixed: {kind:?}", dir.display())]
    Fix {
        /// The directory.
        dir: PathBuf,
        /// The error kind.
        kind: io::ErrorKind,
    },
    /// The path names another directory (or nothing) after the bind.
    #[error("socket directory {} changed while the socket was bound", .0.display())]
    Changed(PathBuf),
}

/// What [`ensure`] changes on a directory it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirFix {
    /// Set the mode to [`DIR_MODE`].
    pub set_mode: bool,
    /// Set owner and group to root:wheel (only when the Helper runs as root).
    pub set_group_wheel: bool,
}

/// The decision for a directory owned by `owner` with group `group` and permission bits `mode`
/// (`& 0o7777`), for a Helper running as `euid`:
/// `owner != euid` → `None` (refused, nothing changed); otherwise `set_mode` when
/// `mode != 0o755`, and `set_group_wheel` when `euid == 0` and `group != 0` (a non-root Helper
/// leaves the group as it is).
#[must_use]
pub fn dir_fix(euid: u32, owner: u32, group: u32, mode: u32) -> Option<DirFix> {
    if owner != euid {
        return None;
    }
    Some(DirFix {
        set_mode: mode != DIR_MODE,
        set_group_wheel: euid == 0 && group != 0,
    })
}

/// The accepted socket directory, kept open until the bind is checked.
#[derive(Debug)]
pub struct DirGuard {
    _file: File,
    id: (u64, u64),
}

impl DirGuard {
    /// `Ok` when `dir` is still the directory [`ensure`] opened (same device and inode, not a
    /// symlink); else [`SocketDirError::Changed`].
    ///
    /// # Errors
    /// The path was replaced, removed or is no longer a directory.
    pub fn verify_unchanged(&self, dir: &Path) -> Result<(), SocketDirError> {
        match fs::symlink_metadata(dir) {
            Ok(meta) if meta.is_dir() && (meta.dev(), meta.ino()) == self.id => Ok(()),
            _ => Err(SocketDirError::Changed(dir.to_path_buf())),
        }
    }
}

/// Creates or checks the socket directory `dir` for a Helper running as `euid` (closed list):
/// absent → created with mode 0755, then checked like an existing one; a symlink → refused; not
/// a directory → refused; a directory → [`dir_fix`] decides (another owner → refused; else group
/// set to wheel and mode to 0755 as it says); any other error → refused.
///
/// # Errors
/// Each refusal above, and a failed create, group or mode change.
pub fn ensure(dir: &Path, euid: u32) -> Result<DirGuard, SocketDirError> {
    let file = match platform::open_dir_nofollow(dir) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            DirBuilder::new()
                .mode(DIR_MODE)
                .create(dir)
                .map_err(|e| SocketDirError::Create {
                    dir: dir.to_path_buf(),
                    kind: e.kind(),
                })?;
            tracing::info!(event = "socket_dir_created");
            platform::open_dir_nofollow(dir).map_err(|e| classify(dir, &e))?
        }
        Err(e) => return Err(classify(dir, &e)),
    };
    let meta = file.metadata().map_err(|e| SocketDirError::Open {
        dir: dir.to_path_buf(),
        kind: e.kind(),
    })?;
    if !meta.is_dir() {
        return Err(SocketDirError::NotADirectory(dir.to_path_buf()));
    }
    let fix = dir_fix(euid, meta.uid(), meta.gid(), meta.mode() & 0o7777).ok_or_else(|| {
        SocketDirError::WrongOwner {
            dir: dir.to_path_buf(),
            uid: meta.uid(),
            owner: euid,
        }
    })?;
    let fix_err = |e: io::Error| SocketDirError::Fix {
        dir: dir.to_path_buf(),
        kind: e.kind(),
    };
    if fix.set_group_wheel {
        platform::fchown_root_wheel(&file).map_err(fix_err)?;
    }
    if fix.set_mode {
        file.set_permissions(fs::Permissions::from_mode(DIR_MODE))
            .map_err(fix_err)?;
    }
    if fix.set_mode || fix.set_group_wheel {
        tracing::info!(
            event = "socket_dir_fixed",
            mode = fix.set_mode,
            group = fix.set_group_wheel
        );
    }
    Ok(DirGuard {
        _file: file,
        id: (meta.dev(), meta.ino()),
    })
}

/// Maps a failed no-follow directory open: `ELOOP` or `ENOTDIR` → a symlink or a non-directory,
/// told apart by `lstat`; everything else → [`SocketDirError::Open`].
fn classify(dir: &Path, e: &io::Error) -> SocketDirError {
    let raw = e.raw_os_error();
    if (raw == Some(Errno::ELOOP as i32) || raw == Some(Errno::ENOTDIR as i32))
        && let Ok(meta) = fs::symlink_metadata(dir)
    {
        return if meta.file_type().is_symlink() {
            SocketDirError::Symlink(dir.to_path_buf())
        } else {
            SocketDirError::NotADirectory(dir.to_path_buf())
        };
    }
    SocketDirError::Open {
        dir: dir.to_path_buf(),
        kind: e.kind(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;
    use std::os::unix::fs::symlink;

    fn me() -> u32 {
        nix::unistd::getuid().as_raw()
    }

    fn mode_of(p: &Path) -> u32 {
        fs::symlink_metadata(p).unwrap().mode() & 0o7777
    }

    #[test]
    fn dir_fix_table() {
        let fix = |set_mode, set_group_wheel| {
            Some(DirFix {
                set_mode,
                set_group_wheel,
            })
        };
        // (euid, owner, group, mode) → decision
        let cases = [
            ((0, 501, 0, 0o755), None),
            ((0, 501, 0, 0o777), None),
            ((501, 0, 0, 0o755), None),
            ((501, 502, 20, 0o700), None),
            ((0, 0, 0, 0o755), fix(false, false)),
            ((0, 0, 0, 0o700), fix(true, false)),
            ((0, 0, 0, 0o775), fix(true, false)),
            ((0, 0, 0, 0o777), fix(true, false)),
            ((0, 0, 0, 0o1755), fix(true, false)),
            ((0, 0, 1, 0o755), fix(false, true)),
            ((0, 0, 20, 0o755), fix(false, true)),
            ((0, 0, 1, 0o775), fix(true, true)),
            ((0, 0, 20, 0o700), fix(true, true)),
            ((501, 501, 20, 0o755), fix(false, false)),
            ((501, 501, 0, 0o755), fix(false, false)),
            ((501, 501, 20, 0o700), fix(true, false)),
            ((501, 501, 1, 0o777), fix(true, false)),
        ];
        for ((euid, uid, gid, mode), want) in cases {
            assert_eq!(
                dir_fix(euid, uid, gid, mode),
                want,
                "{euid} {uid} {gid} {mode:o}"
            );
        }
    }

    #[test]
    fn ensure_creates_an_absent_dir_with_mode_0755() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        let guard = ensure(&dir, me()).unwrap();
        assert!(fs::symlink_metadata(&dir).unwrap().is_dir());
        assert_eq!(mode_of(&dir), 0o755);
        assert_eq!(fs::symlink_metadata(&dir).unwrap().uid(), me());
        guard.verify_unchanged(&dir).unwrap();
    }

    #[test]
    fn ensure_fixes_the_mode_of_an_own_dir_and_keeps_its_group() {
        for mode in [0o700, 0o777, 0o1755, 0o755] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("run");
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
            let gid = fs::metadata(&dir).unwrap().gid();
            ensure(&dir, me()).unwrap();
            assert_eq!(mode_of(&dir), 0o755, "{mode:o}");
            assert_eq!(fs::metadata(&dir).unwrap().gid(), gid, "{mode:o}");
        }
    }

    #[test]
    fn ensure_refuses_unlisted_open_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let locked = tmp.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let in_locked = locked.join("run");
        let err = ensure(&in_locked, me()).unwrap_err();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            err,
            SocketDirError::Open {
                dir: in_locked.clone(),
                kind: io::ErrorKind::PermissionDenied
            }
        );
        assert!(!in_locked.exists());
        let no_parent = tmp.path().join("absent/run");
        assert_eq!(
            ensure(&no_parent, me()).unwrap_err(),
            SocketDirError::Create {
                dir: no_parent.clone(),
                kind: io::ErrorKind::NotFound
            }
        );
        assert!(!tmp.path().join("absent").exists());
    }

    #[test]
    fn verify_unchanged_refuses_a_swapped_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        let guard = ensure(&dir, me()).unwrap();
        fs::rename(&dir, tmp.path().join("moved")).unwrap();
        assert_eq!(
            guard.verify_unchanged(&dir).unwrap_err(),
            SocketDirError::Changed(dir.clone())
        );
        fs::create_dir(&dir).unwrap();
        assert_eq!(
            guard.verify_unchanged(&dir).unwrap_err(),
            SocketDirError::Changed(dir.clone())
        );
        fs::remove_dir(&dir).unwrap();
        symlink(tmp.path().join("moved"), &dir).unwrap();
        assert_eq!(
            guard.verify_unchanged(&dir).unwrap_err(),
            SocketDirError::Changed(dir.clone())
        );
    }

    #[test]
    fn socket_dir_error_messages_are_exact() {
        let d = PathBuf::from("/var/run/x");
        let cases = [
            (
                SocketDirError::Symlink(d.clone()),
                "socket directory /var/run/x is a symlink",
            ),
            (
                SocketDirError::NotADirectory(d.clone()),
                "socket directory /var/run/x is not a directory",
            ),
            (
                SocketDirError::WrongOwner {
                    dir: d.clone(),
                    uid: 501,
                    owner: 0,
                },
                "socket directory /var/run/x is owned by uid 501, not 0",
            ),
            (
                SocketDirError::Create {
                    dir: d.clone(),
                    kind: io::ErrorKind::NotFound,
                },
                "socket directory /var/run/x cannot be created: NotFound",
            ),
            (
                SocketDirError::Open {
                    dir: d.clone(),
                    kind: io::ErrorKind::PermissionDenied,
                },
                "socket directory /var/run/x cannot be opened: PermissionDenied",
            ),
            (
                SocketDirError::Fix {
                    dir: d.clone(),
                    kind: io::ErrorKind::PermissionDenied,
                },
                "socket directory /var/run/x cannot be fixed: PermissionDenied",
            ),
            (
                SocketDirError::Changed(d.clone()),
                "socket directory /var/run/x changed while the socket was bound",
            ),
        ];
        for (err, want) in cases {
            assert_eq!(err.to_string(), want);
        }
    }
}
