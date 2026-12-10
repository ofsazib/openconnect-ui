//! The Keychain port: where a Profile's VPN password, Session cookie and TOTP secret are stored.
//!
//! [`CredentialStore`] is the trait the Agent's macOS adapter (`agent::KeychainStore`) and the
//! in-memory fake ([`MemoryCredentialStore`]) implement. Three kinds of item, each with service
//! [`KEYCHAIN_SERVICE`]:
//!
//! - the password: one per Profile and username, account [`AccountName::new`]
//!   (`<profile id>:<username>`), label [`item_label`], data = the [`Password`] bytes;
//! - the Session cookie (task 008): one per Profile, account [`AccountName::session_cookie`]
//!   (`<profile id>:-session-cookie`, which no username can produce: 001 refuses a leading `-`),
//!   label [`cookie_label`], data = the [`SessionCookie`] bytes;
//! - the TOTP secret (task 019): one per Profile, account [`AccountName::totp`]
//!   (`<profile id>:-totp`, which no username can produce either), label [`totp_label`], data =
//!   the [`crate::totp::record`] JSON.
//!
//! Errors are the closed [`CredentialError`] set; no variant can hold text.

mod account;
mod cookie;
mod memory;
mod password;

pub use account::{AccountName, SESSION_COOKIE_ACCOUNT, TOTP_ACCOUNT, belongs_to, profile_prefix};
#[cfg(any(test, feature = "test-counters"))]
pub use cookie::live_cookies;
pub use cookie::{CookieRule, MAX_COOKIE_BYTES, SessionCookie, check_cookie};
pub use memory::MemoryCredentialStore;
pub use password::{MAX_PASSWORD_BYTES, Password, PasswordRule};

use crate::openconnect::AuthInput;
use crate::profile::{ProfileId, Username};
use crate::totp::TotpSecret;

/// The Keychain service of every item: the bundle id.
pub const KEYCHAIN_SERVICE: &str = crate::BUNDLE_ID;

/// The Keychain item label for Profile `id`: `OpenConnect UI — <id>` (no username, no server).
#[must_use]
pub fn item_label(id: ProfileId) -> String {
    format!("OpenConnect UI — {id}")
}

/// The Keychain item label of Profile `id`'s Session cookie: `OpenConnect UI session — <id>`.
#[must_use]
pub fn cookie_label(id: ProfileId) -> String {
    format!("OpenConnect UI session — {id}")
}

/// The Keychain item label of Profile `id`'s TOTP secret: `OpenConnect UI TOTP — <id>`.
#[must_use]
pub fn totp_label(id: ProfileId) -> String {
    format!("OpenConnect UI TOTP — {id}")
}

