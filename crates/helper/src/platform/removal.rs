//! The self-removal's file steps and its last step, the bootout (task 029.01, G3).
//!
//! [`remove_files`] takes only a [`RemovalPaths`] (built from a root and the compiled bundle id)
//! and deletes its targets in [`Target::ORDER`], each by its [`TargetKind`] after an `lstat`:
//!
//! - absent (at the `lstat` or at the delete: a racing `uninstall.sh` may delete first) → done;
//! - `File`: a file or symlink is unlinked (a symlink's target untouched); a directory is left
//!   in place;
//! - `Entry`: a real directory is removed with `remove_dir_all` (symlinks inside are unlinked,
//!   not followed); anything else is unlinked;
//! - `EmptyDir`: a real directory is removed only when empty (`unlinkat` with `AT_REMOVEDIR`; not empty → left in
//!   place); a symlink is unlinked; anything else is left in place.
//!
//! A target whose parent directory (`Library/PrivilegedHelperTools/<id>` or
//! `Library/Application Support/<id>`) is not a real directory is not touched (counted as done:
//! nothing of the Helper's is there). Before each step the caller's `go_on` is asked; `false`
//! stops the removal there (the stop flag of a SIGINT or SIGTERM).
//!
//! [`spawn_bootout`] starts `<launchctl> bootout system/<label>` with that fixed argv, an empty
//! environment, stdin, stdout and stderr null and its own process group, and does not wait.

use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

use ocui_core::self_removal::{RemovalPaths, Target, TargetKind};

/// How the file steps ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RemovalReport {
    /// Targets left in place (a non-empty directory, a directory where a file was expected).
    pub left_in_place: usize,
    /// Targets whose delete failed with another I/O error (logged with the step and the kind).
    pub failed: usize,
    /// `go_on` said stop before this many steps had run (`None`: every step ran).
    pub stopped_at: Option<Target>,
}

/// What one step did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepEnd {
    Done,
    LeftInPlace,
}

fn gone_ok(r: io::Result<()>) -> io::Result<StepEnd> {
    match r {
        Ok(()) => Ok(StepEnd::Done),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(StepEnd::Done),
        Err(e) => Err(e),
    }
}

/// `true` when `path`'s parent is a real directory (not a symlink).
fn parent_real(path: &Path) -> bool {
    path.parent()
        .and_then(|p| std::fs::symlink_metadata(p).ok())
        .is_some_and(|m| m.file_type().is_dir())
}

fn remove_one(target: Target, path: &Path) -> io::Result<StepEnd> {
    let needs_parent = !matches!(
        target,
        Target::CopyDir | Target::DataDir | Target::Plist | Target::HelperBinary
    );
    if needs_parent && !parent_real(path) {
        return Ok(StepEnd::Done);
    }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(StepEnd::Done),
        Err(e) => return Err(e),
    };
    let ty = meta.file_type();
    match (target.kind(), ty.is_dir(), ty.is_symlink()) {
        (TargetKind::File, true, _) | (TargetKind::EmptyDir, false, false) => {
            Ok(StepEnd::LeftInPlace)
        }
        (TargetKind::File | TargetKind::Entry, false, _) | (TargetKind::EmptyDir, false, true) => {
            gone_ok(std::fs::remove_file(path))
        }
        (TargetKind::Entry, true, _) => gone_ok(std::fs::remove_dir_all(path)),
        // `unlinkat(AT_FDCWD, path, AT_REMOVEDIR)`: the G5 import list has `unlinkat`, not
        // `rmdir`.
        (TargetKind::EmptyDir, true, _) => {
            match nix::unistd::unlinkat(
                nix::fcntl::AT_FDCWD,
                path,
                nix::unistd::UnlinkatFlags::RemoveDir,
            ) {
                Err(nix::errno::Errno::ENOTEMPTY | nix::errno::Errno::EEXIST) => {
                    Ok(StepEnd::LeftInPlace)
                }
                Err(e) => gone_ok(Err(io::Error::from(e))),
                Ok(()) => Ok(StepEnd::Done),
            }
        }
    }
}

/// Deletes the targets of `paths` (module docs); `go_on(target)` is asked before each step.
pub(crate) fn remove_files(
    paths: &RemovalPaths,
    go_on: &mut dyn FnMut(Target) -> bool,
) -> RemovalReport {
    let mut report = RemovalReport::default();
    for (target, path) in paths.targets() {
        if !go_on(target) {
            report.stopped_at = Some(target);
            return report;
        }
        match remove_one(target, &path) {
            Ok(StepEnd::Done) => {}
            Ok(StepEnd::LeftInPlace) => {
                tracing::warn!(event = "self_removal_left_in_place", step = target.name());
                report.left_in_place += 1;
            }
            Err(e) => {
                tracing::warn!(
                    event = "self_removal_step_failed",
                    step = target.name(),
                    kind = ?e.kind()
                );
                report.failed += 1;
            }
        }
    }
    report
}

/// Starts `<launchctl> bootout system/<label>` (module docs); not awaited.
///
/// # Errors
/// The spawn's error.
pub(crate) fn spawn_bootout(launchctl: &Path, label: &str) -> io::Result<()> {
    Command::new(launchctl)
        .arg("bootout")
        .arg(format!("system/{label}"))
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

#[cfg(test)]
#[path = "removal_tests.rs"]
mod tests;
