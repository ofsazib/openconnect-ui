//! The in-memory fake of [`CredentialStore`], for tests of the code that uses it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};

use super::{AccountName, CredentialError, CredentialStore, Password, SessionCookie, belongs_to};
use crate::profile::{ProfileId, Username};

/// A [`CredentialStore`] held in memory, with the same account rule and the same `NotFound` /
/// `Ok(0)` results as the Keychain adapter. `Debug` prints only the item count.
#[derive(Default)]
pub struct MemoryCredentialStore {
    items: Mutex<BTreeMap<String, SecretString>>,
}

impl MemoryCredentialStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many items the store holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items().len()
    }

    /// Whether the store holds no item.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn items(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, SecretString>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn has_password(&self, id: ProfileId, username: &Username) -> Result<bool, CredentialError> {
        super::has_password_by_get(self, id, username)
    }

    fn get(&self, id: ProfileId, username: &Username) -> Result<Password, CredentialError> {
        let account = AccountName::new(id, username);
        let items = self.items();
        let stored = items
            .get(account.as_str())
            .ok_or(CredentialError::NotFound)?;
        Password::parse(SecretString::from(stored.expose_secret().to_owned()))
    }

    fn set(
        &self,
        id: ProfileId,
        username: &Username,
        password: &Password,
    ) -> Result<(), CredentialError> {
        let account = AccountName::new(id, username);
        let value = SecretString::from(password.expose_secret().to_owned());
        self.items().insert(account.as_str().to_owned(), value);
        Ok(())
    }

    fn delete(&self, id: ProfileId, username: &Username) -> Result<(), CredentialError> {
        let account = AccountName::new(id, username);
        self.items()
            .remove(account.as_str())
            .map(drop)
            .ok_or(CredentialError::NotFound)
    }

    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError> {
        let mut items = self.items();
        let before = items.len();
        items.retain(|account, _| !belongs_to(account, id));
        Ok(before - items.len())
    }

    fn get_cookie(&self, id: ProfileId) -> Result<SessionCookie, CredentialError> {
        let account = AccountName::session_cookie(id);
        let items = self.items();
        let stored = items
            .get(account.as_str())
            .ok_or(CredentialError::NotFound)?;
        SessionCookie::from_bytes(stored.expose_secret().as_bytes())
            .map_err(CredentialError::InvalidCookie)
    }

    fn set_cookie(&self, id: ProfileId, cookie: &SessionCookie) -> Result<(), CredentialError> {
        let account = AccountName::session_cookie(id);
        let value = SecretString::from(cookie.expose_secret().to_owned());
        self.items().insert(account.as_str().to_owned(), value);
        Ok(())
    }

    fn delete_cookie(&self, id: ProfileId) -> Result<(), CredentialError> {
        let account = AccountName::session_cookie(id);
        self.items()
            .remove(account.as_str())
            .map(drop)
            .ok_or(CredentialError::NotFound)
    }
}

