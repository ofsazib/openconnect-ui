//! The Tunnel's wire types: its state as `Status` and `Subscribe` report it, why openconnect
//! ended, how a teardown ended, and the Tunnel refusals. The only text a type here holds is a
//! Server fingerprint (validated by 001's rule on decode); `Debug` prints neither it nor the
//! assigned IP.

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::openconnect::parser::RedactedField;
use crate::profile::{Fingerprint, ProfileId};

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

/// Why openconnect ended on its own (closed list). `Debug` never prints the pin.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ExitReason {
    /// It printed an authentication failure (`Failed to complete authentication`, `Login failed`).
    AuthFailed,
    /// The server certificate was not trusted; openconnect suggested this pin.
    CertUntrusted {
        /// The server's pin.
        pin: Fingerprint,
    },
    /// No pinned fingerprint matched; the server's pin is this.
    CertMismatch {
        /// The server's pin.
        pin: Fingerprint,
    },
    /// The server rejected the Session cookie.
    CookieRejected,
    /// openconnect asked for a field the Helper does not answer (a second prompt, a prompt of
    /// another kind than a code, a prompt in a cookie run; task 018); the Helper tore it down.
    UnexpectedPrompt,
    /// No `ProvideOtp` arrived within 60 s of the code prompt (task 018); the Helper tore it
    /// down.
    OtpTimeout,
    /// It printed none of the above before ending.
    Exited {
        /// How it ended.
        code_or_signal: ExitKind,
    },
}

impl ExitReason {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AuthFailed => "AuthFailed",
            Self::CertUntrusted { .. } => "CertUntrusted",
            Self::CertMismatch { .. } => "CertMismatch",
            Self::CookieRejected => "CookieRejected",
            Self::UnexpectedPrompt => "UnexpectedPrompt",
            Self::OtpTimeout => "OtpTimeout",
            Self::Exited { .. } => "Exited",
        }
    }
}

impl fmt::Debug for ExitReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CertUntrusted { .. } | Self::CertMismatch { .. } => f
                .debug_struct(self.kind())
                .field("pin", &RedactedField)
                .finish(),
            Self::Exited { code_or_signal } => f
                .debug_struct("Exited")
                .field("code_or_signal", code_or_signal)
                .finish(),
            Self::AuthFailed | Self::CookieRejected | Self::UnexpectedPrompt | Self::OtpTimeout => {
                f.write_str(self.kind())
            }
        }
    }
}

/// The Tunnel's state as `Status` and `Subscribe` report it (closed list). `Debug` never prints
/// the IP or the pin.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum TunnelState {
    /// No openconnect runs.
    Idle {},
    /// A `Connect` is starting (verify, spawn, stdin write) or openconnect runs without having
    /// reported its address yet.
    Connecting {
        /// The Profile being connected.
        profile_id: ProfileId,
    },
    /// openconnect printed `Configured as <ip>` (or `Connected as <ip>`).
    Connected {
        /// The Profile.
        profile_id: ProfileId,
        /// The assigned address.
        ip: IpAddr,
        /// When that line was read, in seconds since the Unix epoch.
        since: u64,
    },
    /// openconnect asked for a one-time code and waits for `ProvideOtp` (task 018).
    AwaitingOtp {
        /// The Profile being connected.
        profile_id: ProfileId,
    },
    /// A teardown (`Disconnect`, `Suspend`, Helper shutdown, or a Helper-side teardown of task
    /// 018) is in progress.
    Disconnecting {},
    /// openconnect ended without a `Disconnect`; `Status` reports it once, then `Idle`.
    Exited {
        /// The Profile it ran for.
        profile_id: ProfileId,
        /// Why it ended.
        reason: ExitReason,
        /// When the Helper reaped the child, in seconds since the Unix epoch (task 010).
        at: u64,
        /// `true` only when openconnect had reported its address (`Connected`) before it ended;
        /// `false` when it ended while connecting or failed to start (task 010).
        was_connected: bool,
    },
    /// openconnect ended through a `Suspend` (task 014): the gateway session was not logged
    /// off. `Status` reports it until the next `Connect` or `Disconnect`.
    Suspended {
        /// The Profile it ran for.
        profile_id: ProfileId,
        /// When the Helper reaped the child, in seconds since the Unix epoch.
        at: u64,
    },
}

impl TunnelState {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Idle {} => "Idle",
            Self::Connecting { .. } => "Connecting",
            Self::Connected { .. } => "Connected",
            Self::AwaitingOtp { .. } => "AwaitingOtp",
            Self::Disconnecting {} => "Disconnecting",
            Self::Exited { .. } => "Exited",
            Self::Suspended { .. } => "Suspended",
        }
    }
}

impl fmt::Debug for TunnelState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Idle {} | Self::Disconnecting {} => f.write_str(self.kind()),
            Self::Connecting { profile_id } | Self::AwaitingOtp { profile_id } => f
                .debug_struct(self.kind())
                .field("profile_id", profile_id)
                .finish(),
            Self::Connected {
                profile_id, since, ..
            } => f
                .debug_struct("Connected")
                .field("profile_id", profile_id)
                .field("ip", &RedactedField)
                .field("since", since)
                .finish(),
            Self::Exited {
                profile_id,
                reason,
                at,
                was_connected,
            } => f
                .debug_struct("Exited")
                .field("profile_id", profile_id)
                .field("reason", reason)
                .field("at", at)
                .field("was_connected", was_connected)
                .finish(),
            Self::Suspended { profile_id, at } => f
                .debug_struct("Suspended")
                .field("profile_id", profile_id)
                .field("at", at)
                .finish(),
        }
    }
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

