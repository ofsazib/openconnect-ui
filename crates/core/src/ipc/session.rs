//! Sans-IO protocol state machines for both ends of a connection.

use super::{IpcError, PROTOCOL_VERSION, Reply, Request, Version};

/// What the server sends back for one input, and whether it closes the connection after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The reply to send.
    pub reply: Reply,
    /// `true`: close the connection after sending `reply`.
    pub close: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServerState {
    AwaitHello,
    Ready,
    Closed,
}

/// The Helper's side of one connection.
///
/// Transitions (closed list; every other pair is refused with [`IpcError::OutOfOrder`] and closes):
/// `AwaitHello` + `Hello{PROTOCOL_VERSION}` → ack, `Ready`; `AwaitHello` + `Hello{other}` →
/// [`IpcError::UnsupportedVersion`], close; `Ready` + `Ping` → `Pong`, `Ready`; a decode error in
/// any state → that error, close.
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
        let (reply, next) = match (self.state, input) {
            (ServerState::AwaitHello, Ok(Request::Hello { protocol_version }))
                if protocol_version == PROTOCOL_VERSION =>
            {
                (
                    Reply::Hello {
                        protocol_version: PROTOCOL_VERSION,
                    },
                    ServerState::Ready,
                )
            }
            (ServerState::AwaitHello, Ok(Request::Hello { .. })) => (
                Reply::Error {
                    code: IpcError::UnsupportedVersion,
                },
                ServerState::Closed,
            ),
            (ServerState::Ready, Ok(Request::Ping {})) => (
                Reply::Pong {
                    helper_version: self.helper_version,
                },
                ServerState::Ready,
            ),
            (_, Err(code)) => (Reply::Error { code }, ServerState::Closed),
            (ServerState::AwaitHello, Ok(Request::Ping {}))
            | (ServerState::Ready, Ok(Request::Hello { .. }))
            | (ServerState::Closed, Ok(_)) => (
                Reply::Error {
                    code: IpcError::OutOfOrder,
                },
                ServerState::Closed,
            ),
        };
        self.state = next;
        Step {
            reply,
            close: next == ServerState::Closed,
        }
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

    fn err(code: IpcError) -> Step {
        Step {
            reply: Reply::Error { code },
            close: true,
        }
    }

    fn ack() -> Step {
        Step {
            reply: Reply::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
            close: false,
        }
    }

    fn pong() -> Step {
        Step {
            reply: Reply::Pong { helper_version: V },
            close: false,
        }
    }

    /// Each case: the inputs fed in order and the step expected for each.
    #[test]
    fn server_session_table() {
        let mut cases: Vec<Case> = vec![
            ("hello then ping", vec![(hello(1), ack()), (ping(), pong())]),
            (
                "repeated pings",
                vec![
                    (hello(1), ack()),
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
                "hello v2",
                vec![(hello(2), err(IpcError::UnsupportedVersion))],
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
                "hello twice",
                vec![(hello(1), ack()), (hello(1), err(IpcError::OutOfOrder))],
            ),
            (
                "hello twice, bad version second",
                vec![(hello(1), ack()), (hello(2), err(IpcError::OutOfOrder))],
            ),
            (
                "anything after close",
                vec![
                    (hello(0), err(IpcError::UnsupportedVersion)),
                    (hello(1), err(IpcError::OutOfOrder)),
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
        for code in IpcError::ALL {
            cases.push(("decode error before hello", vec![(Err(code), err(code))]));
            cases.push((
                "decode error when ready",
                vec![(hello(1), ack()), (Err(code), err(code))],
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
                    protocol_version: 1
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
                    protocol_version: 2,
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
}
