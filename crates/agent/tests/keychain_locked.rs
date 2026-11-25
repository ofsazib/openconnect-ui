//! The Keychain adapter on a locked throwaway keychain (task 004 §13 line 6). Its own test binary,
//! so the process-wide "no Keychain UI" switch its helper sets is not shared with other tests.

#![cfg(target_os = "macos")]

#[path = "support/throwaway.rs"]
mod throwaway;

use ocui_core::credentials::{CredentialError, CredentialStore, KEYCHAIN_SERVICE};
use ocui_core::profile::ProfileId;
use ocui_test_support::capture_logs;
use throwaway::{Throwaway, on_worker, pw, user};

/// Ruling (domain clarify, round 1): with no prompt possible a locked keychain file answers
/// `errSecAuthFailed` (-25293) to a read or a write, mapped to `AccessDenied`; `Locked` comes only
/// from -25308. Observed in round 1: deleting needs no unlock, so `delete` and
/// `delete_all_for_profile` succeed on the locked keychain (pending a ruling, see the round log).
#[test]
fn locked_keychain_without_prompt_is_access_denied() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = ProfileId::new_v4();
    let (alice, bob) = (user("alice"), user("bob"));
    let pw = pw("pw");
    on_worker(|| {
        store.set(a, &alice, &pw).unwrap();
        store.set(a, &bob, &pw).unwrap();
    });
    kc.lock();
    let text = on_worker(|| {
        let logs = capture_logs();
        assert_eq!(
            store.get(a, &alice).map(drop),
            Err(CredentialError::AccessDenied)
        );
        assert_eq!(
            store.set(a, &alice, &pw),
            Err(CredentialError::AccessDenied)
        );
        assert_eq!(store.delete(a, &alice), Ok(()));
        assert_eq!(store.delete_all_for_profile(a), Ok(1));
        logs.text()
    });
    assert_eq!(
        kc.items(KEYCHAIN_SERVICE).len(),
        0,
        "both items removed while locked"
    );
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("event=\"keychain\""))
        .collect();
    assert_eq!(lines.len(), 4, "one log event per op: {text}");
    for (line, (op, outcome, code)) in lines.iter().zip([
        ("get", "access_denied", "-25293"),
        ("set", "access_denied", "-25293"),
        ("delete", "ok", "0"),
        ("delete_all", "ok", "0"),
    ]) {
        assert!(line.contains(&format!("op=\"{op}\"")), "{line}");
        assert!(line.contains(&format!("outcome=\"{outcome}\"")), "{line}");
        assert!(
            line.contains(&format!("code={code}")),
            "the debug log keeps the code: {line}"
        );
    }
}
