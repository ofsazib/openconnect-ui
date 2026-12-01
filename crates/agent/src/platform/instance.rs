//! The single-instance lock and the not-responding alert (task 037).
//!
//! [`InstanceLock::acquire`] prepares the data directory (`profiles::ensure_private_dir`: a real
//! directory, mode 0700; a symlink is refused), opens `agent.lock` there (read + write, created
//! with mode 0600, `O_NOFOLLOW`, close-on-exec as `std` opens every file), sets its mode to 0600
//! and takes `flock(LOCK_EX | LOCK_NB)` on it through nix's `Flock`. The lock lives as long as
//! the [`InstanceLock`]; the OS drops it when the process ends (exit or crash). The file is never
//! written.

use std::fs::{File, OpenOptions, Permissions};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use nix::errno::Errno;
use nix::fcntl::{Flock, FlockArg};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertStyle, NSApplication};
use objc2_foundation::NSString;
use ocui_core::instance::{LOCK_FILE_NAME, LockProblem, LockTry};

/// The lock file's mode.
const LOCK_MODE: u32 = 0o600;

/// The held `agent.lock` flock (released on drop or process end).
#[derive(Debug)]
pub struct InstanceLock {
    flock: Flock<File>,
}

impl AsFd for InstanceLock {
    /// The lock file's descriptor (tests read its flags).
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.flock.as_fd()
    }
}

impl InstanceLock {
    /// Tries the lock in `dir` once, without waiting (module docs): `Acquired`, `Held` when
    /// another open file holds it (`EWOULDBLOCK`), or `Unavailable` with `Dir` (the directory),
    /// `Open` (the file or its mode) or `Lock` (any other `flock` error).
    #[must_use]
    pub fn acquire(dir: &Path) -> LockTry<Self> {
        if crate::profiles::ensure_private_dir(dir).is_err() {
            return LockTry::Unavailable(LockProblem::Dir);
        }
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(LOCK_MODE)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.join(LOCK_FILE_NAME))
            .and_then(|f| {
                f.set_permissions(Permissions::from_mode(LOCK_MODE))
                    .map(|()| f)
            });
        let Ok(file) = opened else {
            return LockTry::Unavailable(LockProblem::Open);
        };
        match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
            Ok(flock) => LockTry::Acquired(Self { flock }),
            Err((_, Errno::EWOULDBLOCK)) => LockTry::Held,
            Err(_) => LockTry::Unavailable(LockProblem::Lock),
        }
    }
}

/// Shows the not-responding alert (a port, so tests use a fake).
pub trait NotRespondingAlert {
    /// Shows `text` and returns when it is dismissed.
    fn show(&self, text: &str);
}

/// The real alert: an app-modal `NSAlert` (warning style, message `text`, `AppKit`'s default
/// `OK` button), on the main thread only; off it, `instance_alert_unavailable` is logged.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacAlert;

impl NotRespondingAlert for MacAlert {
    fn show(&self, text: &str) {
        let Some(mtm) = MainThreadMarker::new() else {
            tracing::warn!(event = "instance_alert_unavailable");
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        // reason: `activate` exists only from macOS 14; the app supports macOS 13.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(text));
        let _ = alert.runModal();
    }
}
