//! The Keychain adapter against a throwaway keychain file (task 004 §13). Every adapter call runs
//! on a worker thread; no test touches the login keychain.

#![forbid(unsafe_code)]
#![cfg(target_os = "macos")]

#[path = "support/throwaway.rs"]
mod throwaway;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Barrier;

use agent::{KeychainOpenError, KeychainStore};
use ocui_core::credentials::{
    CookieRule, CredentialError, CredentialStore, KEYCHAIN_SERVICE, PasswordRule, SessionCookie,
    status,
};
use ocui_core::profile::ProfileId;
use ocui_core::redact::ExposeSecret;
use ocui_test_support::capture_logs;
use throwaway::{Throwaway, on_worker, pw, user, user_search_list};

const PASSWORD: &str = "PLANTED-SECRET-7f3a";
const USER: &str = "planted.user@example.test";
const SERVER: &str = "vpn.planted.example.test";
const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id() -> ProfileId {
    ProfileId::new_v4()
}
fn read(store: &KeychainStore, id: ProfileId, u: &str) -> Result<String, CredentialError> {
    store
        .get(id, &user(u))
        .map(|p| p.expose_secret().to_owned())
}

#[test]
fn set_twice_leaves_one_item_with_exact_attributes() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    on_worker(|| {
        store.set(a, &user("alice"), &pw("first")).unwrap();
        store.set(a, &user("alice"), &pw("second")).unwrap();
    });
    let items = kc.items(KEYCHAIN_SERVICE);
    assert_eq!(items.len(), 1, "one item, not two");
    let item = &items[0];
    assert_eq!(item["svce"], "dev.ofsazib.openconnect-ui");
    assert_eq!(item["acct"], format!("{a}:alice"));
    assert_eq!(item["labl"], format!("OpenConnect UI — {a}"));
    assert_eq!(on_worker(|| read(&store, a, "alice")).unwrap(), "second");
}

#[test]
fn exact_round_trip_of_boundary_passwords() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    let values = [
        "a".repeat(1024),
        "é".repeat(512),
        format!("{}a", "€".repeat(341)),
        " pw ".to_owned(),
        "  ".to_owned(),
    ];
    for v in values {
        on_worker(|| {
            store.set(a, &user("alice"), &pw(&v)).unwrap();
            assert_eq!(read(&store, a, "alice").unwrap().as_bytes(), v.as_bytes());
        });
        assert_eq!(
            kc.data(KEYCHAIN_SERVICE, &format!("{a}:alice")).unwrap(),
            v.as_bytes()
        );
    }
}

#[test]
fn get_absent_is_not_found() {
    let kc = Throwaway::new();
    let store = kc.store();
    assert_eq!(
        on_worker(|| read(&store, id(), "alice")),
        Err(CredentialError::NotFound)
    );
}

#[test]
fn item_deleted_outside_is_not_found() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    on_worker(|| store.set(a, &user("alice"), &pw("pw")).unwrap());
    kc.delete_raw(&format!("{a}:alice"));
    on_worker(|| {
        assert_eq!(read(&store, a, "alice"), Err(CredentialError::NotFound));
        assert_eq!(
            store.delete(a, &user("alice")),
            Err(CredentialError::NotFound)
        );
    });
}

#[test]
fn delete_removes_only_that_item() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    on_worker(|| {
        store.set(a, &user("alice"), &pw("1")).unwrap();
        store.set(a, &user("bob"), &pw("2")).unwrap();
        store.delete(a, &user("alice")).unwrap();
        assert_eq!(read(&store, a, "alice"), Err(CredentialError::NotFound));
        assert_eq!(read(&store, a, "bob").unwrap(), "2");
    });
    assert_eq!(kc.items(KEYCHAIN_SERVICE).len(), 1);
}

