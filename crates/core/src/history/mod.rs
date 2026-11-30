//! The connection history (task 027): the session record, its file codec (`history.jsonl`), its
//! texts and the session tracker.
//!
//! A [`SessionRecord`] has exactly six fields — `profile_id`, `started_at`, `ended_at`,
//! `bytes_in`, `bytes_out`, `end` — whose types ([`ProfileId`], `u64`, [`EndKind`]) hold no free
//! text, so a record carries no IP, server, username or SSID; on read, `deny_unknown_fields` on
//! the record and on [`EndKind`] refuses a line with any other field. [`EndKind`] (closed):
//! `Disconnected`, `Dropped`, `Reconnected`, `GaveUp { reason }`, `Suspended`, `AgentQuit`;
//! [`GiveUpKind`] is the file's own closed copy of the Reconnect policy's [`GiveUpReason`], mapped
//! both ways by exhaustive `match`es.
//!
//! The file codec is [`codec`], the table's texts [`text`], the session state machine
//! [`tracker`].

pub mod codec;
pub mod text;
pub mod tracker;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tracker_tests;

use serde::{Deserialize, Serialize};

use crate::profile::ProfileId;
use crate::reconnect::GiveUpReason;

pub use codec::{
    Decoded, HISTORY_FILE_NAME, HISTORY_TEMP_FILE_NAME, HistoryError, MAX_AGE_SECS, MAX_FILE_BYTES,
    MAX_LINE_BYTES, MAX_RECORDS, decode, encode, newest_first, prune,
};
pub use tracker::{ReadRequest, ReadToken, TeardownCause, Tracker, TrackerEffect, UserStep};

/// One past session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRecord {
    /// The Profile it ran for.
    pub profile_id: ProfileId,
    /// When it connected, in seconds since the Unix epoch.
    pub started_at: u64,
    /// When it ended, in seconds since the Unix epoch (`started_at` plus its duration on the
    /// monotonic clock).
    pub ended_at: u64,
    /// Bytes received.
    pub bytes_in: u64,
    /// Bytes sent.
    pub bytes_out: u64,
    /// How it ended.
    pub end: EndKind,
}

/// How a session ended (closed list). Written as `{"kind":"<name>"}`, plus `"reason"` for
/// `GaveUp`; read through a struct with `deny_unknown_fields` (serde's internally tagged unit
/// variants would let an extra field through), which also refuses a `reason` on any other kind
/// and a `GaveUp` without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", try_from = "EndRepr")]
pub enum EndKind {
    /// The user disconnected it (or a Disconnect ended it).
    Disconnected,
    /// It dropped and was not reconnected by the Reconnect policy.
    Dropped,
    /// It dropped and the Reconnect policy reconnected the same Profile.
    Reconnected,
    /// It dropped and the Reconnect policy gave up.
    GaveUp {
        /// Why.
        reason: GiveUpKind,
    },
    /// It ended for sleep.
    Suspended,
    /// It was open when the Agent quit.
    AgentQuit,
}

/// [`EndKind`]'s names (closed list), as read.
#[derive(Deserialize)]
enum EndTag {
    Disconnected,
    Dropped,
    Reconnected,
    GaveUp,
    Suspended,
    AgentQuit,
}

/// [`EndKind`] as read: exactly `kind` and, for `GaveUp` only, `reason`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EndRepr {
    kind: EndTag,
    #[serde(default, deserialize_with = "some_reason")]
    reason: Option<GiveUpKind>,
}

/// A present `reason` must be a [`GiveUpKind`] (`null` is refused).
fn some_reason<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<GiveUpKind>, D::Error> {
    GiveUpKind::deserialize(d).map(Some)
}

impl TryFrom<EndRepr> for EndKind {
    type Error = &'static str;

