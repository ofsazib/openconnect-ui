//! Sans-IO protocol state machines for both ends of a connection.

use super::secret::Secret;
use super::{IpcError, PROTOCOL_VERSION, Reply, Request, Version};
use crate::profile::Profile;

/// A command the session hands to the Tunnel's owner (the Helper's Tunnel actor).
/// `Debug` shows the Profile's id only and redacts the secret.
#[derive(Debug, PartialEq, Eq)]
pub enum TunnelCommand {
    /// Start a Tunnel.
    Connect {
        /// The validated Profile.
        profile: Profile,
        /// The secret for openconnect's stdin.
        secret: Secret,
    },
    /// Tear the Tunnel down.
    Disconnect,
    /// Report the Tunnel's state.
    Status,
    /// Run the fingerprint probe (task 013): no secret.
    Probe {
        /// The validated Profile.
        profile: Profile,
    },
    /// End openconnect with SIGHUP before sleep (task 014).
    Suspend,
    /// Send openconnect SIGUSR2 after a network change (task 014).
    Kick,
    /// Answer the code prompt with this code (task 018).
    ProvideOtp {
        /// The code.
        code: super::OtpCode,
    },
    /// Turn the kill switch off (task 032).
    KillSwitchOff,
}

/// What the server does with one input.
#[derive(Debug, PartialEq, Eq)]
#[allow(
    clippy::large_enum_variant,
    reason = "one Step per received frame, moved once; `Tunnel` carries the `Connect` Profile (task 026 added its DNS lists)"
)]
pub enum Step {
    /// Send `reply`; `close = true`: close the connection after it.
    Reply {
        /// The reply to send.
        reply: Reply,
        /// `true`: close the connection after sending `reply`.
        close: bool,
    },
    /// Hand the command to the Tunnel's owner, send its reply, keep the connection open.
    Tunnel(TunnelCommand),
    /// Ask the Tunnel's owner for a subscription and turn the connection into its event stream.
    Subscribe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServerState {
    AwaitHello,
    Ready,
    Subscribed,
    Closed,
}

/// The Helper's side of one connection.
///
/// Transitions (closed list; every other pair is refused with [`IpcError::OutOfOrder`] and closes):
/// `AwaitHello` + `Hello{PROTOCOL_VERSION}` → ack, `Ready`; `AwaitHello` + `Hello{other}` →
/// [`IpcError::UnsupportedVersion`], close; `Ready` + `Ping` → `Pong`, `Ready`; `Ready` +
/// `Connect` / `Disconnect` / `Status` / `ProbeFingerprint` / `Suspend` / `Kick` / `ProvideOtp` / `KillSwitchOff` → [`Step::Tunnel`], `Ready`; `Ready` + `Subscribe` →
/// [`Step::Subscribe`], `Subscribed`; `Subscribed` + any request → [`IpcError::Malformed`], close;
/// a decode error in any state → that error, close.
#[derive(Debug, Clone)]
pub struct ServerSession {
    state: ServerState,
    helper_version: Version,
}

impl ServerSession {
    /// A session waiting for `Hello`, answering `Ping` with `helper_version`.
    #[must_use]
    pub fn new(helper_version: Version) -> Self {
        ServerSession {
            state: ServerState::AwaitHello,
            helper_version,
        }
    }