/// Task 029.01 KS `delete_all_items_removes_only_our_service` (§13.2, G4): every item of the
/// app's service goes (passwords and Session cookies of two Profiles, a TOTP secret, an item with an account
/// of no Profile shape); another service's item stays.
#[test]
fn delete_all_items_removes_only_our_service() {
    let kc = Throwaway::new();
    let store = kc.store();
    let (a, b) = (id(), id());
    kc.add_raw("test.other.service", &format!("{a}:alice"), b"other");
    kc.add_raw(KEYCHAIN_SERVICE, "not-a-profile-account", b"x");
    on_worker(|| {
        store.set(a, &user("alice"), &pw("a1")).unwrap();
        store.set(b, &user("bob"), &pw("b1")).unwrap();
        store.set_cookie(a, &ck("a-cookie")).unwrap();
        store.set_cookie(b, &ck("b-cookie")).unwrap();
        store
            .set_totp(
                a,
                &ocui_core::totp::parse_input("JBSWY3DPEHPK3PXP").unwrap(),
            )
            .unwrap();
        assert_eq!(store.delete_all_items(), Ok(6));
        assert_eq!(store.has_totp(a), Ok(false));
        assert_eq!(read(&store, a, "alice"), Err(CredentialError::NotFound));
        assert_eq!(read(&store, b, "bob"), Err(CredentialError::NotFound));
        assert_eq!(store.get_cookie(a), Err(CredentialError::NotFound));
        assert_eq!(store.get_cookie(b), Err(CredentialError::NotFound));
        assert_eq!(store.delete_all_items(), Ok(0));
    });
    assert_eq!(kc.items(KEYCHAIN_SERVICE).len(), 0);
    assert_eq!(
        kc.data("test.other.service", &format!("{a}:alice"))
            .unwrap(),
        b"other"
    );
}

#[test]
fn delete_all_for_profile_removes_only_that_profile() {
    let kc = Throwaway::new();
    let store = kc.store();
    let (a, b) = (id(), id());
    let (p1, p2) = (ProfileId::parse(P1).unwrap(), ProfileId::parse(P2).unwrap());
    let hostile = format!("{b}:x");
    let items = [
        (a, "alice", "a1"),
        (a, "x:y", "a2"),
        (a, hostile.as_str(), "a3"),
        (b, "alice", "b1"),
        (b, "x", "b2"),
        (p1, "u", "p1"),
        (p2, "u", "p2"),
    ];
    kc.add_raw("other.service", &format!("{a}:alice"), b"other");
    on_worker(|| {
        for (i, u, p) in items {
            store.set(i, &user(u), &pw(p)).unwrap();
        }
        // Task 008 T12: the Session cookie item goes with its Profile's passwords.
        store.set_cookie(a, &ck("a-cookie")).unwrap();
        store.set_cookie(b, &ck("b-cookie")).unwrap();
        assert_eq!(store.delete_all_for_profile(a), Ok(4));
        assert_eq!(store.get_cookie(a), Err(CredentialError::NotFound));
        assert_eq!(store.get_cookie(b), Ok(ck("b-cookie")));
        store.delete_cookie(b).unwrap();
        for (i, u, p) in items {
            let expected = if i == a {
                Err(CredentialError::NotFound)
            } else {
                Ok(p.to_owned())
            };
            assert_eq!(read(&store, i, u), expected, "{u}");
        }
        assert_eq!(store.delete_all_for_profile(a), Ok(0));
        assert_eq!(store.delete_all_for_profile(p1), Ok(1));
        assert_eq!(read(&store, p2, "u").unwrap(), "p2");
    });
    assert_eq!(
        kc.data("other.service", &format!("{a}:alice")).unwrap(),
        b"other"
    );
    assert_eq!(kc.items(KEYCHAIN_SERVICE).len(), 3, "b/alice, b/x, p2/u");
}

#[test]
fn stored_bad_bytes_are_invalid_input_without_value() {
    let kc = Throwaway::new();
    let store = kc.store();
    let shapes: [(&str, Vec<u8>, PasswordRule); 4] = [
        ("lf", b"pwXQ\nX".to_vec(), PasswordRule::LineBreak),
        ("nul", b"pwXQ\0".to_vec(), PasswordRule::Nul),
        (
            "utf8",
            vec![0xff, b'p', b'w', b'X', b'Q'],
            PasswordRule::InvalidUtf8,
        ),
        ("long", b"pwXQ".repeat(257), PasswordRule::TooLong),
    ];
    let a = id();
    for (name, bytes, _) in &shapes {
        kc.add_raw(KEYCHAIN_SERVICE, &format!("{a}:{name}"), bytes);
    }
    on_worker(|| {
        for (name, _, rule) in &shapes {
            let err = store.get(a, &user(name)).unwrap_err();
            assert_eq!(err, CredentialError::InvalidInput(*rule), "{name}");
            let text = format!("{err} {err:?} {err:#?}");
            assert!(!text.contains("pwXQ"), "{name}: {text}");
        }
        store.set(a, &user("lf"), &pw("fixed")).unwrap();
        assert_eq!(read(&store, a, "lf").unwrap(), "fixed");
        assert_eq!(store.delete_all_for_profile(a), Ok(4));
    });
    assert_eq!(kc.items(KEYCHAIN_SERVICE).len(), 0);
}