/// Where Profile passwords, Session cookies and TOTP secrets are stored.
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

    /// Whether a password item exists for `id` and `username`, by this closed table: the item
    /// exists → `Ok(true)` (also when its bytes break the password rule); no item →
    /// `Ok(false)`; every other store error → that error.
    ///
    /// The trait has no default body: every store states its lookup. The Keychain adapter
    /// searches attributes only (no item data is loaded); fakes call [`has_password_by_get`].
    ///
    /// # Errors
    ///
    /// The store's error, other than `NotFound` and `InvalidInput`.
    fn has_password(&self, id: ProfileId, username: &Username) -> Result<bool, CredentialError>;

    /// Removes every item whose account starts with `<id>:` (see [`belongs_to`]) and returns how
    /// many were removed (`0` when none).
    ///
    /// # Errors
    ///
    /// The store's error.
    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError>;

    /// Removes every item of the store's service (each Profile's password, Session cookie and
    /// TOTP secret; task 029.01: the app's uninstall with its box ticked) and returns how many
    /// were removed (`0` when none). The trait has no default body: every store states it.
    ///
    /// # Errors
    ///
    /// The store's error.
    fn delete_all_items(&self) -> Result<usize, CredentialError>;

    /// The Session cookie stored for `id`.
    ///
    /// # Errors
    ///
    /// `NotFound` when no item exists; `InvalidCookie` when the stored bytes fail the cookie
    /// rule; otherwise the store's error.
    fn get_cookie(&self, id: ProfileId) -> Result<SessionCookie, CredentialError>;

    /// Stores `cookie` for `id`, replacing an existing one (one item, not two).
    ///
    /// # Errors
    ///
    /// As [`CredentialStore::set`].
    fn set_cookie(&self, id: ProfileId, cookie: &SessionCookie) -> Result<(), CredentialError>;

    /// Removes the Session cookie of `id`.
    ///
    /// # Errors
    ///
    /// `NotFound` when no item exists; otherwise the store's error.
    fn delete_cookie(&self, id: ProfileId) -> Result<(), CredentialError>;

    /// The TOTP secret stored for `id` (task 019).
    ///
    /// # Errors
    ///
    /// `NotFound` when no item exists; `InvalidTotp` when the stored bytes fail the record rule
    /// ([`crate::totp::record::decode`]); otherwise the store's error.
    fn get_totp(&self, id: ProfileId) -> Result<TotpSecret, CredentialError>;

    /// Stores `secret` for `id`, replacing an existing one (one item, not two).
    ///
    /// # Errors
    ///
    /// As [`CredentialStore::set`].
    fn set_totp(&self, id: ProfileId, secret: &TotpSecret) -> Result<(), CredentialError>;

    /// Removes the TOTP secret of `id`.
    ///
    /// # Errors
    ///
    /// `NotFound` when no item exists; otherwise the store's error.
    fn delete_totp(&self, id: ProfileId) -> Result<(), CredentialError>;

    /// Whether a TOTP item exists for `id`: the item exists → `Ok(true)` (also when its bytes
    /// break the record rule); no item → `Ok(false)`; every other store error → that error. The
    /// Keychain adapter searches attributes only (no item data is loaded).
    ///
    /// # Errors
    ///
    /// The store's error, other than `NotFound` and `InvalidTotp`.
    fn has_totp(&self, id: ProfileId) -> Result<bool, CredentialError>;
}

/// What the next `Connect` of a Profile presents (closed list).
#[derive(Debug, PartialEq, Eq)]
pub enum NextAuth {
    /// The stored Session cookie (`--cookie-on-stdin`).
    Cookie(SessionCookie),
    /// Full authentication with the password (`--passwd-on-stdin`).
    Password,
}

impl NextAuth {
    /// The [`AuthInput`] this choice runs openconnect with.
    #[must_use]
    pub const fn input(&self) -> AuthInput {
        match self {
            Self::Cookie(_) => AuthInput::Cookie,
            Self::Password => AuthInput::Password,
        }
    }
}

/// The Session cookie first, then full authentication (FR-RECON-002), by this closed table:
/// `get_cookie` → `Ok(cookie)` gives [`NextAuth::Cookie`]; every error (`NotFound`,
/// `InvalidCookie`, `Locked`, `AccessDenied`, `InvalidInput`, `Other`) gives
/// [`NextAuth::Password`]. A blocking store call: run it on a worker thread.
pub fn next_auth(id: ProfileId, store: &dyn CredentialStore) -> NextAuth {
    match store.get_cookie(id) {
        Ok(cookie) => NextAuth::Cookie(cookie),
        Err(_) => NextAuth::Password,
    }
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
    /// The stored Session cookie breaks the cookie rule.
    #[error("invalid session cookie: {0}")]
    InvalidCookie(CookieRule),
    /// The stored TOTP record breaks the record rule (task 019).
    #[error("invalid TOTP secret")]
    InvalidTotp,
    /// Any other OS status code.
    #[error("keychain error {0}")]
    Other(i32),
}

