//! Ending a Tunnel this run started, and only such a Tunnel (plan G4, plan fixes F1/F2). Used
//! after each scenario (`own` = that scenario's Profile id) and by `it-preflight
//! --disconnect-own` in `scripts/it.sh`'s cleanup (`own` = every id the run recorded).
//!
//! [`action`] maps the `Status` state to what to do, by an exhaustive match over the seven
//! `TunnelState` kinds:
//!
//! | state | action |
//! | --- | --- |
//! | `Idle` | `Done` |
//! | `Exited` of an own id | `Done` (that `Status` read consumed it) |
//! | `Connecting`, `Connected`, `AwaitingOtp` (task 018: a live Tunnel waiting on a code), `Suspended` of an own id | `Disconnect` |
//! | `Disconnecting` (no id) | `Poll` |
//! | any state naming another id | `Foreign`: no command |

use std::time::Duration;

use ocui_core::ipc::{Reply, Request, TunnelState};
use ocui_core::profile::ProfileId;
use tokio::time::{Instant, sleep};

use crate::client::{Conn, ItError};

/// How long [`Action::Poll`] waits for a teardown in progress to end.
pub const POLL_DEADLINE: Duration = Duration::from_secs(30);
const POLL_EVERY: Duration = Duration::from_millis(200);

/// What to do with the Helper's Tunnel (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Nothing runs for this run's Profiles.
    Done,
    /// Send `Disconnect`.
    Disconnect,
    /// A teardown is in progress: ask `Status` again.
    Poll,
    /// The Tunnel belongs to another Profile: send nothing.
    Foreign,
}

/// The action for `state` given this run's Profile ids `own`.
#[must_use]
pub fn action(state: &TunnelState, own: &[ProfileId]) -> Action {
    match state {
        TunnelState::Idle {} => Action::Done,
        TunnelState::Disconnecting {} => Action::Poll,
        TunnelState::Exited { profile_id, .. } => {
            if own.contains(profile_id) {
                Action::Done
            } else {
                Action::Foreign
            }
        }
        TunnelState::Connecting { profile_id }
        | TunnelState::Connected { profile_id, .. }
        | TunnelState::AwaitingOtp { profile_id }
        | TunnelState::Suspended { profile_id, .. } => {
            if own.contains(profile_id) {
                Action::Disconnect
            } else {
                Action::Foreign
            }
        }
    }
}

/// Why a teardown failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeardownError {
    /// A Tunnel of another Profile: nothing was sent.
    Foreign,
    /// The exchange with the Helper failed.
    Helper(ItError),
    /// A reply or state the table does not allow (its kind), or the poll deadline passed.
    Unexpected(&'static str),
}

impl TeardownError {
    /// `it-preflight --disconnect-own`'s exit code: `Foreign` 4; a Helper that can't be reached
    /// (`NotRunning`, `Io`, `TimedOut`, `Closed`, `Protocol`) 3; anything else 5.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Foreign => 4,
            Self::Helper(
                ItError::NotRunning
                | ItError::Io(_)
                | ItError::TimedOut
                | ItError::Closed
                | ItError::Protocol(_),
            ) => 3,
            Self::Helper(ItError::BadReply) | Self::Unexpected(_) => 5,
        }
    }
}

async fn status(conn: &mut Conn) -> Result<TunnelState, TeardownError> {
    match conn
        .request(&Request::Status {})
        .await
        .map_err(TeardownError::Helper)?
    {
        Reply::Status { state, .. } => Ok(state),
        _ => Err(TeardownError::Unexpected(
            "a reply to Status that is not Status",
        )),
    }
}