#[test]
fn no_secret_or_username_in_logs_or_errors() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    let account = format!("{a}:{USER}");
    kc.add_raw(
        KEYCHAIN_SERVICE,
        &format!("{a}:bad"),
        format!("{PASSWORD}\n").as_bytes(),
    );
    let (text, errors) = on_worker(|| {
        let logs = capture_logs();
        let u = user(USER);
        let mut errors = Vec::new();
        store.set(a, &u, &pw(PASSWORD)).unwrap();
        store.set(a, &u, &pw(PASSWORD)).unwrap();
        assert_eq!(store.get(a, &u).unwrap().expose_secret(), PASSWORD);
        errors.push(store.get(a, &user("absent")).unwrap_err());
        store.delete(a, &u).unwrap();
        errors.push(store.delete(a, &u).unwrap_err());
        errors.push(store.get(a, &user("bad")).unwrap_err());
        assert_eq!(store.delete_all_for_profile(a), Ok(1));
        tracing::info!(server = SERVER, "control-line");
        (logs.text(), errors)
    });
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("event=\"keychain\""))
        .collect();
    assert_eq!(lines.len(), 8, "{text}");
    for (line, (op, outcome)) in lines.iter().zip([
        ("set", "ok"),
        ("set", "ok"),
        ("get", "ok"),
        ("get", "not_found"),
        ("delete", "ok"),
        ("delete", "not_found"),
        ("get", "invalid_input"),
        ("delete_all", "ok"),
    ]) {
        assert!(line.contains(&format!("op=\"{op}\"")), "{line}");
        assert!(line.contains(&format!("outcome=\"{outcome}\"")), "{line}");
        assert!(line.contains(&format!("profile_id={a}")), "{line}");
    }
    assert!(lines[7].contains("removed=1"), "{}", lines[7]);
    for i in [3, 5] {
        assert!(lines[i].contains("code=-25300"), "{}", lines[i]);
    }
    assert!(lines[0].contains("code=0"), "{}", lines[0]);
    assert!(text.contains("control-line"), "positive control: {text}");
    let mut all = text.replace(SERVER, "");
    for e in &errors {
        write!(all, "{e} {e:?} {e:#?}").unwrap();
    }
    write!(all, "{store:?} {store:#?}").unwrap();
    for planted in [PASSWORD, USER, account.as_str(), "OpenConnect UI", SERVER] {
        assert!(!all.contains(planted), "{planted}: {all}");
    }
}

#[test]
fn overlapping_sets_leave_one_item() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    let gate = Barrier::new(2);
    std::thread::scope(|s| {
        for v in ["one", "two"] {
            let (store, gate) = (&store, &gate);
            s.spawn(move || {
                gate.wait();
                for _ in 0..20 {
                    store.set(a, &user("alice"), &pw(v)).unwrap();
                }
            });
        }
    });
    assert_eq!(kc.items(KEYCHAIN_SERVICE).len(), 1);
    let got = on_worker(|| read(&store, a, "alice")).unwrap();
    assert!(got == "one" || got == "two", "{got}");

    let gate = Barrier::new(2);
    std::thread::scope(|s| {
        let (st, g) = (&store, &gate);
        s.spawn(move || {
            g.wait();
            for _ in 0..20 {
                st.set(a, &user("bob"), &pw("v")).unwrap();
            }
        });
        let (st, g) = (&store, &gate);
        s.spawn(move || {
            g.wait();
            for _ in 0..20 {
                match st.delete(a, &user("bob")) {
                    Ok(()) | Err(CredentialError::NotFound) => {}
                    Err(e) => panic!("delete: {e}"),
                }
            }
        });
    });
    let bobs = kc
        .items(KEYCHAIN_SERVICE)
        .iter()
        .filter(|i| i["acct"] == format!("{a}:bob"))
        .count();
    assert!(bobs <= 1, "{bobs}");
}

