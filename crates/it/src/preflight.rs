//! `make it`'s Helper check (plan G1): a container starts only after the Helper answered
//! `Status{Idle}`. [`verdict`] classifies the `Status` exchange by an exhaustive match; only
//! `Status{Idle}` passes.

use ocui_core::ipc::{Reply, TunnelState};

use crate::client::ItError;

/// What `it-preflight` reports (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// `Status{Idle}`: no Tunnel, `make it` may start.
    Idle,
    /// The Helper could not be reached or refused the session.
    Unreachable,
    /// The Helper reports a Tunnel state other than `Idle` (its kind).
    Busy(&'static str),
    /// A reply that is not `Status`.
    BadReply,
}

impl Verdict {
    /// The exit code `scripts/it.sh` reads: `Idle` 0, `Unreachable` 3, `Busy` 4, `BadReply` 5.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::Unreachable => 3,
            Self::Busy(_) => 4,
            Self::BadReply => 5,
        }
    }
}

/// Classifies the result of a `Status` request.
#[must_use]
pub fn verdict(result: Result<Reply, ItError>) -> Verdict {
    match result {
        Ok(Reply::Status { state, .. }) => match state {
            TunnelState::Idle {} => Verdict::Idle,
            TunnelState::Connecting { .. }
            | TunnelState::Connected { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Disconnecting {}
            | TunnelState::Exited { .. }
            | TunnelState::Suspended { .. } => Verdict::Busy(state.kind()),
        },
        Ok(
            Reply::Hello { .. }
            | Reply::Pong { .. }
            | Reply::Connecting { .. }
            | Reply::Disconnected { .. }
            | Reply::StateChanged { .. }
            | Reply::CookieIssued { .. }
            | Reply::Fingerprint { .. }
            | Reply::ProbeFailed { .. }
            | Reply::Suspended { .. }
            | Reply::Kicked {}
            | Reply::OtpRequested { .. }
            | Reply::KillSwitchCleared {}
            | Reply::KillSwitchChanged { .. }
            | Reply::Refused { .. }
            | Reply::Error { .. },
        )
        | Err(ItError::BadReply) => Verdict::BadReply,
        Err(
            ItError::NotRunning
            | ItError::Io(_)
            | ItError::TimedOut
            | ItError::Closed
            | ItError::Protocol(_),
        ) => Verdict::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::net::{IpAddr, Ipv4Addr};

    use ocui_core::ipc::{ExitReason, IpcError, TunnelError, Version};
    use ocui_core::profile::ProfileId;

    use super::*;

    #[allow(clippy::unnecessary_wraps)] // the table's inputs are Results
    fn status(state: TunnelState) -> Result<Reply, ItError> {
        Ok(Reply::Status {
            state,
            kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
        })
    }

    #[test]
    fn only_idle_passes() {
        let id = ProfileId::new_v4();
        let cases: Vec<(Result<Reply, ItError>, u8)> = vec![
            (status(TunnelState::Idle {}), 0),
            (status(TunnelState::Connecting { profile_id: id }), 4),
            (
                status(TunnelState::Connected {
                    profile_id: id,
                    ip: IpAddr::V4(Ipv4Addr::new(10, 217, 66, 2)),
                    since: 1,
                }),
                4,
            ),
            (status(TunnelState::AwaitingOtp { profile_id: id }), 4),
            (status(TunnelState::Disconnecting {}), 4),
            (
                status(TunnelState::Exited {
                    profile_id: id,
                    reason: ExitReason::AuthFailed,
                    at: 1,
                    was_connected: false,
                }),
                4,
            ),
            (
                status(TunnelState::Suspended {
                    profile_id: id,
                    at: 1,
                }),
                4,
            ),
            (Err(ItError::NotRunning), 3),
            (Err(ItError::TimedOut), 3),
            (Err(ItError::Closed), 3),
            (Err(ItError::Io(io::ErrorKind::PermissionDenied)), 3),
            (Err(ItError::Protocol(IpcError::UnsupportedVersion)), 3),
            (Err(ItError::Protocol(IpcError::PeerRejected)), 3),
            (
                Ok(Reply::Pong {
                    helper_version: Version {
                        major: 0,
                        minor: 1,
                        patch: 0,
                    },
                }),
                5,
            ),
            (
                Ok(Reply::Refused {
                    error: TunnelError::Busy,
                }),
                5,
            ),
            (
                Ok(Reply::StateChanged {
                    state: TunnelState::Idle {},
                }),
                5,
            ),
            (Ok(Reply::KillSwitchCleared {}), 5),
            (
                Ok(Reply::KillSwitchChanged {
                    kill_switch: ocui_core::killswitch::KillSwitchStatus::Active,
                }),
                5,
            ),
            (Err(ItError::BadReply), 5),
        ];
        for (input, code) in cases {
            let shown = format!("{input:?}");
            assert_eq!(verdict(input).exit_code(), code, "{shown}");
        }
    }

    #[test]
    fn busy_names_the_state_kind() {
        let v = verdict(status(TunnelState::Suspended {
            profile_id: ProfileId::new_v4(),
            at: 1,
        }));
        assert_eq!(v, Verdict::Busy("Suspended"));
    }
}