    /// Handles one decoded frame (or its decode error).
    pub fn handle(&mut self, input: Result<Request, IpcError>) -> Step {
        let (step, next) = match (self.state, input) {
            (ServerState::AwaitHello, Ok(Request::Hello { protocol_version }))
                if protocol_version == PROTOCOL_VERSION =>
            {
                (
                    reply(Reply::Hello {
                        protocol_version: PROTOCOL_VERSION,
                    }),
                    ServerState::Ready,
                )
            }
            (ServerState::AwaitHello, Ok(Request::Hello { .. })) => (
                reply(Reply::Error {
                    code: IpcError::UnsupportedVersion,
                }),
                ServerState::Closed,
            ),
            (ServerState::Ready, Ok(Request::Ping {})) => (
                reply(Reply::Pong {
                    helper_version: self.helper_version,
                }),
                ServerState::Ready,
            ),
            (ServerState::Ready, Ok(Request::Connect { profile, secret })) => (
                Step::Tunnel(TunnelCommand::Connect {
                    profile: profile.into_profile(),
                    secret,
                }),
                ServerState::Ready,
            ),
            (ServerState::Ready, Ok(Request::Disconnect {})) => {
                (Step::Tunnel(TunnelCommand::Disconnect), ServerState::Ready)
            }
            (ServerState::Ready, Ok(Request::Status {})) => {
                (Step::Tunnel(TunnelCommand::Status), ServerState::Ready)
            }
            (ServerState::Ready, Ok(Request::ProbeFingerprint { profile })) => (
                Step::Tunnel(TunnelCommand::Probe {
                    profile: profile.into_profile(),
                }),
                ServerState::Ready,
            ),
            (ServerState::Ready, Ok(Request::Suspend {})) => {
                (Step::Tunnel(TunnelCommand::Suspend), ServerState::Ready)
            }
            (ServerState::Ready, Ok(Request::Kick {})) => {
                (Step::Tunnel(TunnelCommand::Kick), ServerState::Ready)
            }
            (ServerState::Ready, Ok(Request::ProvideOtp { code })) => (
                Step::Tunnel(TunnelCommand::ProvideOtp { code }),
                ServerState::Ready,
            ),
            (ServerState::Ready, Ok(Request::KillSwitchOff {})) => (
                Step::Tunnel(TunnelCommand::KillSwitchOff),
                ServerState::Ready,
            ),
            (ServerState::Ready, Ok(Request::Subscribe {})) => {
                (Step::Subscribe, ServerState::Subscribed)
            }
            (ServerState::Subscribed, Ok(_)) => (
                reply(Reply::Error {
                    code: IpcError::Malformed,
                }),
                ServerState::Closed,
            ),
            (_, Err(code)) => (reply(Reply::Error { code }), ServerState::Closed),
            (
                ServerState::AwaitHello,
                Ok(
                    Request::Ping {}
                    | Request::Connect { .. }
                    | Request::Disconnect {}
                    | Request::Status {}
                    | Request::Subscribe {}
                    | Request::ProbeFingerprint { .. }
                    | Request::Suspend {}
                    | Request::Kick {}
                    | Request::ProvideOtp { .. }
                    | Request::KillSwitchOff {},
                ),
            )
            | (ServerState::Ready, Ok(Request::Hello { .. }))
            | (ServerState::Closed, Ok(_)) => (
                reply(Reply::Error {
                    code: IpcError::OutOfOrder,
                }),
                ServerState::Closed,
            ),
        };
        self.state = next;
        match step {
            Step::Reply { reply, .. } => Step::Reply {
                reply,
                close: next == ServerState::Closed,
            },
            other @ (Step::Tunnel(_) | Step::Subscribe) => other,
        }
    }
}

fn reply(reply: Reply) -> Step {
    Step::Reply {
        reply,
        close: false,
    }
}

/// Why a client exchange failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SessionFailure {
    /// The Helper refused with this code.
    #[error("the Helper refused the request ({0:?})")]
    Refused(IpcError),
    /// The reply was not the one expected in this state.
    #[error("the Helper sent an unexpected reply")]
    BadReply,
}

