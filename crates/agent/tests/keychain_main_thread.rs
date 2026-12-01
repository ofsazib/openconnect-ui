//! The adapter's main-thread debug check (task 004 §13 line 8; the cookie calls, task 008 §13
//! line 9), on the process's real main thread.
//!
//! `harness = false`: `main` speaks nextest's custom-harness protocol itself. `--list` prints
//! `main_thread_check: test` (nothing with `--ignored`) and touches no keychain; a positional
//! filter other than `main_thread_check` runs nothing; every other invocation (nextest's
//! `main_thread_check --exact --nocapture`, plain `cargo test`) runs the check and exits 0 on
//! pass, 1 on failure. Release builds have no check: the test prints a skip line and passes.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test binary without the libtest harness: clippy.toml's test allowances don't reach it"
)]

#[cfg(target_os = "macos")]
#[path = "support/throwaway.rs"]
mod throwaway;

/// One adapter call under test.
#[cfg(target_os = "macos")]
type Call<'a> = Box<dyn Fn() + 'a>;

const NAME: &str = "main_thread_check";

fn main() {
    // The test runner's own protocol flags, not a security decision.
    // nosemgrep: rust.lang.security.args.args
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            println!("{NAME}: test");
        }
        return;
    }
    if args.iter().any(|a| !a.starts_with('-') && a != NAME) {
        return;
    }
    if let Err(why) = check() {
        eprintln!("{NAME}: FAILED: {why}");
        std::process::exit(1);
    }
    println!("{NAME}: ok");
}

#[cfg(not(target_os = "macos"))]
fn check() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn check() -> Result<(), String> {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use objc2::MainThreadMarker;
    use ocui_core::credentials::{CredentialError, CredentialStore, Password, SessionCookie};
    use ocui_core::profile::{ProfileId, Username};
    use ocui_core::redact::SecretString;

    if !cfg!(debug_assertions) {
        println!("{NAME}: skipped (release build has no main-thread check)");
        return Ok(());
    }
    if MainThreadMarker::new().is_none() {
        return Err("not on the main thread".to_owned());
    }
    let kc = throwaway::Throwaway::new();
    let store = kc.store();
    let id = ProfileId::new_v4();
    let alice = Username::try_from("alice").map_err(|e| e.to_string())?;
    let pw = Password::parse(SecretString::from("pw".to_owned())).map_err(|e| e.to_string())?;

    std::panic::set_hook(Box::new(|_| {}));
    let cookie = SessionCookie::from_bytes(b"ck").map_err(|e| e.to_string())?;
    let calls: [(&str, Call<'_>); 7] = [
        ("get", Box::new(|| drop(store.get(id, &alice)))),
        (
            "set",
            Box::new(|| {
                let _ = store.set(id, &alice, &pw);
            }),
        ),
        (
            "delete",
            Box::new(|| {
                let _ = store.delete(id, &alice);
            }),
        ),
        (
            "delete_all",
            Box::new(|| {
                let _ = store.delete_all_for_profile(id);
            }),
        ),
        ("get_cookie", Box::new(|| drop(store.get_cookie(id)))),
        (
            "set_cookie",
            Box::new(|| {
                let _ = store.set_cookie(id, &cookie);
            }),
        ),
        (
            "delete_cookie",
            Box::new(|| {
                let _ = store.delete_cookie(id);
            }),
        ),
    ];
    for (op, call) in &calls {
        let payload = match catch_unwind(AssertUnwindSafe(call)) {
            Ok(()) => return Err(format!("{op} did not panic on the main thread")),
            Err(p) => p,
        };
        let msg = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        if !msg.contains("Keychain call on the main thread") {
            return Err(format!("{op}: wrong panic message"));
        }
    }
    let _ = std::panic::take_hook();

    let worker = throwaway::on_worker(|| {
        (
            store.get(id, &alice).map(drop),
            store.set(id, &alice, &pw),
            store.delete(id, &alice),
            store.delete_all_for_profile(id),
        )
    });
    if worker != (Err(CredentialError::NotFound), Ok(()), Ok(()), Ok(0)) {
        return Err(format!("worker results: {worker:?}"));
    }
    let cookies = throwaway::on_worker(|| {
        (
            store.get_cookie(id).map(drop),
            store.set_cookie(id, &cookie),
            store.delete_cookie(id),
        )
    });
    if cookies != (Err(CredentialError::NotFound), Ok(()), Ok(())) {
        return Err(format!("worker cookie results: {cookies:?}"));
    }
    Ok(())
}
