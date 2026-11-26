//! The fixed texts of the menu: exit reasons, notices and uptime.
//!
//! Every text here comes from a closed table keyed by a typed value; no text from a Helper event
//! reaches the menu.

use std::time::{Duration, Instant};

use crate::ipc::ExitReason;
use crate::profile::ProfileId;

/// The status-line text of an exit reason, by variant only (closed table): `AuthFailed` →
/// `authentication failed`; `CertUntrusted` → `server certificate not trusted`; `CertMismatch` →
/// `server fingerprint mismatch`; `CookieRejected` → `session cookie rejected`; `Exited` →
/// `openconnect exited`. The pin a reason carries is never part of the text.
#[must_use]
pub const fn reason_text(reason: &ExitReason) -> &'static str {
    match reason {
        ExitReason::AuthFailed => "authentication failed",
        ExitReason::CertUntrusted { .. } => "server certificate not trusted",
        ExitReason::CertMismatch { .. } => "server fingerprint mismatch",
        ExitReason::CookieRejected => "session cookie rejected",
        ExitReason::Exited { .. } => "openconnect exited",
    }
}

/// What a user Connect ended with, shown in the status line while no Tunnel runs (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The Keychain holds no password for this Profile.
    NoSavedPassword(ProfileId),
    /// The Keychain answered `Locked`.
    KeychainLocked,
    /// The Keychain answered `AccessDenied`.
    KeychainDenied,
    /// The Keychain answered `Other`, `InvalidInput` or `InvalidCookie`.
    KeychainError,
    /// The Helper refused with `OpenconnectUnavailable`.
    OpenconnectUnavailable,
    /// The Helper refused with `SpawnFailed`.
    SpawnFailed,
    /// The fingerprint probe read no pin (task 013).
    FingerprintUnavailable,
    /// The pin could not be stored (task 013).
    PinNotSaved,
    /// The Helper refused with `Busy`: a fingerprint probe runs (task 013).
    HelperBusy,
}

impl Notice {
    /// The status-line text; `name` is the Profile name of `NoSavedPassword`'s id.
    #[must_use]
    pub fn text(self, name: &str) -> String {
        match self {
            Self::NoSavedPassword(_) => format!("No saved password for {name}"),
            Self::KeychainLocked => "Keychain locked".to_owned(),
            Self::KeychainDenied => "Keychain access denied".to_owned(),
            Self::KeychainError => "Keychain error".to_owned(),
            Self::OpenconnectUnavailable => "Error: openconnect unavailable".to_owned(),
            Self::SpawnFailed => "Error: openconnect could not start".to_owned(),
            Self::FingerprintUnavailable => {
                "Error: could not read the server fingerprint".to_owned()
            }
            Self::PinNotSaved => "Error: the server fingerprint could not be saved".to_owned(),
            Self::HelperBusy => "Error: the Helper is busy, try again".to_owned(),
        }
    }

    /// `true` for the notices whose text starts with `Error:` (shown with the error icon).
    #[must_use]
    pub const fn is_error(self) -> bool {
        matches!(
            self,
            Self::OpenconnectUnavailable
                | Self::SpawnFailed
                | Self::FingerprintUnavailable
                | Self::PinNotSaved
                | Self::HelperBusy
        )
    }
}

/// `up Xm` below one hour, `up Xh Ym` from one hour (whole minutes, rounded down).
#[must_use]
pub fn uptime_text(elapsed: Duration) -> String {
    let minutes = elapsed.as_secs() / 60;
    if minutes < 60 {
        format!("up {minutes}m")
    } else {
        format!("up {}h {}m", minutes / 60, minutes % 60)
    }
}

/// The monotonic instant the Tunnel came up: `now` minus (`wall_now` − `since`) seconds, where
/// `since` is the `Connected` event's Unix time. A `since` in the future counts as `now`; an
/// offset the monotonic clock can't go back gives `now`. Later wall-clock changes don't move it.
#[must_use]
pub fn anchor(now: Instant, wall_now: u64, since: u64) -> Instant {
    now.checked_sub(Duration::from_secs(wall_now.saturating_sub(since)))
        .unwrap_or(now)
}
