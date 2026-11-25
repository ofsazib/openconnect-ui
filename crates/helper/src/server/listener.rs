//! Socket file setup: the stale-socket rule, a `0600` bind, and removal on shutdown.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use nix::sys::stat::{Mode, umask};
use ocui_core::ipc::{PeerPolicy, SocketPath, Version};

use super::{Bound, Settings};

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

/// Prepares `path`, then binds it with mode `0600` (umask `0177` around `bind`, then `chmod`).
/// Call before any other thread starts: the umask is process-wide.
///
/// # Errors
/// A refusal from [`prepare_socket`], or a failed bind.
pub fn bind(
    path: &SocketPath,
    allowed_uid: u32,
    version: Version,
    read_timeout: Duration,
) -> Result<Bound> {
    prepare_socket(path)?;
    let p = path.as_path();
    let old = umask(Mode::from_bits_truncate(0o177));
    let bound = UnixListener::bind(p);
    umask(old);
    let listener = bound.map_err(|e| anyhow::anyhow!("cannot bind: {:?}", e.kind()))?;
    fs::set_permissions(p, fs::Permissions::from_mode(0o600))
        .context("cannot set the socket mode")?;
    listener
        .set_nonblocking(true)
        .context("cannot make the listener non-blocking")?;
    let meta = fs::symlink_metadata(p).context("cannot stat the bound socket")?;
    Ok(Bound {
        listener,
        path: path.clone(),
        file_id: (meta.dev(), meta.ino()),
        settings: Settings {
            policy: PeerPolicy { allowed_uid },
            version,
            read_timeout,
        },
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
