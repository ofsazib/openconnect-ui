//! The Keychain adapter on a locked throwaway keychain (task 004 §13 line 6). Its own test binary,
//! so the process-wide "no Keychain UI" switch its helper sets is not shared with other tests.

#![forbid(unsafe_code)]
#![cfg(target_os = "macos")]

#[path = "support/throwaway.rs"]
mod throwaway;

use ocui_core::credentials::{CredentialError, CredentialStore, KEYCHAIN_SERVICE};
use ocui_core::profile::ProfileId;
use ocui_test_support::capture_logs;
use throwaway::{Throwaway, on_worker, pw, user};

/// Rulings (domain clarify, round 1): with no prompt possible a locked keychain file answers
/// `errSecAuthFailed` (-25293) to a read or a write, mapped to `AccessDenied` (`Locked` comes only
/// from -25308); deleting needs no unlock, so `delete` and `delete_all_for_profile` remove the
/// items (the password data is never read).
#[test]
fn locked_keychain_without_prompt_refuses_read_and_write_allows_delete() {
    let kc = Throwaway::new();
    let store = kc.store();
    let (a, b) = (ProfileId::new_v4(), ProfileId::new_v4());
    let (alice, bob, carol) = (user("alice"), user("bob"), user("carol"));
    let pw = pw("pw");
    on_worker(|| {
        store.set(a, &alice, &pw).unwrap();
        store.set(a, &bob, &pw).unwrap();
        store.set(a, &carol, &pw).unwrap();
        store.set(b, &alice, &pw).unwrap();
    });
    kc.add_raw("other.service", &format!("{a}:alice"), b"other");
    kc.lock();
    let accounts = |kc: &Throwaway| -> Vec<String> {
        let mut v: Vec<String> = kc
            .items(KEYCHAIN_SERVICE)
            .into_iter()
            .map(|i| i["acct"].clone())
            .collect();
        v.sort();
        v
    };
    let text = on_worker(|| {
        let logs = capture_logs();
        let denied = Err(CredentialError::AccessDenied);
        assert_eq!(store.get(a, &alice).map(drop), denied);
        assert_eq!(store.set(a, &alice, &pw), denied);
        assert_eq!(store.get(a, &alice).map(drop), denied, "still locked");
        assert_eq!(store.delete(a, &alice), Ok(()));
        logs.text()
    });
    let mut expected = vec![
        format!("{a}:bob"),
        format!("{a}:carol"),
        format!("{b}:alice"),
    ];
    expected.sort();
    assert_eq!(accounts(&kc), expected, "only a/alice gone after delete");
    let text2 = on_worker(|| {
        let logs = capture_logs();
        assert_eq!(store.delete_all_for_profile(a), Ok(2));
        logs.text()
    });
    assert_eq!(
        accounts(&kc),
        vec![format!("{b}:alice")],
        "a's remaining items gone"
    );
    let other: Vec<String> = kc
        .items("other.service")
        .into_iter()
        .map(|i| i["acct"].clone())
        .collect();
    assert_eq!(
        other,
        vec![format!("{a}:alice")],
        "other-service item kept (attributes; data is locked)"
    );
    let all = format!("{text}{text2}");
    let lines: Vec<&str> = all
        .lines()
        .filter(|l| l.contains("event=\"keychain\""))
        .collect();
    assert_eq!(lines.len(), 5, "one log event per op, no retry: {all}");
    for (line, (op, outcome, code)) in lines.iter().zip([
        ("get", "access_denied", "-25293"),
        ("set", "access_denied", "-25293"),
        ("get", "access_denied", "-25293"),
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
    assert!(lines[4].contains("removed=2"), "{}", lines[4]);
}

/// Task 019 T24: on a locked keychain the TOTP read is refused (`AccessDenied`, so the Agent
/// opens the dialog), the attribute lookup still answers, and the delete removes the item.
#[test]
fn locked_keychain_totp_read_refused_delete_allowed() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = ProfileId::new_v4();
    let secret = ocui_core::totp::parse_input("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap();
    on_worker(|| store.set_totp(a, &secret).unwrap());
    kc.lock();
    on_worker(|| {
        assert_eq!(
            store.get_totp(a).map(drop),
            Err(CredentialError::AccessDenied)
        );
        assert_eq!(
            store.set_totp(a, &secret),
            Err(CredentialError::AccessDenied)
        );
        assert_eq!(store.has_totp(a), Ok(true));
        assert_eq!(store.delete_totp(a), Ok(()));
        assert_eq!(store.has_totp(a), Ok(false));
    });
}
