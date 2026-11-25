//! The Tunnel's wire types: its state as `Status` reports it, how a teardown ended, and the
//! Tunnel refusals. No type here holds text.

use serde::{Deserialize, Serialize};

use crate::profile::ProfileId;

/// How the child process ended (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExitKind {
    /// It exited with this code.
    Code(i32),
    /// A signal with this number ended it.
    Signal(i32),
    /// The OS reported neither a code nor a signal.
    Other,
}

/// The Tunnel's state as `Status` reports it (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum TunnelState {
    /// No openconnect runs.
    Idle {},
    /// A `Connect` is being started: verify, spawn and the stdin write.
    Starting {
        /// The Profile being connected.
        profile_id: ProfileId,
    },
    /// openconnect runs (until task 007 this is not "the Tunnel is up"); also reported while a
    /// teardown is in progress.
    Running {
        /// The Profile it runs for.
        profile_id: ProfileId,
        /// When it was spawned, in seconds since the Unix epoch.
        since: u64,
    },
    /// openconnect ended without a `Disconnect`; reported by one `Status`, then `Idle`.
    Exited {
        /// The Profile it ran for.
        profile_id: ProfileId,
        /// How it ended.
        code_or_signal: ExitKind,
    },
}

/// How a teardown ended: the signal that ended the wait (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Teardown {
    /// The child exited within the wait after SIGINT.
    Clean,
    /// The child exited within the wait after SIGTERM.
    Terminated,
    /// The child was sent SIGKILL.
    Killed,
}

/// Why `verify()` refused the pinned openconnect: the kind only (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnavailableReason {
    /// A pinned file or its directory failed the pin rule.
    Pin,
    /// `--version` could not start.
    VersionSpawn,
    /// `--version` ran past its deadline.
    VersionTimeout,
    /// `--version` exited non-zero or by a signal.
    VersionExit,
    /// `--version` printed no supported version.
    VersionUnsupported,
}

/// A command refused for the Tunnel's state; the connection stays open (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, thiserror::Error)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub enum TunnelError {
    /// A Tunnel is starting, running or stopping.
    #[error("already connected")]
    AlreadyConnected,
    /// No Tunnel runs.
    #[error("not connected")]
    NotConnected,
    /// The pinned openconnect failed `verify()`.
    #[error("openconnect unavailable ({reason:?})")]
    OpenconnectUnavailable {
        /// The kind of refusal.
        reason: UnavailableReason,
    },
    /// openconnect could not be started, or its stdin could not be written.
    #[error("openconnect could not be started")]
    SpawnFailed,
}
