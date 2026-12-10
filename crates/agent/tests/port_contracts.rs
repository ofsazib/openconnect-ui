//! Task 051 contract tests C1 and C2 (AC3): the macOS adapters of the `CredentialStore` and
//! `HelperLink` ports, run through the port, give the same results as before the move.
//!
//! C1 runs one script through `&dyn CredentialStore` on the Keychain adapter over a throwaway
//! keychain file A and on the in-memory fake, and compares the outcomes. The service stays the
//! bundle id (task 051 §4c), so C1 also proves the adapter touches only its own file: a second
//! throwaway keychain B with planted items of the same service keeps them byte for byte. C2 pings
//! the real Helper, run as a test launchd job, over XPC; like `xpc_helper_e2e.rs` it needs a login
//! session's launchd domain and fails (does not skip) without one.

#![forbid(unsafe_code)]
#![cfg(target_os = "macos")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/throwaway.rs"]
mod throwaway;

use std::path::PathBuf;
use std::time::Duration;

use agent::runtime::helper_client::ping;
use agent::runtime::link::HelperEndpoint;
use ocui_core::credentials::{
    CredentialError, CredentialStore, KEYCHAIN_SERVICE, MemoryCredentialStore, SessionCookie,
};
use ocui_core::ipc::Version;
use ocui_core::profile::ProfileId;
use ocui_core::redact::ExposeSecret;
use ocui_test_support::launchd::{LaunchdJob, unique_service};
use throwaway::{Throwaway, on_worker, pw, user};

const PLANTED_PW: &str = "PLANTED-pw-051";
const PLANTED_COOKIE: &str = "PLANTED-cookie-051";
const TOTP_KEY: &str = "JBSWY3DPEHPK3PXP";

/// One script through the port; each step's outcome, as text (no secret in it: the read values
/// are compared to the planted ones and recorded as `same` / `different`).
fn script(store: &dyn CredentialStore, id: ProfileId) -> Vec<String> {
    let u = user("alice");
    let cookie = SessionCookie::from_bytes(PLANTED_COOKIE.as_bytes()).unwrap();
    let totp = ocui_core::totp::parse_input(TOTP_KEY).unwrap();
    let mut out = Vec::new();
    out.push(format!("get missing: {:?}", store.get(id, &u).map(|_| ())));
    out.push(format!("has missing: {:?}", store.has_password(id, &u)));
    out.push(format!("set: {:?}", store.set(id, &u, &pw("first"))));
    out.push(format!(
        "set again: {:?}",
        store.set(id, &u, &pw(PLANTED_PW))
    ));
    out.push(format!(
        "get: {:?}",
        store.get(id, &u).map(|p| p.expose_secret() == PLANTED_PW)
    ));
    out.push(format!("has: {:?}", store.has_password(id, &u)));
    out.push(format!("set cookie: {:?}", store.set_cookie(id, &cookie)));
    out.push(format!(
        "get cookie: {:?}",
        store.get_cookie(id).map(|c| c == cookie)
    ));
    out.push(format!("set totp: {:?}", store.set_totp(id, &totp)));
    out.push(format!("has totp: {:?}", store.has_totp(id)));
    out.push(format!(
        "get totp: {:?}",
        store.get_totp(id).map(|t| format!("{t:?}"))
    ));
    out.push(format!(
        "delete all for profile: {:?}",
        store.delete_all_for_profile(id)
    ));
    out.push(format!("get after: {:?}", store.get(id, &u).map(|_| ())));
    out.push(format!("set before all: {:?}", store.set(id, &u, &pw("x"))));
    out.push(format!("delete all items: {:?}", store.delete_all_items()));
    out.push(format!(
        "delete all items again: {:?}",
        store.delete_all_items()
    ));
    out
}

