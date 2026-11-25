//! The Keychain adapter against a throwaway keychain file (task 004 §13). Every adapter call runs
//! on a worker thread; no test touches the login keychain.

#![cfg(target_os = "macos")]

#[path = "support/throwaway.rs"]
mod throwaway;

use std::fmt::Write as _;
use std::sync::Barrier;

use agent::KeychainStore;
use ocui_core::credentials::{
    CredentialError, CredentialStore, KEYCHAIN_SERVICE, PasswordRule, status,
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
        assert_eq!(store.delete_all_for_profile(a), Ok(3));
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
