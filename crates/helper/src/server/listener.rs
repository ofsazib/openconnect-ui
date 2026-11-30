//! Socket file setup: the stale-socket rule, a `0600` bind given to the allowed UID, and removal
//! on shutdown.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use nix::sys::stat::{Mode, umask};
use ocui_core::ipc::{PeerPolicy, SocketPath, Version};

use super::signature::SignatureCheck;
use super::{Bound, Settings};
use crate::platform;
use crate::tunnel::TunnelConfig;

/// Applies the stale-socket rule to `path` (closed list over `symlink_metadata`):
/// absent → nothing to do; a socket nobody accepts on (`ConnectionRefused`) → removed; a socket
/// that accepts → refused (another Helper is serving); a socket that fails to connect any other
/// way → refused; anything else (file, directory, symlink, fifo, …) → refused, left untouched.
///
/// # Errors
/// Each refusal above, and a failed removal.
pub fn prepare_socket(path: &SocketPath) -> Result<()> {
    let p = path.as_path();
    let meta = match fs::symlink_metadata(p) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => bail!("cannot inspect {path}: {:?}", e.kind()),
    };
    if !meta.file_type().is_socket() {
        bail!("{path} exists and is not a socket");
    }
    match UnixStream::connect(p) {
        Ok(_) => bail!("another Helper is serving {path}"),
        Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
            fs::remove_file(p).with_context(|| format!("cannot remove the stale socket {path}"))?;
            tracing::info!(event = "stale_socket_removed");
            Ok(())
        }
        Err(e) => bail!("cannot probe the existing socket {path}: {:?}", e.kind()),
    }
}

/// Who the bound socket is given to (`lchown`), for a Helper running as `euid` (closed list):
/// allowed uid `u32::MAX` (`(uid_t)-1`, which chown ignores) → `None`; euid 0 and allowed uid 0
/// → `None` (root already owns it); euid 0 → `Some(allowed_uid)`, including a uid with no user;
/// a non-root euid equal to the allowed uid → `Some(allowed_uid)` (a no-op change); any other
/// pair → `None` (a non-root Helper can't give a file away; the socket stays its own, mode 0600).
#[must_use]
pub fn socket_owner(euid: u32, allowed_uid: u32) -> Option<u32> {
    match (euid, allowed_uid) {
        (_, u32::MAX) | (0, 0) => None,
        (0, uid) => Some(uid),
        (euid, uid) if euid == uid => Some(uid),
        _ => None,
    }
}

/// Prepares `path`, then binds it with mode `0600` (umask `0177` around `bind`, then `chmod`) and
/// gives it to the UID [`socket_owner`] names; connections then run `signature` after the uid check. A failure after the bind removes the socket file
/// before returning, so a refusal leaves nothing bound. Call before any other thread starts: the
/// umask is process-wide.
///
/// # Errors
/// A refusal from [`prepare_socket`], a failed bind, or a failed `chmod`, `lchown` or stat of the
/// bound socket.
pub fn bind(
    path: &SocketPath,
    allowed_uid: u32,
    euid: u32,
    version: Version,
    read_timeout: Duration,
    signature: SignatureCheck,
) -> Result<Bound> {
    prepare_socket(path)?;
    let p = path.as_path();
    let old = umask(Mode::from_bits_truncate(0o177));
    let bound = UnixListener::bind(p);
    umask(old);
    let listener = bound.map_err(|e| anyhow!("cannot bind: {:?}", e.kind()))?;
    let file_id = match fs::symlink_metadata(p) {
        Ok(meta) => (meta.dev(), meta.ino()),
        Err(e) => {
            let _ = fs::remove_file(p);
            bail!("cannot stat the bound socket {path}: {:?}", e.kind());
        }
    };
    let finish = || -> Result<()> {
        fs::set_permissions(p, fs::Permissions::from_mode(0o600))
            .map_err(|e| anyhow!("cannot set the mode of the socket {path}: {:?}", e.kind()))?;
        if let Some(uid) = socket_owner(euid, allowed_uid) {
            platform::lchown(p, uid).map_err(|e| {
                anyhow!(
                    "cannot give the socket {path} to the allowed uid: {:?}",
                    e.kind()
                )
            })?;
        }
        listener
            .set_nonblocking(true)
            .context("cannot make the listener non-blocking")
    };
    if let Err(e) = finish() {
        drop(listener);
        remove_if_ours(path, file_id);
        return Err(e);
    }
    Ok(Bound {
        socket: Some(super::SocketBound {
            listener,
            path: path.clone(),
            file_id,
        }),
        xpc: None,
        settings: Settings {
            policy: PeerPolicy { allowed_uid },
            signature,
            version,
            read_timeout,
        },
        tunnel: TunnelConfig::production(),
    })
}

/// Removes the socket file only while it is still the file this process bound (same device and
/// inode); a path replaced since is left alone.
pub fn remove_if_ours(path: &SocketPath, file_id: (u64, u64)) {
    let p = path.as_path();
    match fs::symlink_metadata(p) {
        Ok(meta) if (meta.dev(), meta.ino()) == file_id => {
            if let Err(e) = fs::remove_file(p) {
                tracing::warn!(event = "socket_remove_failed", kind = ?e.kind());
            }
        }
        _ => tracing::warn!(
            event = "socket_replaced",
            "socket path no longer ours; left in place"
        ),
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

    fn me() -> u32 {
        nix::unistd::getuid().as_raw()
    }

    fn socket_in(dir: &tempfile::TempDir) -> SocketPath {
        dir.path().join("h.sock").as_os_str().try_into().unwrap()
    }

    #[test]
    fn socket_owner_table() {
        let max = u32::MAX;
        let cases = [
            ((0, 501), Some(501)),
            ((0, 1), Some(1)),
            ((0, max - 1), Some(max - 1)),
            ((0, 0), None),
            ((0, max), None),
            ((501, 501), Some(501)),
            ((501, 502), None),
            ((501, 0), None),
            ((501, max), None),
            ((max, max), None),
        ];
        for ((euid, allowed), want) in cases {
            assert_eq!(socket_owner(euid, allowed), want, "{euid} {allowed}");
        }
    }

    #[test]
    fn bind_chowns_socket_to_allowed_uid() {
        let dir = tempfile::tempdir().unwrap();
        let socket = socket_in(&dir);
        let bound = bind(
            &socket,
            me(),
            me(),
            crate::helper_version().unwrap(),
            Duration::from_secs(1),
            SignatureCheck::Disabled,
        )
        .unwrap();
        let meta = fs::symlink_metadata(socket.as_path()).unwrap();
        assert!(meta.file_type().is_socket());
        assert_eq!(meta.uid(), me());
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(bound.settings.policy.allowed_uid, me());
    }

    /// With a stand-in euid of 0 and another allowed uid, `lchown` fails (EPERM for a non-root
    /// test) and the bound socket is removed.
    #[test]
    fn bind_removes_socket_when_chown_fails() {
        let dir = tempfile::tempdir().unwrap();
        let socket = socket_in(&dir);
        let err = bind(
            &socket,
            me() + 1,
            0,
            crate::helper_version().unwrap(),
            Duration::from_secs(1),
            SignatureCheck::Disabled,
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("cannot give the socket {socket} to the allowed uid: PermissionDenied")
        );
        assert_eq!(
            fs::symlink_metadata(socket.as_path()).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
