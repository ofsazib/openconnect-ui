//! The OpenConnect UI Helper.
//!
//! Listens on a Unix domain socket, checks each peer's UID, and answers the fixed command set of
//! `ocui_core::ipc` (`Hello`, then `Ping`). It never spawns a process.

pub mod cli;
mod platform;
pub mod server;

use std::io;

use anyhow::{Context, Result, anyhow};
use ocui_core::ipc::Version;
use ocui_core::logging::{FileSpec, LogLevel, Sink};

/// The Helper's version, sent in `Pong`.
///
/// # Errors
/// When the crate version is not `major.minor.patch`.
pub fn helper_version() -> Result<Version> {
    env!("CARGO_PKG_VERSION")
        .parse()
        .map_err(|_| anyhow!("the helper's crate version is not major.minor.patch"))
}

/// The UID allowed to connect: the `--allowed-uid` flag, else the console user from
/// `console_uid`.
///
/// # Errors
/// When the flag is absent and the console user can't be read.
pub fn resolve_allowed_uid(
    flag: Option<u32>,
    console_uid: impl FnOnce() -> io::Result<u32>,
) -> Result<u32> {
    match flag {
        Some(uid) => Ok(uid),
        None => console_uid().map_err(|e| {
            anyhow!(
                "cannot read the console user (/dev/console): {:?}; pass --allowed-uid",
                e.kind()
            )
        }),
    }
}

/// Starts the Helper from parsed flags: resolves the allowed UID first, then prepares and binds
/// the socket, so a refusal at either step leaves nothing bound.
///
/// # Errors
/// An unreadable console user, or a socket path the stale-socket rule refuses.
pub fn start(
    cli: &cli::Cli,
    console_uid: impl FnOnce() -> io::Result<u32>,
) -> Result<server::Bound> {
    let allowed_uid = resolve_allowed_uid(cli.allowed_uid, console_uid)?;
    let version = helper_version()?;
    let socket = cli.socket();
    server::listener::bind(&socket, allowed_uid, version, cli.read_timeout())
        .with_context(|| format!("cannot listen on {socket}"))
}

/// The real console-user lookup (macOS: owner of `/dev/console`).
///
/// # Errors
/// When `/dev/console` can't be read.
pub fn console_uid() -> io::Result<u32> {
    platform::console_uid()
}

/// Whether the Helper runs as root (effective UID 0).
#[must_use]
pub fn is_root() -> bool {
    platform::is_root()
}

/// The Helper's log sink: its rolling files under `/Library/Logs/<bundle id>/` when it runs as
/// root, else stderr only.
#[must_use]
pub fn log_sink(is_root: bool) -> Sink {
    if is_root {
        Sink::File(FileSpec::helper_root())
    } else {
        Sink::Stderr
    }
}

/// The start-up lines: `started` (info) and the level in use (debug). They carry no path.
pub fn log_startup(level: LogLevel) {
    tracing::info!(
        event = "started",
        binary = "helper",
        version = env!("CARGO_PKG_VERSION")
    );
    tracing::debug!(event = "log_level", level = %level);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn helper_version_is_the_crate_version() {
        assert_eq!(
            helper_version().unwrap().to_string(),
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn allowed_uid_flag_wins_over_the_console_user() {
        let uid = resolve_allowed_uid(Some(42), || panic!("console must not be read")).unwrap();
        assert_eq!(uid, 42);
        assert_eq!(resolve_allowed_uid(None, || Ok(501)).unwrap(), 501);
    }

    #[test]
    fn resolve_allowed_uid_refuses_when_console_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("h.sock");
        let cli =
            cli::Cli::try_parse_from(["helper", "--socket", socket.to_str().unwrap()]).unwrap();
        let err = start(&cli, || {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot read the console user (/dev/console): PermissionDenied; pass --allowed-uid"
        );
        assert!(!socket.exists(), "nothing may be bound");
    }

    #[test]
    fn log_sink_is_stderr_unless_root() {
        assert_eq!(log_sink(false), Sink::Stderr);
        assert_eq!(log_sink(true), Sink::File(FileSpec::helper_root()));
    }

    #[test]
    fn startup_lines_carry_no_path() {
        let logs = ocui_test_support::capture_logs();
        log_startup(LogLevel::Debug);
        let text = logs.text();
        assert!(
            text.contains("event=\"started\"") && text.contains("binary=\"helper\""),
            "{text}"
        );
        assert!(text.contains("event=\"log_level\" level=debug"), "{text}");
        assert!(!text.contains('/'), "{text}");
    }
}