impl fmt::Debug for MemoryCredentialStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryCredentialStore")
            .field("items", &self.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";
    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
    const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

    fn id(s: &str) -> ProfileId {
        ProfileId::parse(s).unwrap()
    }
    fn user(s: &str) -> Username {
        Username::try_from(s).unwrap()
    }
    fn pw(s: &str) -> Password {
        Password::parse(SecretString::from(s.to_owned())).unwrap()
    }
    fn read(store: &MemoryCredentialStore, i: &str, u: &str) -> Result<String, CredentialError> {
        store
            .get(id(i), &user(u))
            .map(|p| p.expose_secret().to_owned())
    }

    #[test]
    fn fake_set_get_delete() {
        let s = MemoryCredentialStore::new();
        s.set(id(A), &user("alice"), &pw("pw one")).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(read(&s, A, "alice").unwrap(), "pw one");
        s.delete(id(A), &user("alice")).unwrap();
        assert_eq!(read(&s, A, "alice"), Err(CredentialError::NotFound));
        assert_eq!(
            s.delete(id(A), &user("alice")),
            Err(CredentialError::NotFound)
        );
        assert!(s.is_empty());
    }

    #[test]
    fn fake_second_set_replaces() {
        let s = MemoryCredentialStore::new();
        s.set(id(A), &user("alice"), &pw("first")).unwrap();
        s.set(id(A), &user("alice"), &pw("second")).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(read(&s, A, "alice").unwrap(), "second");
    }

    #[test]
    fn fake_delete_all_for_profile_table() {
        let s = MemoryCredentialStore::new();
        let hostile = format!("{B}:x");
        let items = [
            (A, "alice", "a1"),
            (A, "x:y", "a2"),
            (A, hostile.as_str(), "a3"),
            (B, "alice", "b1"),
            (B, "x", "b2"),
            (P1, "u", "p1"),
            (P2, "u", "p2"),
        ];
        for (i, u, p) in items {
            s.set(id(i), &user(u), &pw(p)).unwrap();
        }
        assert_eq!(s.delete_all_for_profile(id(A)), Ok(3));
        for (i, u, p) in items {
            let expected = if i == A {
                Err(CredentialError::NotFound)
            } else {
                Ok(p.to_owned())
            };
            assert_eq!(read(&s, i, u), expected, "{i} {u}");
        }
        assert_eq!(s.delete_all_for_profile(id(A)), Ok(0));
        assert_eq!(s.delete_all_for_profile(id(P1)), Ok(1));
        assert_eq!(read(&s, P2, "u").unwrap(), "p2");
    }

    #[test]
    fn fake_two_profiles_same_username() {
        let s = MemoryCredentialStore::new();
        s.set(id(A), &user("alice"), &pw("a")).unwrap();
        s.set(id(B), &user("alice"), &pw("b")).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(read(&s, A, "alice").unwrap(), "a");
        assert_eq!(read(&s, B, "alice").unwrap(), "b");
    }

    fn ck(s: &str) -> SessionCookie {
        SessionCookie::from_bytes(s.as_bytes()).unwrap()
    }

    /// T11: one cookie item per Profile, replaced by a second set.
    #[test]
    fn cookie_set_get_replace_delete() {
        let s = MemoryCredentialStore::new();
        assert_eq!(s.get_cookie(id(A)), Err(CredentialError::NotFound));
        s.set_cookie(id(A), &ck("A")).unwrap();
        s.set_cookie(id(A), &ck("B")).unwrap();
        assert_eq!(s.len(), 1);
        assert!(s.items().contains_key(&format!("{A}:-session-cookie")));
        assert_eq!(s.get_cookie(id(A)), Ok(ck("B")));
        assert_eq!(s.get_cookie(id(B)), Err(CredentialError::NotFound));
        s.delete_cookie(id(A)).unwrap();
        assert_eq!(s.get_cookie(id(A)), Err(CredentialError::NotFound));
        assert_eq!(s.delete_cookie(id(A)), Err(CredentialError::NotFound));
    }

    /// T12: `delete_all_for_profile` removes the cookie with the password, only for that Profile.
    #[test]
    fn delete_all_removes_cookie() {
        let s = MemoryCredentialStore::new();
        for i in [P1, P2] {
            s.set(id(i), &user("u"), &pw("p")).unwrap();
            s.set_cookie(id(i), &ck("c")).unwrap();
        }
        assert_eq!(s.delete_all_for_profile(id(P1)), Ok(2));
        assert_eq!(s.get_cookie(id(P1)), Err(CredentialError::NotFound));
        assert_eq!(s.get_cookie(id(P2)), Ok(ck("c")));
        assert_eq!(read(&s, P2, "u").unwrap(), "p");
        assert_eq!(s.len(), 2);
    }

    /// T13 / §8: password calls never reach the cookie item, whatever the username.
    #[test]
    fn password_calls_leave_the_cookie() {
        let s = MemoryCredentialStore::new();
        s.set_cookie(id(A), &ck("c")).unwrap();
        for u in ["session-cookie", "alice"] {
            s.set(id(A), &user(u), &pw("p")).unwrap();
            assert_eq!(read(&s, A, u).unwrap(), "p");
            s.delete(id(A), &user(u)).unwrap();
        }
        assert_eq!(s.get_cookie(id(A)), Ok(ck("c")));
    }

    #[test]
    fn stored_bad_cookie_is_invalid_cookie() {
        let s = MemoryCredentialStore::new();
        s.items().insert(
            format!("{A}:-session-cookie"),
            SecretString::from(" PLANTED"),
        );
        let err = s.get_cookie(id(A)).unwrap_err();
        assert_eq!(
            err,
            CredentialError::InvalidCookie(super::super::CookieRule::EdgeSpace)
        );
        assert!(!format!("{err} {err:?}").contains("PLANTED"));
    }

    #[test]
    fn fake_debug_and_errors_hold_no_secret() {
        let s = MemoryCredentialStore::new();
        s.set(
            id(A),
            &user("planted.user@example.test"),
            &pw("PLANTED-SECRET-7f3a"),
        )
        .unwrap();
        let text = format!("{s:?} {s:#?}");
        assert_eq!(format!("{s:?}"), "MemoryCredentialStore { items: 1 }");
        assert!(!text.contains("PLANTED-SECRET-7f3a") && !text.contains("planted.user"));
    }
}
