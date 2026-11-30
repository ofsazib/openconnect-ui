//! The fixed texts of the menu: exit reasons, notices and uptime.
//!
//! Every text here comes from a closed table keyed by a typed value; no text from a Helper event
//! reaches the menu.

use std::time::{Duration, Instant};

use crate::credentials::CredentialError;
use crate::ipc::ExitReason;

/// The Default Profile's mark in its item label (task 022).
pub const DEFAULT_MARK: &str = "★";

/// The status-line text of an exit reason, by variant only (closed table): `AuthFailed` →
/// `authentication failed`; `CertUntrusted` → `server certificate not trusted`; `CertMismatch` →
/// `server fingerprint mismatch`; `CookieRejected` → `session cookie rejected`; `UnexpectedPrompt` →
/// `server asked for more than a code`; `OtpTimeout` → `code timed out` (task 018); `Exited` →
/// `openconnect exited`. The pin a reason carries is never part of the text.
#[must_use]
pub const fn reason_text(reason: &ExitReason) -> &'static str {
    match reason {
        ExitReason::AuthFailed => "authentication failed",
        ExitReason::CertUntrusted { .. } => "server certificate not trusted",
        ExitReason::CertMismatch { .. } => "server fingerprint mismatch",
        ExitReason::CookieRejected => "session cookie rejected",
        ExitReason::UnexpectedPrompt => "server asked for more than a code",
        ExitReason::OtpTimeout => "code timed out",
        ExitReason::Exited { .. } => "openconnect exited",
    }
}

/// The status line while the Helper can't be reached (the `Down` row of the status table).
pub const HELPER_DOWN_TEXT: &str = "Helper not running";

/// The status line while the link is down and no Helper is installed (task 029).
pub const INSTALL_HELPER_TEXT: &str = "Install the Helper to connect";

/// What a user Connect ended with, shown in the status line while no Tunnel runs (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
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
    /// The SSO sign-in process ended with no Session cookie (task 020).
    SignInFailed,
    /// The SSO sign-in ran past its 5-minute deadline (task 020).
    SignInTimedOut,
    /// The Helper refused with `KillSwitchFailed` (task 032).
    KillSwitchFailed,
}

impl Notice {
    /// The status-line text.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::KeychainLocked => "Keychain locked",
            Self::KeychainDenied => "Keychain access denied",
            Self::KeychainError => "Keychain error",
            Self::OpenconnectUnavailable => "Error: openconnect unavailable",
            Self::SpawnFailed => "Error: openconnect could not start",
            Self::FingerprintUnavailable => "Error: could not read the server fingerprint",
            Self::PinNotSaved => "Error: the server fingerprint could not be saved",
            Self::HelperBusy => "Error: the Helper is busy, try again",
            Self::SignInFailed => "Error: sign-in failed",
            Self::SignInTimedOut => "Error: sign-in timed out",
            Self::KillSwitchFailed => "Error: kill switch could not be set up",
        }
    }

    /// The reason part of [`Notice::text`] (closed table; task 015's `Couldn't connect` notice
    /// uses it): `text()` itself for the Keychain kinds, and `text()` without its `Error: `
    /// prefix for the [`Notice::is_error`] kinds.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::KeychainLocked => "Keychain locked",
            Self::KeychainDenied => "Keychain access denied",
            Self::KeychainError => "Keychain error",
            Self::OpenconnectUnavailable => "openconnect unavailable",
            Self::SpawnFailed => "openconnect could not start",
            Self::FingerprintUnavailable => "could not read the server fingerprint",
            Self::PinNotSaved => "the server fingerprint could not be saved",
            Self::HelperBusy => "the Helper is busy, try again",
            Self::SignInFailed => "sign-in failed",
            Self::SignInTimedOut => "sign-in timed out",
            Self::KillSwitchFailed => "kill switch could not be set up",
        }
    }

    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::KeychainLocked => "keychain_locked",
            Self::KeychainDenied => "keychain_denied",
            Self::KeychainError => "keychain_error",
            Self::OpenconnectUnavailable => "openconnect_unavailable",
            Self::SpawnFailed => "spawn_failed",
            Self::FingerprintUnavailable => "fingerprint_unavailable",
            Self::PinNotSaved => "pin_not_saved",
            Self::HelperBusy => "helper_busy",
            Self::SignInFailed => "sign_in_failed",
            Self::SignInTimedOut => "sign_in_timed_out",
            Self::KillSwitchFailed => "kill_switch_failed",
        }
    }

    /// Every variant.
    pub const ALL: [Self; 11] = [
        Self::KeychainLocked,
        Self::KeychainDenied,
        Self::KeychainError,
        Self::OpenconnectUnavailable,
        Self::SpawnFailed,
        Self::FingerprintUnavailable,
        Self::PinNotSaved,
        Self::HelperBusy,
        Self::SignInFailed,
        Self::SignInTimedOut,
        Self::KillSwitchFailed,
    ];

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
                | Self::SignInFailed
                | Self::SignInTimedOut
                | Self::KillSwitchFailed
        )
    }
}

/// The menu note of a password the prompt could not store (task 012; closed table over
/// [`CredentialError`]): `Locked` → `Password not saved: Keychain locked`; `AccessDenied` →
/// `Password not saved: Keychain access denied`; every other error → `Password not saved:
/// Keychain error`.
#[must_use]
pub const fn save_note_text(e: CredentialError) -> &'static str {
    match e {
        CredentialError::Locked => "Password not saved: Keychain locked",
        CredentialError::AccessDenied => "Password not saved: Keychain access denied",
        CredentialError::NotFound
        | CredentialError::InvalidInput(_)
        | CredentialError::InvalidCookie(_)
        | CredentialError::InvalidTotp
        | CredentialError::Other(_) => "Password not saved: Keychain error",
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

/// The status line while the kill switch blocks and the Tunnel is not up (task 032).
pub const KILL_SWITCH_ON: &str = "Kill switch on — internet blocked";

/// The status line while the Helper could not restore the kill switch's rules (task 032).
pub const KILL_SWITCH_DEGRADED: &str = "Kill switch not applied — traffic may leak";

/// The escape item's label (task 032).
pub const TURN_OFF_KILL_SWITCH: &str = "Turn Off Kill Switch";

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 015 T28b: each notice's reason is its status-line text, without the `Error: ` prefix
    /// for the error kinds, so the menu and the notification share one table.
    #[test]
    fn notice_reason_matches_status_text() {
        for n in Notice::ALL {
            if n.is_error() {
                assert_eq!(n.text(), format!("Error: {}", n.reason()), "{n:?}");
            } else {
                assert_eq!(n.text(), n.reason(), "{n:?}");
            }
            assert!(!n.reason().starts_with("Error"), "{n:?}");
        }
        let kinds: std::collections::HashSet<_> = Notice::ALL.iter().map(|n| n.kind()).collect();
        assert_eq!(kinds.len(), Notice::ALL.len());
    }
}
