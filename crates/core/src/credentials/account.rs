//! The Keychain account-name rule: `<profile id>:<username>` for a password, and
//! `<profile id>:-session-cookie` for the Session cookie (task 008), and `<profile id>:-totp` for
//! the TOTP secret (task 019).

use std::fmt;

use crate::profile::{ProfileId, Username};

/// What follows `"<uuid>:"` in the Session cookie's account. It starts with `-`, which 001's
/// `Username` refuses as a first byte, so no password account can equal a cookie account.
pub const SESSION_COOKIE_ACCOUNT: &str = "-session-cookie";

/// What follows `"<uuid>:"` in the TOTP secret's account (task 019). It starts with `-`, like
/// [`SESSION_COOKIE_ACCOUNT`], so no password account can equal it.
pub const TOTP_ACCOUNT: &str = "-totp";

/// A Keychain account name: `<profile id>:<username>` ([`AccountName::new`]) or
/// `<profile id>:-session-cookie` ([`AccountName::session_cookie`]) or `<profile id>:-totp`
/// ([`AccountName::totp`]). Every constructor takes a
/// [`ProfileId`] (a canonical 36-char UUID), so every account starts with the 37 bytes `"<uuid>:"`
/// of its own Profile. `Debug` prints the id and hides the rest.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccountName(String);

impl AccountName {
    /// `"<id>:<username>"`.
    #[must_use]
    pub fn new(id: ProfileId, username: &Username) -> Self {
        Self(format!("{}{}", profile_prefix(id), username.as_str()))
    }

    /// `"<id>:-session-cookie"`: Profile `id`'s Session cookie account.
    #[must_use]
    pub fn session_cookie(id: ProfileId) -> Self {
        Self(format!("{}{SESSION_COOKIE_ACCOUNT}", profile_prefix(id)))
    }

    /// `"<id>:-totp"`: Profile `id`'s TOTP secret account (task 019).
    #[must_use]
    pub fn totp(id: ProfileId) -> Self {
        Self(format!("{}{TOTP_ACCOUNT}", profile_prefix(id)))
    }

    /// The account name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AccountName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id = self.0.get(..36).unwrap_or("");
        write!(f, "AccountName({id}:<redacted>)")
    }
}

/// The 37-byte prefix every account of Profile `id` starts with: `"<uuid>:"`.
#[must_use]
pub fn profile_prefix(id: ProfileId) -> String {
    format!("{id}:")
}