/// Four stores over one keychain, each `set` × 25 on one account with a `delete` after every
/// fifth, all at once: every `set` returns `Ok`, every `delete` `Ok` or `NotFound`, at most one
/// item is left, and the run ends (before the process-wide lock, the Security framework
/// deadlocked here in 3 of 51 runs). Task 004 round 2 F2.
#[test]
fn racing_stores_end_in_a_defined_state() {
    let kc = Throwaway::new();
    let a = id();
    let values = ["v0", "v1", "v2", "v3"];
    let stores: Vec<KeychainStore> = values.iter().map(|_| kc.store()).collect();
    let gate = Barrier::new(values.len());
    std::thread::scope(|s| {
        for (store, v) in stores.iter().zip(values) {
            let gate = &gate;
            s.spawn(move || {
                gate.wait();
                for i in 1..=25 {
                    assert_eq!(store.set(a, &user("carol"), &pw(v)), Ok(()), "set {i}");
                    if i % 5 == 0 {
                        match store.delete(a, &user("carol")) {
                            Ok(()) | Err(CredentialError::NotFound) => {}
                            Err(e) => panic!("delete: {e:?}"),
                        }
                    }
                }
            });
        }
    });
    assert!(kc.items(KEYCHAIN_SERVICE).len() <= 1);
    match on_worker(|| read(&stores[0], a, "carol")) {
        Ok(got) => assert!(values.contains(&got.as_str()), "{got}"),
        Err(e) => assert_eq!(e, CredentialError::NotFound),
    }
}