/// [`CredentialStore::has_totp`]'s closed table through [`CredentialStore::get_totp`] (loads the
/// secret and drops it, zeroized, at once): for in-memory stores and fakes only.
///
/// # Errors
///
/// The store's error, other than `NotFound` and `InvalidTotp`.
pub fn has_totp_by_get<S: CredentialStore + ?Sized>(
    store: &S,
    id: ProfileId,
) -> Result<bool, CredentialError> {
    match store.get_totp(id) {
        Ok(_) | Err(CredentialError::InvalidTotp) => Ok(true),
        Err(CredentialError::NotFound) => Ok(false),
        Err(e) => Err(e),
    }
}

/// [`CredentialStore::has_password`]'s closed table through [`CredentialStore::get`]: it loads
/// the secret (and drops it, zeroized, at once), so it is for in-memory stores and fakes only.
///
/// # Errors
///
/// The store's error, other than `NotFound` and `InvalidInput`.
pub fn has_password_by_get<S: CredentialStore + ?Sized>(
    store: &S,
    id: ProfileId,
    username: &Username,
) -> Result<bool, CredentialError> {
    match store.get(id, username) {
        Ok(_) | Err(CredentialError::InvalidInput(_)) => Ok(true),
        Err(CredentialError::NotFound) => Ok(false),
        Err(e) => Err(e),
    }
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
    /// `errSecUnimplemented`: what the Linux stub store returns for every call (task 051).
    pub const UNIMPLEMENTED: i32 = -4;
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
    use secrecy::SecretString;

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
            (
                CredentialError::InvalidCookie(CookieRule::ForbiddenByte),
                "invalid session cookie: contains a byte outside the cookie set",
            ),
            (CredentialError::InvalidTotp, "invalid TOTP secret"),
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
        assert_eq!(
            cookie_label(id),
            "OpenConnect UI session — aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1"
        );
        assert_eq!(
            totp_label(id),
            "OpenConnect UI TOTP — aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1"
        );
    }

    /// A store whose `get_cookie` answers with a chosen result (T10).
    struct CookieAnswer(Result<&'static str, CredentialError>);

    impl CredentialStore for CookieAnswer {
        fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
            has_password_by_get(self, i, u)
        }
        fn get(&self, _: ProfileId, _: &Username) -> Result<Password, CredentialError> {
            Err(CredentialError::NotFound)
        }
        fn set(&self, _: ProfileId, _: &Username, _: &Password) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete(&self, _: ProfileId, _: &Username) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete_all_for_profile(&self, _: ProfileId) -> Result<usize, CredentialError> {
            Ok(0)
        }
        fn delete_all_items(&self) -> Result<usize, CredentialError> {
            Ok(0)
        }
        fn get_cookie(&self, _: ProfileId) -> Result<SessionCookie, CredentialError> {
            self.0
                .map(|v| SessionCookie::from_bytes(v.as_bytes()).unwrap())
        }
        fn set_cookie(&self, _: ProfileId, _: &SessionCookie) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete_cookie(&self, _: ProfileId) -> Result<(), CredentialError> {
            Ok(())
        }
        fn get_totp(&self, _: ProfileId) -> Result<TotpSecret, CredentialError> {
            Err(CredentialError::NotFound)
        }
        fn set_totp(&self, _: ProfileId, _: &TotpSecret) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete_totp(&self, _: ProfileId) -> Result<(), CredentialError> {
            Ok(())
        }
        fn has_totp(&self, i: ProfileId) -> Result<bool, CredentialError> {
            has_totp_by_get(self, i)
        }
    }

    /// T10: the `next_auth` closed table.
    #[test]
    fn next_auth_table() {
        let id = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap();
        let got = next_auth(id, &CookieAnswer(Ok("ck-1")));
        assert_eq!(
            got,
            NextAuth::Cookie(SessionCookie::from_bytes(b"ck-1").unwrap())
        );
        assert_eq!(got.input(), AuthInput::Cookie);
        for e in [
            CredentialError::NotFound,
            CredentialError::InvalidCookie(CookieRule::EdgeSpace),
            CredentialError::InvalidInput(PasswordRule::Empty),
            CredentialError::InvalidTotp,
            CredentialError::Locked,
            CredentialError::AccessDenied,
            CredentialError::Other(-1),
        ] {
            let got = next_auth(id, &CookieAnswer(Err(e)));
            assert_eq!(got, NextAuth::Password, "{e:?}");
            assert_eq!(got.input(), AuthInput::Password);
        }
        let store = MemoryCredentialStore::new();
        assert_eq!(next_auth(id, &store), NextAuth::Password);
        let c = SessionCookie::from_bytes(b"stored").unwrap();
        store.set_cookie(id, &c).unwrap();
        assert_eq!(next_auth(id, &store), NextAuth::Cookie(c));
    }

    /// A store whose `get` answers with a chosen result (task 011 T39).
    struct GetAnswer(Result<(), CredentialError>);

    impl CredentialStore for GetAnswer {
        fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
            has_password_by_get(self, i, u)
        }
        fn get(&self, _: ProfileId, _: &Username) -> Result<Password, CredentialError> {
            self.0
                .map(|()| Password::parse(SecretString::from("PLANTED-t39".to_owned())).unwrap())
        }
        fn set(&self, _: ProfileId, _: &Username, _: &Password) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete(&self, _: ProfileId, _: &Username) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete_all_for_profile(&self, _: ProfileId) -> Result<usize, CredentialError> {
            Ok(0)
        }
        fn delete_all_items(&self) -> Result<usize, CredentialError> {
            Ok(0)
        }
        fn get_cookie(&self, _: ProfileId) -> Result<SessionCookie, CredentialError> {
            Err(CredentialError::NotFound)
        }
        fn set_cookie(&self, _: ProfileId, _: &SessionCookie) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete_cookie(&self, _: ProfileId) -> Result<(), CredentialError> {
            Ok(())
        }
        fn get_totp(&self, _: ProfileId) -> Result<TotpSecret, CredentialError> {
            Err(CredentialError::NotFound)
        }
        fn set_totp(&self, _: ProfileId, _: &TotpSecret) -> Result<(), CredentialError> {
            Ok(())
        }
        fn delete_totp(&self, _: ProfileId) -> Result<(), CredentialError> {
            Ok(())
        }
        fn has_totp(&self, i: ProfileId) -> Result<bool, CredentialError> {
            has_totp_by_get(self, i)
        }
    }

    /// Task 011 T39: `has_password_by_get`'s closed table (the fakes' `has_password`).
    #[test]
    fn has_password_default_table() {
        let id = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap();
        let u = Username::try_from("u").unwrap();
        let ask = |r| GetAnswer(r).has_password(id, &u);
        assert_eq!(ask(Ok(())), Ok(true));
        assert_eq!(ask(Err(CredentialError::NotFound)), Ok(false));
        assert_eq!(
            ask(Err(CredentialError::InvalidInput(PasswordRule::LineBreak))),
            Ok(true)
        );
        for e in [
            CredentialError::Locked,
            CredentialError::AccessDenied,
            CredentialError::Other(-1),
            CredentialError::InvalidCookie(CookieRule::EdgeSpace),
        ] {
            assert_eq!(ask(Err(e)), Err(e), "{e:?}");
        }
        let store = MemoryCredentialStore::new();
        assert_eq!(store.has_password(id, &u), Ok(false));
        store
            .set(
                id,
                &u,
                &Password::parse(SecretString::from("p".to_owned())).unwrap(),
            )
            .unwrap();
        assert_eq!(store.has_password(id, &u), Ok(true));
        let other = Username::try_from("v").unwrap();
        assert_eq!(store.has_password(id, &other), Ok(false));
    }

    /// Review r1 finding 2: `NextAuth::Cookie`'s `Debug` hides the cookie.
    #[test]
    fn next_auth_debug_redacts() {
        let n = NextAuth::Cookie(SessionCookie::from_bytes(b"PLANTED-na-ck").unwrap());
        for text in [format!("{n:?}"), format!("{n:#?}")] {
            assert!(!text.contains("PLANTED"), "{text}");
            assert!(text.contains("SessionCookie([REDACTED])"), "{text}");
        }
    }
}