/// C1 (AC3): the Keychain adapter through the port gives the fake's outcomes.
#[test]
fn credential_store_contract_matches_the_fake() {
    let id = ProfileId::new_v4();
    let fake = MemoryCredentialStore::new();
    let want = script(&fake, id);
    assert_eq!(
        want[0],
        format!("get missing: {:?}", Err::<(), _>(CredentialError::NotFound))
    );
    assert_eq!(want[11], "delete all for profile: Ok(3)");
    assert_eq!(want[14], "delete all items: Ok(1)");
    assert_eq!(want[15], "delete all items again: Ok(0)");
    let a = Throwaway::new();
    let store = a.store();
    let got = on_worker(|| script(&store, id));
    assert_eq!(got, want);
}

/// C1 scoping (F4): the whole script on keychain A leaves keychain B, with items of the same
/// service and Profile id, byte for byte as planted.
#[test]
fn contract_touches_only_its_keychain_file() {
    let id = ProfileId::new_v4();
    let b = Throwaway::new();
    let planted = [
        (format!("{id}:alice"), b"b-password".to_vec()),
        (format!("{id}:-session-cookie"), b"b-cookie".to_vec()),
        (format!("{id}:-totp"), b"b-totp".to_vec()),
        ("not-a-profile-account".to_owned(), b"b-other".to_vec()),
    ];
    for (account, data) in &planted {
        b.add_raw(KEYCHAIN_SERVICE, account, data);
    }
    let a = Throwaway::new();
    let store = a.store();
    let _ = on_worker(|| script(&store, id));
    assert_eq!(b.items(KEYCHAIN_SERVICE).len(), planted.len());
    for (account, data) in &planted {
        assert_eq!(
            b.data(KEYCHAIN_SERVICE, account).as_ref(),
            Some(data),
            "{account}"
        );
    }
    assert_eq!(a.items(KEYCHAIN_SERVICE).len(), 0);
}

/// §13 Secrets: the port's value types read back from the Keychain adapter print redacted.
#[test]
fn port_value_types_debug_redacted() {
    let id = ProfileId::new_v4();
    let a = Throwaway::new();
    let store = a.store();
    let texts = on_worker(|| {
        let u = user("alice");
        store.set(id, &u, &pw(PLANTED_PW)).unwrap();
        store
            .set_cookie(
                id,
                &SessionCookie::from_bytes(PLANTED_COOKIE.as_bytes()).unwrap(),
            )
            .unwrap();
        store
            .set_totp(id, &ocui_core::totp::parse_input(TOTP_KEY).unwrap())
            .unwrap();
        [
            format!("{:?}", store.get(id, &u).unwrap()),
            format!("{:?}", store.get_cookie(id).unwrap()),
            format!("{:?}", store.get_totp(id).unwrap()),
        ]
    });
    assert_eq!(
        texts,
        [
            "Password([REDACTED])",
            "SessionCookie([REDACTED])",
            "TotpSecret([REDACTED])"
        ]
    );
    for t in &texts {
        assert!(!t.contains("PLANTED") && !t.contains(TOTP_KEY), "{t}");
    }
}

fn helper_bin() -> PathBuf {
    let path = std::path::Path::new(env!("CARGO_BIN_EXE_agent")).with_file_name("helper");
    assert!(
        path.exists(),
        "{} is missing: run the tests with --workspace",
        path.display()
    );
    path
}

fn uid() -> String {
    let out = std::process::Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// C2 (AC3): `HelperEndpoint::test_service` → the `HelperLink` (`Connector`) of the libxpc
/// adapter → `Hello`, `Ping` → `Pong` with the Helper's version.
#[tokio::test(flavor = "multi_thread")]
async fn helper_link_pings_the_test_helper_over_xpc() {
    let service = unique_service(ocui_core::BUNDLE_ID);
    let uid = uid();
    let args = [
        "--allowed-uid",
        uid.as_str(),
        "--test-mach-service",
        service.as_str(),
    ];
    let _job = LaunchdJob::start(ocui_core::BUNDLE_ID, &helper_bin(), &args, &service, true);
    let endpoint = HelperEndpoint::test_service(service.parse().unwrap());
    assert_eq!(endpoint.name(), service);
    let version = ping(&endpoint, Duration::from_secs(15)).await.unwrap();
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION").parse::<Version>().unwrap()
    );
}
