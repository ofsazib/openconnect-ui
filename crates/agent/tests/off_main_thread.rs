//! Task 009 T42 (AC10): in debug builds the Helper socket and the lazily opened Keychain store
//! panic when called on the process's real main thread; task 011 T57 adds the Settings worker's
//! Profile store calls and `has_password`; task 021 T28 adds the login-item adapter's `status`
//! (the one call that changes nothing if the check were missing); task 033 T61 adds `add_many`
//! and the import read.
//!
//! `harness = false`: `main` speaks nextest's custom-harness protocol itself. `--list` prints
//! `off_main_thread_check: test` (nothing with `--ignored`); a positional filter other than
//! `off_main_thread_check` runs nothing; every other invocation runs the check and exits 0 on
//! pass, 1 on failure. Release builds have no check: the test prints a skip line and passes.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test binary without the libtest harness: clippy.toml's test allowances don't reach it"
)]

const NAME: &str = "off_main_thread_check";

/// One Settings-store call of the T57 table.
#[cfg(target_os = "macos")]
type StoreCall<'a> = Box<dyn FnOnce(&mut agent::runtime::settings_worker::StoreRepo) + 'a>;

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
fn panic_message(f: impl FnOnce()) -> Option<String> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let payload = catch_unwind(AssertUnwindSafe(f)).err()?;
    Some(
        payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default(),
    )
}

/// Case `import read` (task 033 T61): the worker's file read of an import source panics on the
/// main thread.
#[cfg(target_os = "macos")]
fn check_import_read() -> Result<(), String> {
    use agent::runtime::settings_worker::read_import;
    use ocui_core::import::{ImportSource, PastedText};
    let source = ImportSource::Text(PastedText::new("openconnect vpn.example.com"));
    let msg = panic_message(|| drop(read_import(&source))).ok_or("import read: no panic")?;
    if !msg.contains("import read on the main thread") {
        return Err(format!("import read: wrong panic message {msg:?}"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[allow(
    clippy::too_many_lines,
    reason = "one block per main-thread case, run in order on the one main thread"
)]
fn check() -> Result<(), String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use agent::runtime::helper_client;
    use agent::runtime::lazy_store::LazyStore;
    use objc2::MainThreadMarker;
    use ocui_core::credentials::{CredentialStore, MemoryCredentialStore};
    use ocui_core::ipc::SocketPath;
    use ocui_core::profile::{ProfileId, Username};

    if !cfg!(debug_assertions) {
        println!("{NAME}: skipped (release build has no main-thread check)");
        return Ok(());
    }
    if MainThreadMarker::new().is_none() {
        return Err("not on the main thread".to_owned());
    }
    std::panic::set_hook(Box::new(|_| {}));

    // Case `socket`: the future runs on this (main) thread under a current-thread runtime.
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let socket: SocketPath = dir
        .path()
        .join("none.sock")
        .to_str()
        .ok_or("path")?
        .parse()
        .map_err(|_| "socket path")?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let msg = panic_message(|| {
        let _ = rt.block_on(helper_client::ping(&socket, Duration::from_secs(5)));
    })
    .ok_or("socket: no panic on the main thread")?;
    if !msg.contains("helper socket on the main thread") {
        return Err(format!("socket: wrong panic message {msg:?}"));
    }

    // Case `lazy_store`: the opener is never reached.
    let opened = AtomicUsize::new(0);
    let lazy = LazyStore::new(|| {
        opened.fetch_add(1, Ordering::SeqCst);
        Ok(MemoryCredentialStore::new())
    });
    let id = ProfileId::new_v4();
    let user = Username::try_from("u").map_err(|e| e.to_string())?;
    let msg = panic_message(|| drop(lazy.get(id, &user))).ok_or("lazy_store: no panic")?;
    if !msg.contains("keychain on the main thread") {
        return Err(format!("lazy_store: wrong panic message {msg:?}"));
    }
    if opened.load(Ordering::SeqCst) != 0 {
        return Err("lazy_store: opener ran on the main thread".to_owned());
    }
    // Task 011 T57: `has_password` too.
    let msg = panic_message(|| {
        let _ = lazy.has_password(id, &user);
    })
    .ok_or("lazy_store has_password: no panic")?;
    if !msg.contains("keychain on the main thread") {
        return Err(format!(
            "lazy_store has_password: wrong panic message {msg:?}"
        ));
    }

    // Case `settings store` (task 011 T57): each Profile store call of the Settings worker.
    {
        use agent::runtime::settings_worker::{ProfileRepo, StoreRepo};
        use ocui_core::profile::{ProfileInput, ProfileStore};
        let store_dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut repo = StoreRepo(ProfileStore::open(store_dir.path()));
        let input = ProfileInput::default();
        let calls: Vec<(&str, StoreCall<'_>)> = vec![
            ("reload", Box::new(|r| drop(r.reload()))),
            ("list", Box::new(|r| drop(r.list()))),
            ("read_only", Box::new(|r| drop(r.read_only()))),
            ("add", Box::new(|r| drop(r.add(&input)))),
            ("update", Box::new(|r| drop(r.update(id, &input)))),
            ("delete", Box::new(|r| drop(r.delete(id)))),
            ("duplicate", Box::new(|r| drop(r.duplicate(id)))),
            (
                "add_many",
                Box::new(|r| drop(r.add_many(std::slice::from_ref(&input)))),
            ),
        ];
        for (name, f) in calls {
            let msg = panic_message(|| f(&mut repo)).ok_or(format!("store {name}: no panic"))?;
            if !msg.contains("profile store on the main thread") {
                return Err(format!("store {name}: wrong panic message {msg:?}"));
            }
        }
    }
    check_import_read()?;
    // Case `login item` (task 021 T28): `MacLoginItem::status` panics before any OS call.
    {
        use ocui_core::login_item::LoginItem as _;
        let msg = panic_message(|| {
            let _ = agent::MacLoginItem.status();
        })
        .ok_or("login item: no panic on the main thread")?;
        if !msg.contains("login item on the main thread") {
            return Err(format!("login item: wrong panic message {msg:?}"));
        }
    }
    let _ = std::panic::take_hook();

    // Off the main thread both work.
    let worker = std::thread::scope(|s| s.spawn(|| lazy.get(id, &user).is_err()).join())
        .map_err(|_| "worker panicked")?;
    if !worker || opened.load(Ordering::SeqCst) != 1 {
        return Err("lazy_store: worker call did not open the store".to_owned());
    }
    Ok(())
}