/// `set` while another process (`/usr/bin/security delete-generic-password`) deletes the same
/// item: every `set` returns `Ok` (an add or update that finds the item gone is followed by an
/// add), at most one item is left. Task 004 round 2 F2. Task 004 round 2 F2.
#[test]
fn set_while_another_process_deletes_returns_ok() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    let account = format!("{a}:dave");
    let deleting = std::sync::atomic::AtomicBool::new(true);
    std::thread::scope(|s| {
        let (kc, account, deleting) = (&kc, &account, &deleting);
        s.spawn(move || {
            for _ in 0..40 {
                std::process::Command::new("/usr/bin/security")
                    .args([
                        "delete-generic-password",
                        "-s",
                        KEYCHAIN_SERVICE,
                        "-a",
                        account,
                    ])
                    .arg(kc.path())
                    .output()
                    .unwrap();
            }
            deleting.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        let store = &store;
        s.spawn(move || {
            let mut sets = 0;
            while deleting.load(std::sync::atomic::Ordering::SeqCst) || sets < 20 {
                assert_eq!(store.set(a, &user("dave"), &pw("v")), Ok(()), "set {sets}");
                sets += 1;
            }
        });
    });
    let left = kc
        .items(KEYCHAIN_SERVICE)
        .iter()
        .filter(|i| i["acct"] == account)
        .count();
    assert!(left <= 1, "{left}");
}

/// `in_file` builds a store only over a keychain the OS opened: every other shape is refused
/// before a store exists, so no `set` can reach the OS's fallback (the default keychain). Task
/// 004 round 2 sec F1.
#[test]
fn in_file_refuses_a_keychain_that_does_not_resolve() {
    let kc = Throwaway::new();
    let dir = tempfile::tempdir().unwrap();
    let not_kc = dir.path().join("not-a.keychain");
    std::fs::write(&not_kc, b"not a keychain").unwrap();
    let magic_only = dir.path().join("magic-only.keychain");
    std::fs::write(&magic_only, b"kych\0\x01\0\0garbage-after-the-magic").unwrap();
    let truncated = dir.path().join("truncated.keychain");
    let mut bytes = std::fs::read(kc.path()).unwrap();
    bytes.truncate(200);
    std::fs::write(&truncated, bytes).unwrap();
    let dangling = dir.path().join("dangling.keychain");
    std::os::unix::fs::symlink(dir.path().join("gone.keychain"), &dangling).unwrap();
    let not_a_file = KeychainOpenError::NotAFile;
    let invalid = KeychainOpenError::Os(-25295);
    let shapes: [(&str, PathBuf, KeychainOpenError); 10] = [
        ("missing", dir.path().join("missing.keychain"), not_a_file),
        ("directory", dir.path().to_path_buf(), not_a_file),
        (
            "relative missing",
            PathBuf::from("nope-ocui.keychain"),
            not_a_file,
        ),
        ("empty", PathBuf::new(), not_a_file),
        (
            "missing parent",
            PathBuf::from("/nonexistent/x.keychain"),
            not_a_file,
        ),
        ("dangling link", dangling, not_a_file),
        ("device file", PathBuf::from("/dev/null"), not_a_file),
        ("not a keychain", not_kc, invalid),
        ("magic only", magic_only, invalid),
        ("truncated keychain", truncated, invalid),
    ];
    for (name, path, want) in shapes {
        let got = KeychainStore::in_file(&path, kc.password()).map(|_| ());
        assert_eq!(got, Err(want), "{name}");
        let text = format!("{want} {want:?}");
        assert!(
            !text.contains(dir.path().to_str().unwrap()),
            "{name}: {text}"
        );
    }
    // Controls: the throwaway itself, and a link to it, resolve.
    let link = dir.path().join("link.keychain");
    std::os::unix::fs::symlink(kc.path(), &link).unwrap();
    for path in [kc.path().to_path_buf(), link] {
        let store = KeychainStore::in_file(&path, kc.password()).unwrap();
        on_worker(|| store.set(id(), &user("alice"), &pw("pw")).unwrap());
    }
    assert_eq!(kc.items(KEYCHAIN_SERVICE).len(), 2);
    // A locked keychain with the wrong password is refused with the OS status.
    kc.lock();
    let wrong = ocui_core::redact::SecretString::from("wrong-password".to_owned());
    assert_eq!(
        KeychainStore::in_file(kc.path(), &wrong).map(|_| ()),
        Err(KeychainOpenError::Os(-25293))
    );
    assert_eq!(
        KeychainStore::in_file(kc.path(), kc.password()).map(|_| ()),
        Ok(())
    );
}

#[test]
fn throwaway_keychain_stays_off_the_search_list() {
    let before = user_search_list();
    let kc = Throwaway::new();
    let after = user_search_list();
    assert_eq!(before, after);
    assert!(!after.contains(kc.path().to_str().unwrap()), "{after}");
}

#[test]
fn status_constants_match_security_framework_sys() {
    use security_framework_sys::base::{errSecAuthFailed, errSecDuplicateItem, errSecItemNotFound};
    assert_eq!(status::ITEM_NOT_FOUND, errSecItemNotFound);
    assert_eq!(status::AUTH_FAILED, errSecAuthFailed);
    assert_eq!(status::DUPLICATE_ITEM, errSecDuplicateItem);
}

#[allow(
    clippy::unwrap_used,
    reason = "test fixture: a bad literal is a failed test"
)]
fn ck(v: &str) -> SessionCookie {
    SessionCookie::from_bytes(v.as_bytes()).unwrap()
}

/// Task 008 T14 (AC3): a second `set_cookie` replaces the first; one item with the exact
/// service, account and label.
#[test]
fn cookie_set_twice_one_item_exact_attributes() {
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    on_worker(|| {
        store.set_cookie(a, &ck("A")).unwrap();
        store.set_cookie(a, &ck("MRHSession=b; F5_ST=c")).unwrap();
    });
    let items = kc.items(KEYCHAIN_SERVICE);
    assert_eq!(items.len(), 1, "one item, not two");
    let item = &items[0];
    assert_eq!(item["svce"], "dev.ofsazib.openconnect-ui");
    assert_eq!(item["acct"], format!("{a}:-session-cookie"));
    assert_eq!(item["labl"], format!("OpenConnect UI session — {a}"));
    assert_eq!(
        kc.data(KEYCHAIN_SERVICE, &format!("{a}:-session-cookie"))
            .unwrap(),
        b"MRHSession=b; F5_ST=c"
    );
    on_worker(|| {
        assert_eq!(store.get_cookie(a), Ok(ck("MRHSession=b; F5_ST=c")));
        store.delete_cookie(a).unwrap();
        assert_eq!(store.get_cookie(a), Err(CredentialError::NotFound));
        assert_eq!(store.delete_cookie(a), Err(CredentialError::NotFound));
    });
}

