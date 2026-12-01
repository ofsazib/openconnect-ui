//! The Agent's side of one control connection, sans-IO: `Hello` first, then exactly one
//! command, then nothing from the client.
//!
//! | state | frame | step | next |
//! | --- | --- | --- | --- |
//! | `AwaitHello` | `Hello { version: 1 }` | `Reply(Hello { version: 1 })` | `AwaitCommand` |
//! | `AwaitHello` | `Hello` of another version | `Refuse(UnsupportedVersion)` | `Closed` |
//! | `AwaitHello` | `List` / `Connect` / `Disconnect` / `Activate` | `Refuse(HelloRequired)` | `Closed` |
//! | `AwaitCommand` | `List` / `Connect` / `Disconnect` / `Activate` | `Command(_)` | `Done` |
//! | `AwaitCommand` | `Hello` | `Refuse(UnexpectedMessage)` | `Closed` |
//! | `Done`, `Closed` | any frame | `Refuse(UnexpectedMessage)` | `Closed` |
//! | any | a body [`decode_request`] refuses | `Refuse(that error)` | `Closed` |

use super::{
    CONTROL_PROTOCOL_VERSION, ControlCommand, ControlError, ControlReply, ControlRequest,
    decode_request,
};

/// Where a connection is (closed list; the module table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// No `Hello` yet.
    AwaitHello,
    /// `Hello` answered; the command is next.
    AwaitCommand,
    /// The command was taken.
    Done,
    /// A refusal was given.
    Closed,
}

/// What the server does with one frame (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStep {
    /// Write this reply and read on.
    Reply(ControlReply),
    /// Run this command.
    Command(ControlCommand),
    /// Write `Error { error }` and close.
    Refuse(ControlError),
}

/// One connection's protocol state.
#[derive(Debug)]
pub struct ControlSession {
    phase: Phase,
}

impl Default for ControlSession {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlSession {
    /// A connection before its `Hello`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: Phase::AwaitHello,
        }
    }

    /// The current phase.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// One frame's body (the module table).
    pub fn on_frame(&mut self, body: &[u8]) -> SessionStep {
        if matches!(self.phase, Phase::Done | Phase::Closed) {
            return self.refuse(ControlError::UnexpectedMessage);
        }
        let request = match decode_request(body) {
            Ok(r) => r,
            Err(e) => return self.refuse(e),
        };
        match (self.phase, request) {
            (Phase::AwaitHello, ControlRequest::Hello { version })
                if version == CONTROL_PROTOCOL_VERSION =>
            {
                self.phase = Phase::AwaitCommand;
                SessionStep::Reply(ControlReply::Hello {
                    version: CONTROL_PROTOCOL_VERSION,
                })
            }
            (Phase::AwaitHello, ControlRequest::Hello { .. }) => {
                self.refuse(ControlError::UnsupportedVersion)
            }
            (Phase::AwaitHello, _) => self.refuse(ControlError::HelloRequired),
            (Phase::AwaitCommand, ControlRequest::List {}) => self.command(ControlCommand::List),
            (Phase::AwaitCommand, ControlRequest::Connect { profile }) => {
                self.command(ControlCommand::Connect(profile))
            }
            (Phase::AwaitCommand, ControlRequest::Disconnect {}) => {
                self.command(ControlCommand::Disconnect)
            }
            (Phase::AwaitCommand, ControlRequest::Activate { what }) => {
                self.command(ControlCommand::Activate(what))
            }
            (Phase::AwaitCommand | Phase::Done | Phase::Closed, _) => {
                self.refuse(ControlError::UnexpectedMessage)
            }
        }
    }

    /// A refusal the transport found (an oversize or zero-length frame, a deadline, the peer
    /// check): the connection closes.
    pub fn refuse(&mut self, error: ControlError) -> SessionStep {
        self.phase = Phase::Closed;
        SessionStep::Refuse(error)
    }

    fn command(&mut self, command: ControlCommand) -> SessionStep {
        self.phase = Phase::Done;
        SessionStep::Command(command)
    }
}