/// How a `Suspend` ended (task 014): the signal that ended the wait (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SuspendHow {
    /// The child exited within the wait after SIGHUP.
    Hangup,
    /// The child exited within the wait after SIGTERM.
    Terminated,
    /// The child was sent SIGKILL.
    Killed,
}

/// Why `verify()` refused the openconnect copy: the kind only (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnavailableReason {
    /// The copy failed the copy check (task 031): a directory, the manifest or a listed file
    /// failed its owner, mode, kind or hash rule, or an unlisted entry is there.
    CopyInvalid,
    /// The copy check did not finish within 5 s, or 4 earlier checks are still stalled (task 031).
    CopyCheckTimeout,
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
    /// The openconnect copy failed `verify()`.
    #[error("openconnect unavailable ({reason:?})")]
    OpenconnectUnavailable {
        /// The kind of refusal.
        reason: UnavailableReason,
    },
    /// openconnect could not be started, or its stdin could not be written.
    #[error("openconnect could not be started")]
    SpawnFailed,
    /// The Tunnel slot is busy (closed list of causes): a fingerprint probe holds it (task 013),
    /// or a `Kick` came within [`crate::tunnel::KICK_INTERVAL`] of the last one the Helper acted
    /// on (sent SIGUSR2, or found its child already reaped) (task 014).
    #[error("busy")]
    Busy,
    /// A `ProvideOtp` while the Tunnel is not `AwaitingOtp` (task 018); nothing was written.
    #[error("no code is asked for")]
    NotAwaitingOtp,
    /// The kill switch could not be set up (a `Connect`; nothing was spawned) or turned off (a
    /// `KillSwitchOff`) (task 032).
    #[error("the kill switch could not be set up")]
    KillSwitchFailed,
}

/// Why a fingerprint probe read no pin (closed list, task 013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProbeFailure {
    /// openconnect, or its output, ended without printing a usable presented pin (no route, DNS,
    /// TLS refused, only a `CertUntrusted` line, or the never-matching pin itself).
    Network,
    /// The probe deadline (20 s) passed first.
    Timeout,
    /// The Helper stopped during the probe.
    Shutdown,
}

impl ProbeFailure {
    /// Every variant.
    pub const ALL: [Self; 3] = [Self::Network, Self::Timeout, Self::Shutdown];

    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::Shutdown => "shutdown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::Reply;

    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
    const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";

    /// Task 013 T09: the wire names and log kinds of `Busy` and `ProbeFailure`.
    #[test]
    fn busy_and_probe_failure_wire_names() {
        assert_eq!(
            serde_json::to_string(&TunnelError::Busy).unwrap(),
            r#""Busy""#
        );
        // One variant for both causes (task 013 probe, task 014 kick interval).
        assert_eq!(TunnelError::Busy.to_string(), "busy");
        for (r, wire, kind) in [
            (ProbeFailure::Network, r#""Network""#, "network"),
            (ProbeFailure::Timeout, r#""Timeout""#, "timeout"),
            (ProbeFailure::Shutdown, r#""Shutdown""#, "shutdown"),
        ] {
            assert_eq!(serde_json::to_string(&r).unwrap(), wire);
            assert_eq!(r.kind(), kind);
        }
        assert_eq!(ProbeFailure::ALL.len(), 3);
    }

    /// T21 (wire side): `Debug` of each state, reason and reply holds no planted IP or pin.
    #[test]
    fn state_debug_redacts() {
        let id = ProfileId::parse(ID).unwrap();
        let pin = Fingerprint::try_from(PIN).unwrap();
        let mut values: Vec<(String, &str)> = Vec::new();
        for ip in ["10.66.77.88", "2001:db8::77"] {
            let state = TunnelState::Connected {
                profile_id: id,
                ip: ip.parse().unwrap(),
                since: 7,
            };
            let reply = Reply::StateChanged {
                state: state.clone(),
            };
            values.push((
                format!("{state:?} {state:#?} {reply:?} {reply:#?}"),
                "Connected",
            ));
        }
        for reason in [
            ExitReason::CertUntrusted { pin: pin.clone() },
            ExitReason::CertMismatch { pin: pin.clone() },
        ] {
            let state = TunnelState::Exited {
                profile_id: id,
                reason: reason.clone(),
                at: 9,
                was_connected: true,
            };
            values.push((format!("{reason:?} {state:?} {state:#?}"), reason.kind()));
        }
        for (text, kind) in values {
            for planted in ["10.66.77.88", "2001:db8::77", PIN, &PIN[11..40]] {
                assert!(!text.contains(planted), "{text}");
            }
            assert!(text.contains("[redacted]"), "{text}");
            assert!(text.contains(kind), "{text}");
            assert!(text.contains(ID), "{text}");
        }
        assert_eq!(
            format!(
                "{:?}",
                TunnelState::Exited {
                    profile_id: id,
                    reason: ExitReason::Exited {
                        code_or_signal: ExitKind::Code(2)
                    },
                    at: 1_700_000_000,
                    was_connected: false,
                }
            ),
            format!(
                "Exited {{ profile_id: {:?}, reason: Exited {{ code_or_signal: Code(2) }}, at: 1700000000, was_connected: false }}",
                id
            )
        );
        assert_eq!(format!("{:?}", TunnelState::Idle {}), "Idle");
        assert_eq!(
            format!("{:?}", TunnelState::Disconnecting {}),
            "Disconnecting"
        );
        assert_eq!(
            format!(
                "{:?}",
                TunnelState::Suspended {
                    profile_id: id,
                    at: 9
                }
            ),
            format!("Suspended {{ profile_id: {id:?}, at: 9 }}")
        );
        assert_eq!(
            TunnelState::Suspended {
                profile_id: id,
                at: 9
            }
            .kind(),
            "Suspended"
        );
    }
}
