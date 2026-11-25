//! The Agent ⇄ Helper protocol.
//!
//! Wire format: each frame is a 4-byte big-endian length (`1..=`[`frame::MAX_FRAME_LEN`]) followed
//! by one JSON object, internally tagged by `type`, with unknown fields refused. A connection opens
//! with [`Request::Hello`] carrying [`PROTOCOL_VERSION`]; the only command after it is
//! [`Request::Ping`], answered by [`Reply::Pong`]. Every refusal is a [`Reply::Error`] holding an
//! [`IpcError`] code, after which the Helper closes the connection.
//!
//! The protocol logic is sans-IO ([`session`]): the Helper and the Agent drive the same state
//! machines over their own sockets.

pub mod frame;
pub mod message;
pub mod peer;
pub mod session;
pub mod socket_path;

pub use frame::{FrameLen, MAX_FRAME_LEN, encode};
pub use message::{KNOWN_REQUESTS, Reply, Request, Version, decode_reply, decode_request};
pub use peer::PeerPolicy;
pub use session::{ClientSession, ClientStep, ServerSession, SessionFailure, Step};
pub use socket_path::{MAX_SOCKET_PATH_BYTES, SocketPath, SocketPathError};

use serde::{Deserialize, Serialize};

/// The protocol version this build speaks; a `Hello` with any other version is refused.
pub const PROTOCOL_VERSION: u32 = 1;

/// A typed refusal sent as [`Reply::Error`]. Every variant is a bare code: no variant carries
/// text or data from the peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, thiserror::Error)]
#[non_exhaustive]
pub enum IpcError {
    /// The `Hello` named a protocol version other than [`PROTOCOL_VERSION`].
    #[error("unsupported protocol version")]
    UnsupportedVersion,
    /// The frame's length prefix is above [`MAX_FRAME_LEN`].
    #[error("frame too large")]
    FrameTooLarge,
    /// The frame is not a well-formed message (a zero length, bad JSON, wrong or extra fields).
    #[error("malformed frame")]
    Malformed,
    /// A well-formed object whose `type` is not one of [`KNOWN_REQUESTS`].
    #[error("unknown command")]
    UnknownCommand,
    /// The connecting process's UID is not the allowed one.
    #[error("peer rejected")]
    PeerRejected,
    /// A message valid on its own but not in this session state (`Ping` before `Hello`, `Hello` twice).
    #[error("message out of order")]
    OutOfOrder,
}

impl IpcError {
    /// Every variant, for tests and property strategies.
    pub const ALL: [IpcError; 6] = [
        IpcError::UnsupportedVersion,
        IpcError::FrameTooLarge,
        IpcError::Malformed,
        IpcError::UnknownCommand,
        IpcError::PeerRejected,
        IpcError::OutOfOrder,
    ];
}