/// Whether `account` is one of Profile `id`'s accounts: true exactly when its first 37 bytes
/// equal [`profile_prefix`]`(id)`; false for every other string.
#[must_use]
pub fn belongs_to(account: &str, id: ProfileId) -> bool {
    account.starts_with(&profile_prefix(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    pub(crate) const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
    pub(crate) const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

    fn id(s: &str) -> ProfileId {
        ProfileId::parse(s).unwrap()
    }

    fn user(s: &str) -> Username {
        Username::try_from(s).unwrap()
    }

    #[test]
    fn account_name_format() {
        let p1 = id(P1);
        let a = AccountName::new(p1, &user("alice"));
        assert_eq!(a.as_str(), format!("{P1}:alice"));
        assert_eq!(a.as_str().len(), 37 + 5);
        let b = AccountName::new(p1, &user("x:y"));
        assert_eq!(b.as_str(), format!("{P1}:x:y"));
        assert_eq!(profile_prefix(p1).len(), 37);
        let dbg = format!("{a:?} {a:#?}");
        assert_eq!(format!("{a:?}"), format!("AccountName({P1}:<redacted>)"));
        assert!(!dbg.contains("alice"), "{dbg}");
    }

    #[test]
    fn belongs_to_exact_prefix() {
        let (p1, p2) = (id(P1), id(P2));
        assert_eq!(P1[..35], P2[..35], "the ids share 35 chars");
        assert!(belongs_to(&format!("{P1}:u"), p1));
        assert!(!belongs_to(&format!("{P1}:u"), p2));
        assert!(!belongs_to(P1, p1), "no colon");
        assert!(!belongs_to(&format!("{P1}x:u"), p1));
        assert!(!belongs_to(&format!("{}:u", P1.to_uppercase()), p1));
        assert!(!belongs_to("", p1));
        assert!(!belongs_to(&P1[..35], p1));
        let hostile = AccountName::new(p1, &user(&format!("{P2}:x")));
        assert!(belongs_to(hostile.as_str(), p1));
        assert!(!belongs_to(hostile.as_str(), p2));
    }

    /// T13: the cookie account is outside every password account.
    #[test]
    fn cookie_account_unreachable_from_usernames() {
        let p1 = id(P1);
        let c = AccountName::session_cookie(p1);
        assert_eq!(c.as_str(), format!("{P1}:-session-cookie"));
        assert!(belongs_to(c.as_str(), p1));
        assert!(!belongs_to(c.as_str(), id(P2)));
        assert_eq!(
            Username::try_from("-session-cookie").map(drop),
            Err(crate::profile::FieldError::new(
                crate::profile::Field::Username,
                crate::profile::Reason::LeadingDash
            ))
        );
        for u in [
            "session-cookie",
            "x",
            "a-session-cookie",
            ":-session-cookie",
        ] {
            assert_ne!(AccountName::new(p1, &user(u)), c, "{u}");
        }
        assert_eq!(format!("{c:?}"), format!("AccountName({P1}:<redacted>)"));
    }

    /// Task 019 T9: the TOTP account is outside every password account and is not the cookie's.
    #[test]
    fn totp_account_unreachable_from_usernames() {
        let p1 = id(P1);
        let t = AccountName::totp(p1);
        assert_eq!(t.as_str(), format!("{P1}:-totp"));
        assert!(belongs_to(t.as_str(), p1));
        assert!(!belongs_to(t.as_str(), id(P2)));
        assert_ne!(t, AccountName::session_cookie(p1));
        assert_eq!(
            Username::try_from("-totp").map(drop),
            Err(crate::profile::FieldError::new(
                crate::profile::Field::Username,
                crate::profile::Reason::LeadingDash
            ))
        );
        for u in ["totp", "x", "a-totp", ":-totp", "TOTP"] {
            assert_ne!(AccountName::new(p1, &user(u)), t, "{u}");
        }
        assert_eq!(format!("{t:?}"), format!("AccountName({P1}:<redacted>)"));
    }

    proptest! {
        /// Task 019 T9: no valid username yields the TOTP account.
        #[test]
        fn prop_no_username_is_the_totp_account(name in "[ -~]{1,40}") {
            if let Ok(u) = Username::try_from(name.as_str()) {
                let p1 = id(P1);
                prop_assert_ne!(AccountName::new(p1, &u), AccountName::totp(p1));
            }
        }

        /// No valid username yields the cookie account.
        #[test]
        fn prop_no_username_is_the_cookie_account(name in "[ -~]{1,40}") {
            if let Ok(u) = Username::try_from(name.as_str()) {
                let p1 = id(P1);
                prop_assert_ne!(AccountName::new(p1, &u), AccountName::session_cookie(p1));
            }
        }

        #[test]
        fn prop_account_belongs_only_to_its_profile(
            a in any::<u128>(), b in any::<u128>(), name in "[a-z0-9:@. ]{1,40}"
        ) {
            let mk = |n: u128| ProfileId::parse(
                &uuid::Builder::from_random_bytes(n.to_le_bytes()).into_uuid().hyphenated().to_string()
            ).unwrap();
            let (a, b) = (mk(a), mk(b));
            prop_assume!(a != b);
            for u in [name.clone(), format!("{b}:{name}")] {
                let acct = AccountName::new(a, &user(&u));
                prop_assert!(belongs_to(acct.as_str(), a));
                prop_assert!(!belongs_to(acct.as_str(), b));
            }
        }
    }
}
