//! The Keychain adapter on a locked throwaway keychain (task 004 §13 line 6). Its own test binary,
//! so the process-wide "no Keychain UI" switch its helper sets is not shared with other tests.

#![cfg(target_os = "macos")]

#[path = "support/throwaway.rs"]
mod throwaway;

use ocui_core::credentials::{CredentialError, CredentialStore};
use ocui_core::profile::ProfileId;
use throwaway::{Throwaway, on_worker, pw, user};

#[test]
fn get_on_locked_keychain_is_locked() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = ProfileId::new_v4();
    let alice = user("alice");
    let pw = pw("pw");
    on_worker(|| store.set(a, &alice, &pw).unwrap());
    kc.lock();
    on_worker(|| {
        assert_eq!(store.get(a, &alice).unwrap_err(), CredentialError::Locked);
        assert_eq!(store.set(a, &alice, &pw), Err(CredentialError::Locked));
    });
}