/// Reads `Status` and applies [`action`]: `Disconnect` sends `Disconnect`, expects
/// `Disconnected`, then `Status` must be `Idle`; `Poll` asks `Status` again until `Idle` or an own
/// `Exited`, within [`POLL_DEADLINE`].
///
/// # Errors
/// [`TeardownError`]; `Foreign` sends nothing.
pub async fn teardown(conn: &mut Conn, own: &[ProfileId]) -> Result<(), TeardownError> {
    let until = Instant::now() + POLL_DEADLINE;
    loop {
        let state = status(conn).await?;
        match action(&state, own) {
            Action::Done => return Ok(()),
            Action::Foreign => return Err(TeardownError::Foreign),
            Action::Disconnect => {
                match conn
                    .request(&Request::Disconnect {})
                    .await
                    .map_err(TeardownError::Helper)?
                {
                    Reply::Disconnected { .. } => {}
                    _ => return Err(TeardownError::Unexpected("a reply to Disconnect")),
                }
                return match status(conn).await? {
                    TunnelState::Idle {} => Ok(()),
                    other => Err(TeardownError::Unexpected(other.kind())),
                };
            }
            Action::Poll => {
                if Instant::now() >= until {
                    return Err(TeardownError::Unexpected("still Disconnecting after 30 s"));
                }
                sleep(POLL_EVERY).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use ocui_core::ipc::ExitReason;

    use super::*;

    fn states(id: ProfileId) -> Vec<(&'static str, TunnelState)> {
        vec![
            ("AwaitingOtp", TunnelState::AwaitingOtp { profile_id: id }),
            ("Connecting", TunnelState::Connecting { profile_id: id }),
            (
                "Connected",
                TunnelState::Connected {
                    profile_id: id,
                    ip: IpAddr::V4(Ipv4Addr::new(10, 217, 66, 2)),
                    since: 1,
                },
            ),
            (
                "Suspended",
                TunnelState::Suspended {
                    profile_id: id,
                    at: 1,
                },
            ),
            (
                "Exited",
                TunnelState::Exited {
                    profile_id: id,
                    reason: ExitReason::CookieRejected,
                    at: 1,
                    was_connected: true,
                },
            ),
        ]
    }

    #[test]
    fn after_hook_action() {
        let a = ProfileId::new_v4();
        let b = ProfileId::new_v4();
        let own = [a];
        assert_eq!(action(&TunnelState::Idle {}, &own), Action::Done);
        assert_eq!(action(&TunnelState::Disconnecting {}, &own), Action::Poll);
        for (kind, state) in states(a) {
            let want = if kind == "Exited" {
                Action::Done
            } else {
                Action::Disconnect
            };
            assert_eq!(action(&state, &own), want, "{kind} of an own id");
        }
        for (kind, state) in states(b) {
            assert_eq!(
                action(&state, &own),
                Action::Foreign,
                "{kind} of another id"
            );
        }
    }

    #[test]
    fn an_empty_own_list_never_disconnects() {
        for (kind, state) in states(ProfileId::new_v4()) {
            assert_eq!(action(&state, &[]), Action::Foreign, "{kind}");
        }
    }

    #[test]
    fn exit_codes() {
        assert_eq!(TeardownError::Foreign.exit_code(), 4);
        assert_eq!(TeardownError::Helper(ItError::NotRunning).exit_code(), 3);
        assert_eq!(TeardownError::Helper(ItError::TimedOut).exit_code(), 3);
        assert_eq!(TeardownError::Helper(ItError::BadReply).exit_code(), 5);
        assert_eq!(TeardownError::Unexpected("x").exit_code(), 5);
    }

    fn exited(id: ProfileId) -> TunnelState {
        TunnelState::Exited {
            profile_id: id,
            reason: ExitReason::AuthFailed,
            at: 1,
            was_connected: false,
        }
    }

    fn st(state: TunnelState) -> Reply {
        Reply::Status {
            state,
            kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
        }
    }

    async fn run(
        own: &[ProfileId],
        replies: Vec<Reply>,
    ) -> (Result<(), TeardownError>, Vec<&'static str>) {
        let fake = crate::fake_helper::start(replies);
        let mut conn = Conn::open(&fake.socket).await.unwrap();
        let result = teardown(&mut conn, own).await;
        let seen = fake.seen.lock().unwrap().clone();
        (result, seen)
    }

    #[tokio::test]
    async fn poll_then_own_exited_is_done() {
        let a = ProfileId::new_v4();
        let (r, seen) = run(&[a], vec![st(TunnelState::Disconnecting {}), st(exited(a))]).await;
        assert_eq!(r, Ok(()));
        assert_eq!(seen, ["Status", "Status"]);
        assert_eq!(r.map_err(TeardownError::exit_code), Ok(()));
    }

    #[tokio::test]
    async fn poll_then_idle_is_done() {
        let a = ProfileId::new_v4();
        let (r, _) = run(
            &[a],
            vec![st(TunnelState::Disconnecting {}), st(TunnelState::Idle {})],
        )
        .await;
        assert_eq!(r, Ok(()));
    }

    #[tokio::test]
    async fn poll_then_a_foreign_state_sends_nothing() {
        let a = ProfileId::new_v4();
        let (r, seen) = run(
            &[a],
            vec![
                st(TunnelState::Disconnecting {}),
                st(TunnelState::Connecting {
                    profile_id: ProfileId::new_v4(),
                }),
            ],
        )
        .await;
        assert_eq!(r, Err(TeardownError::Foreign));
        assert_eq!(seen, ["Status", "Status"]);
    }

    #[tokio::test]
    async fn own_connected_is_disconnected_then_idle() {
        let a = ProfileId::new_v4();
        let (r, seen) = run(
            &[a],
            vec![
                st(TunnelState::Connecting { profile_id: a }),
                Reply::Disconnected {
                    how: ocui_core::ipc::Teardown::Clean,
                },
                st(TunnelState::Idle {}),
            ],
        )
        .await;
        assert_eq!(r, Ok(()));
        assert_eq!(seen, ["Status", "Disconnect", "Status"]);
    }

    #[tokio::test]
    async fn disconnect_not_ending_idle_fails() {
        let a = ProfileId::new_v4();
        let (r, _) = run(
            &[a],
            vec![
                st(TunnelState::Suspended {
                    profile_id: a,
                    at: 1,
                }),
                Reply::Disconnected {
                    how: ocui_core::ipc::Teardown::Killed,
                },
                st(TunnelState::Disconnecting {}),
            ],
        )
        .await;
        assert_eq!(r, Err(TeardownError::Unexpected("Disconnecting")));
        let (r, _) = run(
            &[a],
            vec![
                st(TunnelState::Suspended {
                    profile_id: a,
                    at: 1,
                }),
                Reply::Refused {
                    error: ocui_core::ipc::TunnelError::NotConnected,
                },
            ],
        )
        .await;
        assert_eq!(r.map_err(TeardownError::exit_code), Err(5));
    }

    #[tokio::test]
    async fn a_foreign_tunnel_gets_no_command() {
        let (r, seen) = run(
            &[ProfileId::new_v4()],
            vec![st(TunnelState::Connected {
                profile_id: ProfileId::new_v4(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
                since: 1,
            })],
        )
        .await;
        assert_eq!(r, Err(TeardownError::Foreign));
        assert_eq!(seen, ["Status"]);
    }

    #[tokio::test]
    async fn own_awaiting_otp_is_disconnected_then_idle() {
        let a = ProfileId::new_v4();
        let (r, seen) = run(
            &[a],
            vec![
                st(TunnelState::AwaitingOtp { profile_id: a }),
                Reply::Disconnected {
                    how: ocui_core::ipc::Teardown::Clean,
                },
                st(TunnelState::Idle {}),
            ],
        )
        .await;
        assert_eq!(r, Ok(()));
        assert_eq!(seen, ["Status", "Disconnect", "Status"]);
    }

    #[tokio::test]
    async fn the_fake_helper_refuses_provide_otp() {
        let fake = crate::fake_helper::start(vec![]);
        let mut conn = Conn::open(&fake.socket).await.unwrap();
        let code = ocui_core::ipc::OtpCode::parse(ocui_core::redact::SecretString::from(
            "123456".to_owned(),
        ))
        .unwrap();
        let r = conn.request(&Request::ProvideOtp { code }).await;
        assert_eq!(
            r,
            Err(ItError::Protocol(ocui_core::ipc::IpcError::OutOfOrder))
        );
        assert_eq!(*fake.seen.lock().unwrap(), ["ProvideOtp"]);
    }
}
