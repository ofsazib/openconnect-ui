//! The SSO sign-in process (task 020): [`PinnedLauncher`] checks the root-owned copy's
//! `bin/openconnect` (task 031) and its directory `bin/` with the pin rule
//! (`ocui_core::openconnect::check_pinned_path`, the ACL read through `exacl`) and spawns it as
//! the user. The Helper's manifest check is not run here: the Agent runs it as the user (task
//! 031 Known limit 10).
//!
//! The spawn: `tokio::process::Command` on the checked path (no shell), the 8 `AuthArgs` tokens,
//! an empty environment plus `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, working directory `/`, stdin
//! and stderr null, stdout piped, its own process group, `kill_on_drop`. The spawn runs inside
//! [`KillCell::spawn_with`], so it doesn't run once the cell is closed and the child is
//! registered before the cell's lock is released. Kill: `SIGKILL` to the process group, then to
//! the child (`ESRCH` ignored).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use ocui_core::openconnect::sso::{AuthArgs, SSO_PATH};
use ocui_core::openconnect::{check_pinned_path, paths};

use crate::runtime::sso::{ChildControl, KillCell, LaunchError, Launcher, SignInChild};

/// The pinned openconnect copy and the owner it must have (see the module docs).
#[derive(Debug, Clone)]
pub struct PinnedLauncher {
    path: PathBuf,
    owner: u32,
}

impl PinnedLauncher {
    /// The production copy: `/Library/PrivilegedHelperTools/<bundle id>/openconnect/bin/openconnect`
    /// ([`paths::OPENCONNECT`]), owner root.
    #[must_use]
    pub fn production() -> Self {
        Self {
            path: PathBuf::from(paths::OPENCONNECT),
            owner: 0,
        }
    }

    /// `<dir>/bin/openconnect` (a copy root's layout) with `owner` as the required owner (tests
    /// only).
    #[cfg(test)]
    pub(crate) fn in_dir(dir: &Path, owner: u32) -> Self {
        Self {
            path: dir.join("bin").join("openconnect"),
            owner,
        }
    }
}

/// `false` only when the path's own extended ACL (a symlink's own) was read and has no entry.
fn has_acl(path: &Path) -> bool {
    !matches!(
        exacl::getfacl(path, exacl::AclOption::SYMLINK_ACL),
        Ok(entries) if entries.is_empty()
    )
}

struct Control {
    pgid: Option<i32>,
    child: Mutex<tokio::process::Child>,
}

impl ChildControl for Control {
    fn kill(&self) {
        if let Some(pgid) = self.pgid {
            // ESRCH (the group is gone) is the normal case after an exit.
            let _ = killpg(Pid::from_raw(pgid), Signal::SIGKILL);
        }
        let _ = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start_kill();
    }
}

impl Launcher for PinnedLauncher {
    fn launch(&self, args: &AuthArgs, cell: &KillCell) -> Result<SignInChild, LaunchError> {
        check_pinned_path(&self.path, self.owner, &has_acl).map_err(LaunchError::Unavailable)?;
        cell.spawn_with(|| {
            let mut child = tokio::process::Command::new(&self.path)
                .args(args.tokens())
                .env_clear()
                .env("PATH", SSO_PATH)
                .current_dir("/")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::piped())
                .process_group(0)
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| LaunchError::Spawn(e.kind()))?;
            let pgid = child.id().and_then(|id| i32::try_from(id).ok());
            let Some(stdout) = child.stdout.take() else {
                let _ = child.start_kill();
                return Err(LaunchError::Spawn(std::io::ErrorKind::BrokenPipe));
            };
            Ok(SignInChild::new(
                Box::new(stdout),
                Arc::new(Control {
                    pgid,
                    child: Mutex::new(child),
                }),
            ))
        })
    }
}

#[cfg(test)]
#[path = "sso_tests.rs"]
mod tests;
