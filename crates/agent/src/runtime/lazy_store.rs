//! A credential store opened on its first call, so the Keychain is never opened on the main
//! thread (task 009).

use std::sync::{Mutex, OnceLock, PoisonError};

use ocui_core::credentials::{CredentialError, CredentialStore, Password, SessionCookie};
use ocui_core::profile::{ProfileId, Username};
use ocui_core::totp::TotpSecret;

/// A [`CredentialStore`] that calls `open` on its first store call and keeps the store; an
/// `open` error is that call's error and the next call opens again. Each of its twelve methods
/// panics on the main thread in debug builds (`keychain on the main thread`), before `open`.
pub struct LazyStore<S, F> {
    open: F,
    store: OnceLock<S>,
    opening: Mutex<()>,
}

impl<S, F> LazyStore<S, F>
where
    S: CredentialStore,
    F: Fn() -> Result<S, CredentialError> + Send + Sync,
{
    /// A store that `open` makes on first use. Calls nothing now.
    pub const fn new(open: F) -> Self {
        Self {
            open,
            store: OnceLock::new(),
            opening: Mutex::new(()),
        }
    }

    fn store(&self) -> Result<&S, CredentialError> {
        crate::platform::debug_assert_off_main("keychain");
        if let Some(s) = self.store.get() {
            return Ok(s);
        }
        let _one_at_a_time = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(s) = self.store.get() {
            return Ok(s);
        }
        let opened = (self.open)()?;
        Ok(self.store.get_or_init(|| opened))
    }
}

impl<S, F> CredentialStore for LazyStore<S, F>
where
    S: CredentialStore,
    F: Fn() -> Result<S, CredentialError> + Send + Sync,
{
    fn get(&self, id: ProfileId, username: &Username) -> Result<Password, CredentialError> {
        self.store()?.get(id, username)
    }
    fn set(&self, id: ProfileId, username: &Username, p: &Password) -> Result<(), CredentialError> {
        self.store()?.set(id, username, p)
    }
    fn has_password(&self, id: ProfileId, username: &Username) -> Result<bool, CredentialError> {
        self.store()?.has_password(id, username)
    }
    fn delete(&self, id: ProfileId, username: &Username) -> Result<(), CredentialError> {
        self.store()?.delete(id, username)
    }
    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError> {
        self.store()?.delete_all_for_profile(id)
    }
    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        self.store()?.delete_all_items()
    }
    fn get_cookie(&self, id: ProfileId) -> Result<SessionCookie, CredentialError> {
        self.store()?.get_cookie(id)
    }
    fn set_cookie(&self, id: ProfileId, cookie: &SessionCookie) -> Result<(), CredentialError> {
        self.store()?.set_cookie(id, cookie)
    }
    fn delete_cookie(&self, id: ProfileId) -> Result<(), CredentialError> {
        self.store()?.delete_cookie(id)
    }
    fn get_totp(&self, id: ProfileId) -> Result<TotpSecret, CredentialError> {
        self.store()?.get_totp(id)
    }
    fn set_totp(&self, id: ProfileId, secret: &TotpSecret) -> Result<(), CredentialError> {
        self.store()?.set_totp(id, secret)
    }
    fn delete_totp(&self, id: ProfileId) -> Result<(), CredentialError> {
        self.store()?.delete_totp(id)
    }
    fn has_totp(&self, id: ProfileId) -> Result<bool, CredentialError> {
        self.store()?.has_totp(id)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ocui_core::credentials::MemoryCredentialStore;
    use ocui_core::redact::{ExposeSecret, SecretString};

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

    /// T45: opens on the first call, keeps the store, retries after an open error.
    #[test]
    fn opens_on_first_call_and_retries_after_error() {
        let calls = AtomicUsize::new(0);
        let lazy = LazyStore::new(|| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(CredentialError::Locked)
            } else {
                Ok(MemoryCredentialStore::new())
            }
        });
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let id = ProfileId::parse(P1).unwrap();
        let user = Username::try_from("u").unwrap();
        assert_eq!(lazy.get(id, &user).err(), Some(CredentialError::Locked));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let pw = Password::parse(SecretString::from("pw".to_owned())).unwrap();
        lazy.set(id, &user, &pw).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(lazy.get(id, &user).unwrap().expose_secret(), "pw");
        assert_eq!(lazy.has_password(id, &user), Ok(true));
        assert_eq!(lazy.delete_cookie(id), Err(CredentialError::NotFound));
        // Task 019: the TOTP calls go through the same opened store.
        let totp = ocui_core::totp::parse_input("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap();
        assert_eq!(lazy.has_totp(id), Ok(false));
        lazy.set_totp(id, &totp).unwrap();
        assert_eq!(lazy.has_totp(id), Ok(true));
        assert_eq!(lazy.get_totp(id).map(|t| t.digits().count()), Ok(6));
        assert_eq!(lazy.delete_totp(id), Ok(()));
        assert_eq!(lazy.delete_totp(id), Err(CredentialError::NotFound));
        assert_eq!(lazy.delete_all_for_profile(id), Ok(1));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