/// Where a client exchange stands after a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientStep {
    /// The `Hello` was accepted; waiting for `Pong`.
    AwaitPong,
    /// The exchange finished with the Helper's version.
    Done(Version),
    /// The exchange failed.
    Failed(SessionFailure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientState {
    AwaitAck,
    AwaitPong,
    Finished,
}

/// The Agent's side of a `Hello` + `Ping` exchange: accepts only an ack for
/// [`PROTOCOL_VERSION`], then a `Pong`.
#[derive(Debug, Clone)]
pub struct ClientSession {
    state: ClientState,
}

impl Default for ClientSession {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientSession {
    /// A session about to send its opening messages.
    #[must_use]
    pub fn new() -> Self {
        ClientSession {
            state: ClientState::AwaitAck,
        }
    }

    /// The messages the client sends first, in order.
    #[must_use]
    pub fn opening() -> [Request; 2] {
        [
            Request::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
            Request::Ping {},
        ]
    }

    /// Feeds one reply.
    pub fn on_reply(&mut self, reply: Reply) -> ClientStep {
        let step = match (self.state, reply) {
            (ClientState::AwaitAck, Reply::Hello { protocol_version })
                if protocol_version == PROTOCOL_VERSION =>
            {
                ClientStep::AwaitPong
            }
            (ClientState::AwaitPong, Reply::Pong { helper_version }) => {
                ClientStep::Done(helper_version)
            }
            (ClientState::AwaitAck | ClientState::AwaitPong, Reply::Error { code }) => {
                ClientStep::Failed(SessionFailure::Refused(code))
            }
            _ => ClientStep::Failed(SessionFailure::BadReply),
        };
        self.state = match step {
            ClientStep::AwaitPong => ClientState::AwaitPong,
            ClientStep::Done(_) | ClientStep::Failed(_) => ClientState::Finished,
        };
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: Version = Version {
        major: 0,
        minor: 1,
        patch: 0,
    };

    type Input = Result<Request, IpcError>;
    type Case = (&'static str, Vec<(Input, Step)>);

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn hello(v: u32) -> Input {
        Ok(Request::Hello {
            protocol_version: v,
        })
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn ping() -> Input {
        Ok(Request::Ping {})
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn connect() -> Input {
        Ok(crate::ipc::test_fixtures::connect_request("pw"))
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn disconnect() -> Input {
        Ok(Request::Disconnect {})
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn status() -> Input {
        Ok(Request::Status {})
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn subscribe() -> Input {
        Ok(Request::Subscribe {})
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn probe() -> Input {
        Ok(crate::ipc::test_fixtures::probe_request())
    }

    fn tunnel_probe() -> Step {
        Step::Tunnel(TunnelCommand::Probe {
            profile: crate::ipc::test_fixtures::profile(),
        })
    }

    fn every_request() -> Vec<Input> {
        vec![
            probe(),
            hello(2),
            ping(),
            connect(),
            disconnect(),
            status(),
            subscribe(),
            Ok(Request::Suspend {}),
            Ok(Request::Kick {}),
            provide_otp(),
            Ok(Request::KillSwitchOff {}),
        ]
    }

    #[expect(clippy::unnecessary_wraps, reason = "builds the session's input type")]
    fn provide_otp() -> Input {
        Ok(Request::ProvideOtp {
            code: crate::ipc::OtpCode::parse("123456".to_owned().into()).unwrap(),
        })
    }

    /// Task 014 AC8: `Suspend` and `Kick` before `Hello` are `OutOfOrder`; after it they go to
    /// the Tunnel; after `Subscribe` they are `Malformed`; each refusal closes.
    #[test]
    fn suspend_and_kick_before_hello_are_out_of_order() {
        for (request, command) in [
            (Request::Suspend {}, TunnelCommand::Suspend),
            (Request::Kick {}, TunnelCommand::Kick),
        ] {
            let mut s = ServerSession::new(V);
            let again = || match &request {
                Request::Suspend {} => Ok(Request::Suspend {}),
                _ => Ok(Request::Kick {}),
            };
            assert_eq!(s.handle(again()), err(IpcError::OutOfOrder));
            let mut s = ServerSession::new(V);
            assert_eq!(s.handle(hello(2)), ack());
            assert_eq!(s.handle(again()), Step::Tunnel(command));
            assert_eq!(s.handle(subscribe()), Step::Subscribe);
            assert_eq!(s.handle(again()), err(IpcError::Malformed));
        }
    }

    fn err(code: IpcError) -> Step {
        Step::Reply {
            reply: Reply::Error { code },
            close: true,
        }
    }

    fn ack() -> Step {
        Step::Reply {
            reply: Reply::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
            close: false,
        }
    }

    fn pong() -> Step {
        Step::Reply {
            reply: Reply::Pong { helper_version: V },
            close: false,
        }
    }

    fn tunnel_connect() -> Step {
        let Ok(Request::Connect { profile, secret }) = connect() else {
            unreachable!()
        };
        Step::Tunnel(TunnelCommand::Connect {
            profile: profile.into_profile(),
            secret,
        })
    }

    /// Each case: the inputs fed in order and the step expected for each.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    fn server_session_table() {
        let mut cases: Vec<Case> = vec![
            ("hello then ping", vec![(hello(2), ack()), (ping(), pong())]),
            (
                "repeated pings",
                vec![
                    (hello(2), ack()),
                    (ping(), pong()),
                    (ping(), pong()),
                    (ping(), pong()),
                ],
            ),
            (
                "hello v0",
                vec![(hello(0), err(IpcError::UnsupportedVersion))],
            ),
            (
                "hello v1",
                vec![(hello(1), err(IpcError::UnsupportedVersion))],
            ),
            (
                "hello v3",
                vec![(hello(3), err(IpcError::UnsupportedVersion))],
            ),
            (
                "hello u32::MAX",
                vec![(hello(u32::MAX), err(IpcError::UnsupportedVersion))],
            ),
            (
                "ping before hello",
                vec![(ping(), err(IpcError::OutOfOrder))],
            ),
            (
                "connect before hello",
                vec![(connect(), err(IpcError::OutOfOrder))],
            ),
            (
                "disconnect before hello",
                vec![(disconnect(), err(IpcError::OutOfOrder))],
            ),
            (
                "status before hello",
                vec![(status(), err(IpcError::OutOfOrder))],
            ),
            (
                "tunnel commands when ready, then ping",
                vec![
                    (hello(2), ack()),
                    (connect(), tunnel_connect()),
                    (disconnect(), Step::Tunnel(TunnelCommand::Disconnect)),
                    (status(), Step::Tunnel(TunnelCommand::Status)),
                    (ping(), pong()),
                ],
            ),
            (
                "hello twice",
                vec![(hello(2), ack()), (hello(2), err(IpcError::OutOfOrder))],
            ),
            (
                "hello twice, bad version second",
                vec![(hello(2), ack()), (hello(1), err(IpcError::OutOfOrder))],
            ),
            (
                "anything after close",
                vec![
                    (hello(1), err(IpcError::UnsupportedVersion)),
                    (hello(2), err(IpcError::OutOfOrder)),
                ],
            ),
            (
                "tunnel commands after close",
                vec![
                    (hello(1), err(IpcError::UnsupportedVersion)),
                    (connect(), err(IpcError::OutOfOrder)),
                ],
            ),
            (
                "disconnect after close",
                vec![
                    (ping(), err(IpcError::OutOfOrder)),
                    (disconnect(), err(IpcError::OutOfOrder)),
                ],
            ),
            (
                "status after close",
                vec![
                    (ping(), err(IpcError::OutOfOrder)),
                    (status(), err(IpcError::OutOfOrder)),
                ],
            ),
            (
                "ping after close",
                vec![
                    (ping(), err(IpcError::OutOfOrder)),
                    (ping(), err(IpcError::OutOfOrder)),
                ],
            ),
        ];
        // Task 013 T08: `ProbeFingerprint` in each session state.
        cases.push((
            "probe when ready, then ping",
            vec![
                (hello(2), ack()),
                (probe(), tunnel_probe()),
                (ping(), pong()),
            ],
        ));
        cases.push((
            "probe before hello",
            vec![(probe(), err(IpcError::OutOfOrder))],
        ));
        cases.push((
            "probe after close",
            vec![
                (hello(1), err(IpcError::UnsupportedVersion)),
                (probe(), err(IpcError::OutOfOrder)),
            ],
        ));
        cases.push((
            "subscribe before hello",
            vec![(subscribe(), err(IpcError::OutOfOrder))],
        ));
        cases.push((
            "subscribe after close",
            vec![
                (hello(1), err(IpcError::UnsupportedVersion)),
                (subscribe(), err(IpcError::OutOfOrder)),
            ],
        ));
        cases.push((
            "subscribe after ping",
            vec![
                (hello(2), ack()),
                (ping(), pong()),
                (subscribe(), Step::Subscribe),
            ],
        ));
        for input in every_request() {
            cases.push((
                "a request after subscribe",
                vec![
                    (hello(2), ack()),
                    (subscribe(), Step::Subscribe),
                    (input, err(IpcError::Malformed)),
                    (ping(), err(IpcError::OutOfOrder)),
                ],
            ));
        }
        for code in IpcError::ALL {
            cases.push((
                "decode error after subscribe",
                vec![
                    (hello(2), ack()),
                    (subscribe(), Step::Subscribe),
                    (Err(code), err(code)),
                ],
            ));
            cases.push(("decode error before hello", vec![(Err(code), err(code))]));
            cases.push((
                "decode error when ready",
                vec![(hello(2), ack()), (Err(code), err(code))],
            ));
        }
        for (name, steps) in cases {
            let mut session = ServerSession::new(V);
            for (i, (input, want)) in steps.into_iter().enumerate() {
                assert_eq!(session.handle(input), want, "{name}, step {i}");
            }
        }
    }

    #[test]
    fn client_opening_is_hello_then_ping() {
        assert_eq!(
            ClientSession::opening(),
            [
                Request::Hello {
                    protocol_version: 2
                },
                Request::Ping {}
            ]
        );
    }

    #[test]
    fn client_session_accepts_only_ack_then_pong() {
        let ack = Reply::Hello {
            protocol_version: PROTOCOL_VERSION,
        };
        let pong = Reply::Pong { helper_version: V };
        let cases: Vec<(&str, Vec<Reply>, ClientStep)> = vec![
            (
                "ack then pong",
                vec![ack.clone(), pong.clone()],
                ClientStep::Done(V),
            ),
            (
                "pong first",
                vec![pong.clone()],
                ClientStep::Failed(SessionFailure::BadReply),
            ),
            (
                "ack for another version",
                vec![Reply::Hello {
                    protocol_version: 1,
                }],
                ClientStep::Failed(SessionFailure::BadReply),
            ),
            (
                "two acks",
                vec![ack.clone(), ack.clone()],
                ClientStep::Failed(SessionFailure::BadReply),
            ),
            (
                "error instead of ack",
                vec![Reply::Error {
                    code: IpcError::UnsupportedVersion,
                }],
                ClientStep::Failed(SessionFailure::Refused(IpcError::UnsupportedVersion)),
            ),
            (
                "error instead of pong",
                vec![
                    ack.clone(),
                    Reply::Error {
                        code: IpcError::OutOfOrder,
                    },
                ],
                ClientStep::Failed(SessionFailure::Refused(IpcError::OutOfOrder)),
            ),
            (
                "anything after done",
                vec![ack.clone(), pong.clone(), pong.clone()],
                ClientStep::Failed(SessionFailure::BadReply),
            ),
        ];
        for (name, replies, want) in cases {
            let mut session = ClientSession::new();
            let mut last = None;
            for reply in replies {
                last = Some(session.on_reply(reply));
            }
            assert_eq!(last, Some(want), "{name}");
        }
    }

    /// T16 (task 018): `ProvideOtp` only in `Ready`; before `Hello` out of order; in a
    /// subscription malformed.
    #[test]
    fn provide_otp_rows() {
        let mut s = ServerSession::new(V);
        assert_eq!(s.handle(provide_otp()), err(IpcError::OutOfOrder));
        let mut s = ServerSession::new(V);
        assert_eq!(s.handle(hello(2)), ack());
        let Ok(Request::ProvideOtp { code }) = provide_otp() else {
            unreachable!()
        };
        assert_eq!(
            s.handle(provide_otp()),
            Step::Tunnel(TunnelCommand::ProvideOtp { code })
        );
        assert_eq!(s.handle(subscribe()), Step::Subscribe);
        assert_eq!(s.handle(provide_otp()), err(IpcError::Malformed));
    }

    /// T13 (task 032, AC5): `KillSwitchOff` before `Hello` → `OutOfOrder` and close; after it →
    /// the Tunnel; after `Subscribe` → `Malformed` and close.
    #[test]
    fn kill_switch_off_session_rows() {
        let off = || Ok(Request::KillSwitchOff {});
        let mut s = ServerSession::new(V);
        assert_eq!(s.handle(off()), err(IpcError::OutOfOrder));
        assert_eq!(s.handle(hello(2)), err(IpcError::OutOfOrder));
        let mut s = ServerSession::new(V);
        assert_eq!(s.handle(hello(2)), ack());
        assert_eq!(s.handle(off()), Step::Tunnel(TunnelCommand::KillSwitchOff));
        assert_eq!(s.handle(off()), Step::Tunnel(TunnelCommand::KillSwitchOff));
        assert_eq!(s.handle(subscribe()), Step::Subscribe);
        assert_eq!(s.handle(off()), err(IpcError::Malformed));
    }
}
