//! The OS-neutral side of one XPC connection (task 030.01, ADR 0012): the events a connection
//! hands to its tokio task, the transport trait both binaries send through, and [`gate`], the
//! per-message check the Helper runs on its dispatch queue before a frame is handed on.
//!
//! No XPC type appears here: the platform code turns each received object into an [`Inbound`]
//! (the sender's euid from the message's own audit token, and an [`EnvelopeView`]) and each
//! error object into an [`XpcErrorKind`].

use secrecy::zeroize::Zeroizing;

use super::PeerPolicy;
use super::envelope::{EnvelopeRefusal, EnvelopeView, open_envelope};

/// What a connection's handler hands to its tokio task (closed list).
pub enum LinkEvent {
    /// One whole frame (length prefix + JSON body), in a buffer zeroized on drop.
    Frame(Zeroizing<Vec<u8>>),
    /// libxpc's `XPC_ERROR_CONNECTION_INTERRUPTED`: the other side went away; a new connection
    /// may reach it again.
    Interrupted,
    /// libxpc's `XPC_ERROR_CONNECTION_INVALID`: the connection is over (cancelled, or the
    /// service name is not available).
    Invalid,
    /// libxpc's `XPC_ERROR_PEER_CODE_SIGNING_REQUIREMENT`: the peer failed the code-signing
    /// requirement set on the connection.
    PeerRejected,
}

impl std::fmt::Debug for LinkEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Frame(_) => f.write_str("Frame(..)"),
            Self::Interrupted => f.write_str("Interrupted"),
            Self::Invalid => f.write_str("Invalid"),
            Self::PeerRejected => f.write_str("PeerRejected"),
        }
    }
}

/// The connection is cancelled or gone; nothing was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the connection is closed")]
pub struct LinkClosed;

/// The send side of one connection. `send` never blocks: libxpc queues the message.
pub trait FrameTransport: Send + Sync + 'static {
    /// Sends one whole frame (as [`encode`](super::encode) writes it) as one envelope.
    ///
    /// # Errors
    /// [`LinkClosed`] when the connection was cancelled.
    fn send(&self, frame: &[u8]) -> Result<(), LinkClosed>;

    /// Cancels the connection; later sends fail with [`LinkClosed`]. Idempotent.
    fn cancel(&self);
}

/// The kind of an XPC error object (closed list; named for the event, no XPC type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XpcErrorKind {
    /// `XPC_ERROR_CONNECTION_INTERRUPTED`.
    Interrupted,
    /// `XPC_ERROR_CONNECTION_INVALID`.
    Invalid,
    /// `XPC_ERROR_PEER_CODE_SIGNING_REQUIREMENT`.
    PeerRequirement,
    /// Any other object of error type, or an object of a type the handler does not name.
    Other,
}

impl XpcErrorKind {
    /// The kind as logged.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Interrupted => "interrupted",
            Self::Invalid => "invalid",
            Self::PeerRequirement => "peer_requirement",
            Self::Other => "other",
        }
    }
}

/// One event of a peer connection, as the platform code read it.
#[derive(Debug, Clone, Copy)]
pub enum Inbound<'a> {
    /// A message: its sender's effective uid (from the message's own audit token) and its shape.
    Message {
        /// The sender's euid.
        sender_euid: u32,
        /// The received object's shape.
        envelope: EnvelopeView<'a>,
    },
    /// An object that is neither a dictionary nor an error (libxpc's send call can't produce
    /// one; it has no audit token to read).
    NotDictionary,
    /// An error object.
    Error(XpcErrorKind),
}

/// Why [`gate`] refused an event (closed list). No variant carries frame bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateRefusal {
    /// The sender's euid is not the allowed uid.
    PeerUid {
        /// The sender's euid.
        euid: u32,
    },
    /// The object is not a valid envelope.
    Envelope(EnvelopeRefusal),
    /// libxpc refused the peer's code signature.
    PeerRequirement,
    /// An error object the code does not name.
    UnknownError,
}

impl GateRefusal {
    /// The `check` field of the `peer_rejected` / `envelope_refused` log line.
    #[must_use]
    pub const fn check(self) -> &'static str {
        match self {
            Self::PeerUid { .. } => "uid",
            Self::Envelope(_) => "envelope",
            Self::PeerRequirement => "requirement",
            Self::UnknownError => "unknown_error",
        }
    }
}

/// What the handler does with one event (closed list).
pub enum GateAction {
    /// Hand this frame to the connection's task.
    Deliver(Zeroizing<Vec<u8>>),
    /// Drop the event and cancel the connection.
    Refuse(GateRefusal),
    /// The connection ended; drop its task's sender.
    Closed(XpcErrorKind),
}

impl std::fmt::Debug for GateAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Deliver(_) => f.write_str("Deliver(..)"),
            Self::Refuse(r) => write!(f, "Refuse({r:?})"),
            Self::Closed(k) => write!(f, "Closed({k:?})"),
        }
    }
}

