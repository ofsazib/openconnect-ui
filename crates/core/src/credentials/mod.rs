//! The Keychain port: where a Profile's VPN password is stored.
//!
//! [`CredentialStore`] is the trait the Agent's macOS adapter (`agent::KeychainStore`) and the
//! in-memory fake ([`MemoryCredentialStore`]) implement. One item per Profile and username:
//! service [`KEYCHAIN_SERVICE`], account [`AccountName`] (`<profile id>:<username>`), label
//! [`item_label`], data = the [`Password`] bytes. Errors are the closed [`CredentialError`] set;
//! no variant can hold text.

mod account;
mod memory;
mod password;

pub use account::{AccountName, belongs_to, profile_prefix};
pub use memory::MemoryCredentialStore;
pub use password::{MAX_PASSWORD_BYTES, Password, PasswordRule};

use crate::profile::{ProfileId, Username};

/// The Keychain service of every item: the bundle id.
pub const KEYCHAIN_SERVICE: &str = crate::BUNDLE_ID;

/// The Keychain item label for Profile `id`: `OpenConnect UI — <id>` (no username, no server).
#[must_use]
pub fn item_label(id: ProfileId) -> String {
    format!("OpenConnect UI — {id}")
}

/// Where Profile passwords are stored.
///
/// A real store can block and can show a macOS prompt: callers run it on a worker thread, never
/// the UI thread.
pub trait CredentialStore: Send + Sync {
    /// The password stored for `id` and `username`.
    ///
    /// # Errors
    ///
    /// `NotFound` when no item exists; `InvalidInput` when the stored bytes fail the password
    /// rule; otherwise the store's error.
    fn get(&self, id: ProfileId, username: &Username) -> Result<Password, CredentialError>;

    /// Stores `password` for `id` and `username`, replacing an existing item (one item, not two).
    ///
    /// # Errors
    ///
    /// `NotFound` only when other writers removed the item during each of the bounded attempts the
    /// store makes (the item may then be absent). Otherwise the store's error.
    fn set(
        &self,
        id: ProfileId,
        username: &Username,
        password: &Password,
    ) -> Result<(), CredentialError>;

    /// Removes the item of `id` and `username`.
    ///
    /// # Errors
    ///
    /// `NotFound` when no item exists; otherwise the store's error.
    fn delete(&self, id: ProfileId, username: &Username) -> Result<(), CredentialError>;

    /// Removes every item whose account starts with `<id>:` (see [`belongs_to`]) and returns how
    /// many were removed (`0` when none).
    ///
    /// # Errors
    ///
    /// The store's error.
    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError>;
}

/// A credential-store error (closed set). No variant holds a password, username, account name,
/// label, server or OS message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CredentialError {
    /// No item for that Profile and username.
    #[error("credential not found")]
    NotFound,
    /// The OS answered `errSecInteractionNotAllowed` (it needed a prompt and could not show one). A
    /// locked keychain file usually answers `errSecAuthFailed` instead, reported as
    /// [`CredentialError::AccessDenied`] (task 004 §8 Known limit 4).
    #[error("keychain is locked")]
    Locked,
    /// The user cancelled or denied a Keychain prompt, or the keychain is locked and no prompt was
    /// possible (`errSecUserCanceled`, `errSecAuthFailed`; the status can't tell these apart).
    #[error("keychain access denied")]
    AccessDenied,
    /// The password (given or stored) breaks the password rule.
    #[error("invalid password: {0}")]
    InvalidInput(PasswordRule),
    /// Any other OS status code.
    #[error("keychain error {0}")]
    Other(i32),
}

/// The Security framework status codes [`map_status`] names (Apple's `SecBase.h` and
/// `MacErrors.h` values).
pub mod status {
    /// `errSecItemNotFound`.
    pub const ITEM_NOT_FOUND: i32 = -25300;
    /// `errSecInteractionNotAllowed`.
    pub const INTERACTION_NOT_ALLOWED: i32 = -25308;
    /// `errSecUserCanceled` / `userCanceledErr`.
    pub const USER_CANCELED: i32 = -128;
    /// `errSecAuthFailed`.
    pub const AUTH_FAILED: i32 = -25293;
    /// `errSecDuplicateItem` (handled inside the adapter's `set`).
    pub const DUPLICATE_ITEM: i32 = -25299;
    /// `errSecInvalidRecord`: the record was removed while the call ran (an overlapping delete).
    pub const INVALID_RECORD: i32 = -67701;
}

/// Maps an OS status code to a [`CredentialError`], by this closed table: `ITEM_NOT_FOUND` and
/// `INVALID_RECORD` → `NotFound`; `INTERACTION_NOT_ALLOWED` → `Locked`; `USER_CANCELED` and `AUTH_FAILED` →
/// `AccessDenied`; every other code → `Other(code)`.
#[must_use]
pub const fn map_status(code: i32) -> CredentialError {
    match code {
        status::ITEM_NOT_FOUND | status::INVALID_RECORD => CredentialError::NotFound,
        status::INTERACTION_NOT_ALLOWED => CredentialError::Locked,
        status::USER_CANCELED | status::AUTH_FAILED => CredentialError::AccessDenied,
        _ => CredentialError::Other(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_status_closed_table() {
        const TEST_ONLY: i32 = -4242;
        assert_eq!(map_status(-25300), CredentialError::NotFound);
        assert_eq!(map_status(-67701), CredentialError::NotFound);
        assert_eq!(map_status(-25308), CredentialError::Locked);
        assert_eq!(map_status(-128), CredentialError::AccessDenied);
        assert_eq!(map_status(-25293), CredentialError::AccessDenied);
        for code in [
            -25299,
            -67700,
            -67702,
            -25294,
            -25295,
            -34018,
            -50,
            0,
            1,
            i32::MIN,
            i32::MAX,
            TEST_ONLY,
        ] {
            assert_eq!(map_status(code), CredentialError::Other(code), "{code}");
            assert_eq!(
                map_status(code).to_string(),
                format!("keychain error {code}")
            );
        }
    }

    #[test]
    fn error_display_and_debug_are_fixed() {
        let all = [
            (CredentialError::NotFound, "credential not found"),
            (CredentialError::Locked, "keychain is locked"),
            (CredentialError::AccessDenied, "keychain access denied"),
            (
                CredentialError::InvalidInput(PasswordRule::TooLong),
                "invalid password: longer than 1024 bytes",
            ),
            (CredentialError::Other(-7), "keychain error -7"),
        ];
        for (e, text) in all {
            assert_eq!(e.to_string(), text);
            let dbg = format!("{e:?} {e:#?}");
            for planted in [
                "planted.user@example.test",
                "vpn.example.test",
                "PLANTED-SECRET",
            ] {
                assert!(!dbg.contains(planted) && !text.contains(planted));
            }
        }
        let rules = [
            (PasswordRule::Empty, "empty"),
            (PasswordRule::TooLong, "longer than 1024 bytes"),
            (PasswordRule::LineBreak, "contains CR or LF"),
            (PasswordRule::Nul, "contains NUL"),
            (PasswordRule::InvalidUtf8, "not valid UTF-8"),
        ];
        for (r, text) in rules {
            assert_eq!(r.to_string(), text);
        }
    }

    #[test]
    fn service_and_label() {
        assert_eq!(KEYCHAIN_SERVICE, "dev.ofsazib.openconnect-ui");
        let id = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap();
        let label = item_label(id);
        assert_eq!(
            label,
            "OpenConnect UI — aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1"
        );
        assert!(!label.contains(':'));
    }
}
