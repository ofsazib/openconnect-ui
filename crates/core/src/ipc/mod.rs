//! The Agent ⇄ Helper protocol.
//!
//! Wire format: each frame is a 4-byte big-endian length (`1..=`[`frame::MAX_FRAME_LEN`]) followed
//! by one JSON object, internally tagged by `type` (in a request, `type` is the first key), with
//! unknown fields refused. A connection opens with [`Request::Hello`] carrying
//! [`PROTOCOL_VERSION`]; the commands after it are `Ping`, `Connect`, `Disconnect`, `Status`,
//! `Subscribe`, `ProbeFingerprint` (task 013), `Suspend` and `Kick` (task 014), `ProvideOtp` (task 018) and `KillSwitchOff` (task 032) (closed list, [`KNOWN_REQUESTS`]). `Subscribe` turns the connection into a one-way
//! stream of [`Reply::StateChanged`] events, the current state first, and of
//! [`Reply::CookieIssued`] events (task 008), of [`Reply::OtpRequested`] events (task 018) and of [`Reply::KillSwitchChanged`] events (task 032); at most [`MAX_SUBSCRIBERS`]
//! at once, and one more than [`SUBSCRIBER_QUEUE`] events behind is sent `Error { Lagged }`. A protocol refusal is a [`Reply::Error`] holding an
//! [`IpcError`] code, after which the Helper closes the connection; a Tunnel refusal is a
//! [`Reply::Refused`] holding a [`TunnelError`], and the connection stays open.
//!
//! Transport (task 030.01, ADR 0012): each frame travels as an XPC dictionary `{data: <frame>}`
//! ([`envelope`]) on the Helper's Mach service [`MACH_SERVICE_NAME`], checked per message by
//! [`link::gate`]; a dev build's Helper also serves the same frames on its Unix socket until
//! task 030.02.
//!
//! The protocol logic is sans-IO ([`session`]): the Helper and the Agent drive the same state
//! machines over either transport.

pub mod envelope;
pub mod frame;
pub mod link;
pub mod message;
pub mod otp;
pub mod peer;
pub mod secret;
pub mod session;
pub mod socket_path;
#[cfg(test)]
pub(crate) mod test_fixtures;
pub mod tunnel;
pub mod wire;

pub use envelope::{
    DATA_KEY, DataView, EnvelopeRefusal, EnvelopeView, MAX_ENVELOPE_LEN, open_envelope, split_frame,
};
pub use frame::{FrameLen, HEADER_LEN, MAX_FRAME_LEN, encode, encode_zeroizing};
pub use link::{
    FrameTransport, GateAction, GateRefusal, Inbound, LinkClosed, LinkEvent, XpcErrorKind, gate,
};
pub use message::{KNOWN_REQUESTS, Reply, Request, Version, decode_reply, decode_request};
pub use otp::{OtpCode, OtpLabel, OtpRule};
pub use peer::{
    ALLOWED_IDENTIFIERS, BUILD_SIGNATURE_POLICY, MACH_SERVICE_NAME, MAX_MACH_SERVICE_NAME,
    MachServiceName, MachServiceNameError, PeerPolicy, SIGNATURE_CHECK_PERMITS,
    SIGNATURE_CHECK_TIMEOUT, SignatureFailure, SignaturePolicy, TeamId, TeamIdError,
    classify_check_status, cli_requirement, requirement,
};
pub use secret::{Secret, WirePassword};
pub use session::{ClientSession, ClientStep, ServerSession, SessionFailure, Step, TunnelCommand};
pub use socket_path::{MAX_SOCKET_PATH_BYTES, SocketPath, SocketPathError};
pub use tunnel::{
    ExitKind, ExitReason, ProbeFailure, SuspendHow, Teardown, TunnelError, TunnelState,
    UnavailableReason,
};
pub use wire::{InvalidProfile, ProfileWire};

use serde::{Deserialize, Serialize};

/// The protocol version this build speaks; a `Hello` with any other version is refused.
pub const PROTOCOL_VERSION: u32 = 2;

/// How many `Subscribe` streams the Helper serves at once; one more gets
/// [`IpcError::TooManySubscribers`].
pub const MAX_SUBSCRIBERS: usize = 4;

/// How many events the Helper queues per subscriber; a subscriber further behind gets
/// [`IpcError::Lagged`].
pub const SUBSCRIBER_QUEUE: usize = 64;

/// A typed protocol refusal sent as [`Reply::Error`] (the connection then closes). Every variant
/// is a bare code: no variant carries text or data from the peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, thiserror::Error)]
#[non_exhaustive]
pub enum IpcError {
    /// The `Hello` named a protocol version other than [`PROTOCOL_VERSION`].
    #[error("unsupported protocol version")]
    UnsupportedVersion,
    /// The frame's length prefix is above [`MAX_FRAME_LEN`].
    #[error("frame too large")]
    FrameTooLarge,
    /// The frame is not a well-formed message (a zero length, bad JSON, wrong, extra or duplicate
    /// fields, `type` not the first key, a field value 001's rules or the password rule refuse).
    #[error("malformed frame")]
    Malformed,
    /// A well-formed object whose first key `type` names no command in [`KNOWN_REQUESTS`].
    #[error("unknown command")]
    UnknownCommand,
    /// The connecting process's UID is not the allowed one, or (team-id build) its code signature
    /// failed the check.
    #[error("peer rejected")]
    PeerRejected,
    /// A message valid on its own but not in this session state (a command before `Hello`, `Hello`
    /// twice).
    #[error("message out of order")]
    OutOfOrder,
    /// A `Subscribe` while [`MAX_SUBSCRIBERS`] streams are open.
    #[error("too many subscribers")]
    TooManySubscribers,
    /// The subscriber fell more than [`SUBSCRIBER_QUEUE`] events behind.
    #[error("subscriber lagged")]
    Lagged,
}

impl IpcError {
    /// Every variant, for tests and property strategies.
    pub const ALL: [IpcError; 8] = [
        IpcError::UnsupportedVersion,
        IpcError::FrameTooLarge,
        IpcError::Malformed,
        IpcError::UnknownCommand,
        IpcError::PeerRejected,
        IpcError::OutOfOrder,
        IpcError::TooManySubscribers,
        IpcError::Lagged,
    ];
}