/// Task 008 T15 (§4c): a new store over the same keychain (an Agent restart) reads the cookie.
#[test]
fn cookie_survives_a_new_store() {
    let kc = Throwaway::new();
    let a = id();
    let first = kc.store();
    on_worker(|| first.set_cookie(a, &ck("kept")).unwrap());
    drop(first);
    let second = kc.store();
    assert_eq!(on_worker(|| second.get_cookie(a)), Ok(ck("kept")));
}

/// Task 008 T16, T13: stored bytes that break the cookie rule are `InvalidCookie`, with no value
/// in the error; password calls for the username `session-cookie` never reach the cookie item.
#[test]
fn stored_bad_cookie_bytes_are_invalid_cookie() {
    let kc = Throwaway::new();
    let store = kc.store();
    let (a, b) = (id(), id());
    kc.add_raw(
        KEYCHAIN_SERVICE,
        &format!("{a}:-session-cookie"),
        b" PLANTED-ck",
    );
    kc.add_raw(
        KEYCHAIN_SERVICE,
        &format!("{b}:-session-cookie"),
        &[0xff, b'P', b'L'],
    );
    on_worker(|| {
        let err = store.get_cookie(a).unwrap_err();
        assert_eq!(err, CredentialError::InvalidCookie(CookieRule::EdgeSpace));
        assert!(!format!("{err} {err:?}").contains("PLANTED"));
        assert_eq!(
            store.get_cookie(b),
            Err(CredentialError::InvalidCookie(CookieRule::ForbiddenByte))
        );
        store.set(a, &user("session-cookie"), &pw("pw")).unwrap();
        assert_eq!(read(&store, a, "session-cookie").unwrap(), "pw");
        store.delete(a, &user("session-cookie")).unwrap();
    });
    assert_eq!(
        kc.data(KEYCHAIN_SERVICE, &format!("{a}:-session-cookie"))
            .unwrap(),
        b" PLANTED-ck"
    );
}

/// Task 011 T55: `has_password` finds the password item of exactly this Profile and username;
/// a cookie item, another username or another Profile is not a password; an item whose bytes
/// break the password rule still counts as stored.
#[test]
fn has_password_items() {
    let kc = Throwaway::new();
    let store = kc.store();
    let (a, b) = (id(), id());
    on_worker(|| {
        assert_eq!(store.has_password(a, &user("alice")), Ok(false));
        store
            .set_cookie(a, &SessionCookie::from_bytes(b"ck").unwrap())
            .unwrap();
        assert_eq!(
            store.has_password(a, &user("alice")),
            Ok(false),
            "cookie only"
        );
        store.set(a, &user("alice"), &pw(PASSWORD)).unwrap();
        assert_eq!(store.has_password(a, &user("alice")), Ok(true));
        assert_eq!(store.has_password(a, &user("bob")), Ok(false));
        assert_eq!(store.has_password(b, &user("alice")), Ok(false));
    });
    kc.add_raw(KEYCHAIN_SERVICE, &format!("{b}:carol"), b"bad\nbytes");
    on_worker(|| {
        assert_eq!(store.has_password(b, &user("carol")), Ok(true));
        store.delete(a, &user("alice")).unwrap();
        assert_eq!(store.has_password(a, &user("alice")), Ok(false));
    });
}

/// The RFC 6238 SHA1 test key in base32 (`12345678901234567890`; a published test vector).
const RFC_B32: &str = concat!("GEZDGNBVGY3TQOJQ", "GEZDGNBVGY3TQOJQ");