/// The per-message check (closed list): a message whose sender's euid is not
/// `policy.allowed_uid` → `Refuse(PeerUid)`; a message that is not a valid envelope →
/// `Refuse(Envelope)`; any other message → `Deliver` with a zeroizing copy of its frame;
/// `NotDictionary` → `Refuse(Envelope(NotDictionary))`;
/// `PeerRequirement` → `Refuse(PeerRequirement)`; `Interrupted` / `Invalid` → `Closed`; `Other`
/// → `Refuse(UnknownError)`. The uid is checked before the shape, and nothing is copied for a
/// refused message.
#[must_use]
pub fn gate(policy: PeerPolicy, inbound: Inbound<'_>) -> GateAction {
    match inbound {
        Inbound::Message {
            sender_euid,
            envelope,
        } => {
            if policy.check(sender_euid).is_err() {
                return GateAction::Refuse(GateRefusal::PeerUid { euid: sender_euid });
            }
            match open_envelope(envelope) {
                Ok(frame) => GateAction::Deliver(Zeroizing::new(frame.to_vec())),
                Err(refusal) => GateAction::Refuse(GateRefusal::Envelope(refusal)),
            }
        }
        Inbound::NotDictionary => {
            GateAction::Refuse(GateRefusal::Envelope(EnvelopeRefusal::NotDictionary))
        }
        Inbound::Error(kind @ (XpcErrorKind::Interrupted | XpcErrorKind::Invalid)) => {
            GateAction::Closed(kind)
        }
        Inbound::Error(XpcErrorKind::PeerRequirement) => {
            GateAction::Refuse(GateRefusal::PeerRequirement)
        }
        Inbound::Error(XpcErrorKind::Other) => GateAction::Refuse(GateRefusal::UnknownError),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic, reason = "test code: a failed match is a failed test")]

    use super::*;
    use crate::ipc::envelope::DataView;

    fn ok_envelope(bytes: &[u8]) -> EnvelopeView<'_> {
        EnvelopeView::Dictionary {
            keys: 1,
            data: DataView::Bytes(bytes),
        }
    }

    /// T3: the allowed uid delivers; every other uid is refused, both sides of it, 0 and
    /// `u32::MAX`; nothing is copied on refusal.
    #[test]
    fn gate_uid_table() {
        let allowed = 501;
        let policy = PeerPolicy {
            allowed_uid: allowed,
        };
        let frame = b"\0\0\0\x02{}";
        match gate(
            policy,
            Inbound::Message {
                sender_euid: allowed,
                envelope: ok_envelope(frame),
            },
        ) {
            GateAction::Deliver(bytes) => assert_eq!(&bytes[..], frame),
            other => panic!("{other:?}"),
        }
        for euid in [allowed + 1, allowed - 1, 0, u32::MAX] {
            match gate(
                policy,
                Inbound::Message {
                    sender_euid: euid,
                    envelope: ok_envelope(frame),
                },
            ) {
                GateAction::Refuse(GateRefusal::PeerUid { euid: got }) => assert_eq!(got, euid),
                other => panic!("{euid}: {other:?}"),
            }
        }
        // The uid is checked before the shape: a bad shape from another uid is a uid refusal.
        assert!(matches!(
            gate(
                policy,
                Inbound::Message {
                    sender_euid: 0,
                    envelope: EnvelopeView::NotDictionary
                }
            ),
            GateAction::Refuse(GateRefusal::PeerUid { euid: 0 })
        ));
        assert!(matches!(
            gate(policy, Inbound::NotDictionary),
            GateAction::Refuse(GateRefusal::Envelope(EnvelopeRefusal::NotDictionary))
        ));
        assert!(matches!(
            gate(
                policy,
                Inbound::Message {
                    sender_euid: allowed,
                    envelope: EnvelopeView::NotDictionary
                }
            ),
            GateAction::Refuse(GateRefusal::Envelope(EnvelopeRefusal::NotDictionary))
        ));
    }

    /// T7: each error kind's action; `Other` (an object the code does not name) refuses.
    #[test]
    fn unknown_error_kind_refuses() {
        let policy = PeerPolicy { allowed_uid: 501 };
        let rows = [
            (XpcErrorKind::Interrupted, "Closed(Interrupted)"),
            (XpcErrorKind::Invalid, "Closed(Invalid)"),
            (XpcErrorKind::PeerRequirement, "Refuse(PeerRequirement)"),
            (XpcErrorKind::Other, "Refuse(UnknownError)"),
        ];
        for (kind, want) in rows {
            assert_eq!(format!("{:?}", gate(policy, Inbound::Error(kind))), want);
        }
        let checks = [
            (GateRefusal::PeerUid { euid: 1 }, "uid"),
            (GateRefusal::Envelope(EnvelopeRefusal::Empty), "envelope"),
            (GateRefusal::PeerRequirement, "requirement"),
            (GateRefusal::UnknownError, "unknown_error"),
        ];
        for (refusal, check) in checks {
            assert_eq!(refusal.check(), check);
        }
        let kinds: Vec<&str> = [
            XpcErrorKind::Interrupted,
            XpcErrorKind::Invalid,
            XpcErrorKind::PeerRequirement,
            XpcErrorKind::Other,
        ]
        .iter()
        .map(|k| k.kind())
        .collect();
        assert_eq!(
            kinds,
            ["interrupted", "invalid", "peer_requirement", "other"]
        );
    }

    /// T24 (core part): `Debug` of the events and actions prints no frame bytes.
    #[test]
    fn link_event_debug_hides_frame() {
        let secret = b"PLANTED-SECRET-7f3a".to_vec();
        let event = LinkEvent::Frame(Zeroizing::new(secret.clone()));
        let action = GateAction::Deliver(Zeroizing::new(secret));
        for text in [format!("{event:?}"), format!("{action:?}")] {
            assert!(!text.contains("PLANTED"), "{text}");
            assert!(!text.contains("80"), "{text}");
        }
        assert_eq!(format!("{event:?}"), "Frame(..)");
        assert_eq!(format!("{:?}", LinkEvent::Interrupted), "Interrupted");
        assert_eq!(format!("{:?}", LinkEvent::Invalid), "Invalid");
        assert_eq!(format!("{:?}", LinkEvent::PeerRejected), "PeerRejected");
    }
}