    fn try_from(r: EndRepr) -> Result<Self, Self::Error> {
        match (r.kind, r.reason) {
            (EndTag::GaveUp, Some(reason)) => Ok(Self::GaveUp { reason }),
            (EndTag::GaveUp, None) => Err("GaveUp needs a reason"),
            (_, Some(_)) => Err("only GaveUp has a reason"),
            (EndTag::Disconnected, None) => Ok(Self::Disconnected),
            (EndTag::Dropped, None) => Ok(Self::Dropped),
            (EndTag::Reconnected, None) => Ok(Self::Reconnected),
            (EndTag::Suspended, None) => Ok(Self::Suspended),
            (EndTag::AgentQuit, None) => Ok(Self::AgentQuit),
        }
    }
}

impl EndKind {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Dropped => "dropped",
            Self::Reconnected => "reconnected",
            Self::GaveUp { .. } => "gave_up",
            Self::Suspended => "suspended",
            Self::AgentQuit => "agent_quit",
        }
    }
}

/// Why the Reconnect policy gave up, as the history file writes it (closed list; the same names
/// as [`GiveUpReason`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GiveUpKind {
    /// Too many attempts failed.
    TooManyFailures,
    /// The time budget passed.
    BudgetExceeded,
    /// The gateway rejected the credentials.
    AuthFailed,
    /// The server certificate was not trusted.
    CertUntrusted,
    /// No pinned Server fingerprint matched.
    CertMismatch,
    /// No stored password.
    NoPassword,
    /// The Keychain was locked.
    KeychainLocked,
    /// Keychain access was denied.
    KeychainDenied,
    /// No stored Server fingerprint.
    NoFingerprint,
    /// A code was needed.
    OtpNeeded,
    /// A browser sign-in was needed.
    SignInNeeded,
}

impl From<GiveUpReason> for GiveUpKind {
    fn from(r: GiveUpReason) -> Self {
        match r {
            GiveUpReason::TooManyFailures => Self::TooManyFailures,
            GiveUpReason::BudgetExceeded => Self::BudgetExceeded,
            GiveUpReason::AuthFailed => Self::AuthFailed,
            GiveUpReason::CertUntrusted => Self::CertUntrusted,
            GiveUpReason::CertMismatch => Self::CertMismatch,
            GiveUpReason::NoPassword => Self::NoPassword,
            GiveUpReason::KeychainLocked => Self::KeychainLocked,
            GiveUpReason::KeychainDenied => Self::KeychainDenied,
            GiveUpReason::NoFingerprint => Self::NoFingerprint,
            GiveUpReason::OtpNeeded => Self::OtpNeeded,
            GiveUpReason::SignInNeeded => Self::SignInNeeded,
        }
    }
}

impl GiveUpKind {
    /// The policy reason it was written from.
    #[must_use]
    pub const fn reason(self) -> GiveUpReason {
        match self {
            Self::TooManyFailures => GiveUpReason::TooManyFailures,
            Self::BudgetExceeded => GiveUpReason::BudgetExceeded,
            Self::AuthFailed => GiveUpReason::AuthFailed,
            Self::CertUntrusted => GiveUpReason::CertUntrusted,
            Self::CertMismatch => GiveUpReason::CertMismatch,
            Self::NoPassword => GiveUpReason::NoPassword,
            Self::KeychainLocked => GiveUpReason::KeychainLocked,
            Self::KeychainDenied => GiveUpReason::KeychainDenied,
            Self::NoFingerprint => GiveUpReason::NoFingerprint,
            Self::OtpNeeded => GiveUpReason::OtpNeeded,
            Self::SignInNeeded => GiveUpReason::SignInNeeded,
        }
    }
}

/// The port to the Mac's time zone: the offset from UTC, in seconds, at Unix time `unix`.
pub trait LocalZone: Send + Sync {
    /// The offset at `unix`.
    fn offset_secs(&self, unix: u64) -> i32;
}

/// UTC (offset 0).
#[derive(Debug, Clone, Copy, Default)]
pub struct Utc;

impl LocalZone for Utc {
    fn offset_secs(&self, _unix: u64) -> i32 {
        0
    }
}