/// Task 019 T23: the TOTP item: one item under `<id>:-totp` with its label, read back to the same
/// codes, found by `has_totp`, removed by `delete_totp` and by `delete_all_for_profile`; foreign
/// bytes under its account read as `InvalidTotp`.
#[test]
fn totp_item_one_account_and_delete_all() {
    use ocui_core::totp::{code_at, parse_input};
    let kc = Throwaway::new();
    let store = kc.store();
    let (a, b) = (id(), id());
    // The RFC 6238 SHA1 test key (`12345678901234567890`), public.
    let key = RFC_B32;
    let link = format!("otpauth://totp/x?secret={key}&algorithm=SHA256&digits=8");
    let want = code_at(&parse_input(&link).unwrap(), 41_152_263)
        .expose_secret()
        .to_owned();
    on_worker(|| {
        assert_eq!(store.has_totp(a), Ok(false));
        assert_eq!(store.get_totp(a).map(drop), Err(CredentialError::NotFound));
        store
            .set_totp(a, &parse_input("JBSWY3DPEHPK3PXP").unwrap())
            .unwrap();
        store.set_totp(a, &parse_input(&link).unwrap()).unwrap();
        store.set(a, &user("totp"), &pw("pw-of-user-totp")).unwrap();
    });
    let items = kc.items(KEYCHAIN_SERVICE);
    let totp_items: Vec<_> = items
        .iter()
        .filter(|i| i["acct"] == format!("{a}:-totp"))
        .collect();
    assert_eq!(totp_items.len(), 1, "one item, not two");
    assert_eq!(totp_items[0]["svce"], "dev.ofsazib.openconnect-ui");
    assert_eq!(totp_items[0]["labl"], format!("OpenConnect UI TOTP — {a}"));
    assert_eq!(
        String::from_utf8(kc.data(KEYCHAIN_SERVICE, &format!("{a}:-totp")).unwrap()).unwrap(),
        format!(r#"{{"v":1,"secret":"{key}","algorithm":"SHA256","digits":8}}"#)
    );
    on_worker(|| {
        let back = store.get_totp(a).unwrap();
        assert_eq!(code_at(&back, 41_152_263).expose_secret(), want);
        assert_eq!(store.has_totp(a), Ok(true));
        assert_eq!(read(&store, a, "totp").unwrap(), "pw-of-user-totp");
        assert_eq!(store.delete_totp(a), Ok(()));
        assert_eq!(store.delete_totp(a), Err(CredentialError::NotFound));
        assert_eq!(read(&store, a, "totp").unwrap(), "pw-of-user-totp");
        store.set_totp(a, &parse_input(key).unwrap()).unwrap();
        store.set_totp(b, &parse_input(key).unwrap()).unwrap();
        assert_eq!(store.delete_all_for_profile(a), Ok(2));
        assert_eq!(store.has_totp(a), Ok(false));
        assert_eq!(store.has_totp(b), Ok(true));
    });
    kc.add_raw(KEYCHAIN_SERVICE, &format!("{a}:-totp"), b"PLANTED not json");
    on_worker(|| {
        assert_eq!(
            store.get_totp(a).map(drop),
            Err(CredentialError::InvalidTotp)
        );
        assert_eq!(store.has_totp(a), Ok(true));
    });
}

/// Task 019 T25: TOTP calls log the op, the Profile id and the outcome; never the key or a code.
#[test]
fn totp_logs_carry_no_secret() {
    use ocui_core::totp::{code_at, counter_at, parse_input};
    let kc = Throwaway::new();
    let store = kc.store();
    let a = id();
    let key = "PLANTEDKEYQQQQQQ";
    let code = code_at(&parse_input(key).unwrap(), counter_at(1_234_567_890))
        .expose_secret()
        .to_owned();
    let text = on_worker(|| {
        let logs = capture_logs();
        store.set_totp(a, &parse_input(key).unwrap()).unwrap();
        let _ = store.get_totp(a).unwrap();
        let _ = store.has_totp(a);
        let _ = store.delete_totp(a);
        logs.text()
    });
    for op in ["set_totp", "get_totp", "has_totp", "delete_totp"] {
        assert!(text.contains(&format!("op=\"{op}\"")), "{op}: {text}");
    }
    assert!(text.contains(&a.to_string()));
    assert!(!text.contains("PLANTED") && !text.contains(&code), "{text}");
}
