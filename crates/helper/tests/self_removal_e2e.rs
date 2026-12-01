//! Task 029.01 E2E-*: the real Helper with `--test-self-check-root <R>` (every self-check and
//! removal path under `R`, the test user as owner, `R/launchctl`, no start grace, a check every
//! 500 ms) as a test launchd job.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{Helper, WAIT, frame, read_reply, run_helper, send, send_raw};
use ocui_core::BUNDLE_ID;
use ocui_core::ipc::{IpcError, Reply, Request};
use ocui_core::self_removal::{RemovalPaths, Target, decode};
use ocui_test_support::fake_pf::FakePf;

const H: u64 = 3600;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

struct Root {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Root {
    /// A root with every target, a record naming `<root>/Apps/OpenConnect UI.app` (created when
    /// `app`), `missing_since` when given, and a logging `launchctl`.
    fn new(app: bool, missing_since: Option<u64>) -> Root {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let p = RemovalPaths::under(&root);
        let data = p.data_dir();
        fs::create_dir_all(&data).unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(p.path(Target::KillSwitchState), "x").unwrap();
        fs::create_dir_all(p.path(Target::Copy).join("bin")).unwrap();
        fs::write(p.path(Target::Copy).join("bin/openconnect"), "oc").unwrap();
        fs::create_dir_all(p.path(Target::Plist).parent().unwrap()).unwrap();
        fs::write(p.path(Target::Plist), "plist").unwrap();
        fs::write(p.path(Target::HelperBinary), "bin").unwrap();
        let app_path = root.join("Apps/OpenConnect UI.app");
        if app {
            fs::create_dir_all(&app_path).unwrap();
        }
        let mut text = format!(
            "app_path = {:?}\nbundle_id = \"{BUNDLE_ID}\"\n",
            app_path.to_str().unwrap()
        );
        if let Some(w) = missing_since {
            let _ = writeln!(text, "missing_since = {w}");
        }
        let rec = p.path(Target::InstalledBy);
        fs::write(&rec, text).unwrap();
        fs::set_permissions(&rec, fs::Permissions::from_mode(0o644)).unwrap();
        let launchctl = root.join("launchctl");
        fs::write(
            &launchctl,
            "#!/bin/bash\nprintf '%s\\n' \"$*\" >> \"$0.log\"\n",
        )
        .unwrap();
        fs::set_permissions(&launchctl, fs::Permissions::from_mode(0o755)).unwrap();
        Root { _tmp: tmp, root }
    }

    fn paths(&self) -> RemovalPaths {
        RemovalPaths::under(&self.root)
    }

    fn arg(&self) -> &str {
        self.root.to_str().unwrap()
    }

    /// Every file under the root with its bytes (directories as empty entries).
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                let m = fs::symlink_metadata(&p).unwrap();
                if m.is_dir() {
                    out.insert(p.clone(), Vec::new());
                    walk(&p, out);
                } else {
                    out.insert(p.clone(), fs::read(&p).unwrap_or_default());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.root, &mut out);
        out.remove(&self.root.join("launchctl.log"));
        out
    }

    fn all_gone(&self) -> bool {
        self.paths()
            .targets()
            .iter()
            .all(|(_, p)| fs::symlink_metadata(p).is_err())
    }

    fn missing_since(&self) -> Option<u64> {
        decode(&fs::read(self.paths().path(Target::InstalledBy)).unwrap())
            .unwrap()
            .missing_since
            .map(|w| w.0)
    }
}

fn start(root: &Root, extra: &[&str]) -> Helper {
    let mut args = vec!["--test-self-check-root", root.arg(), "--log-level", "debug"];
    args.extend_from_slice(extra);
    Helper::start(&args)
}

/// Waits until the Helper's stderr holds `needle` `n` times.
fn wait_count(h: &Helper, needle: &str, n: usize) {
    let end = Instant::now() + WAIT;
    while h.stderr().matches(needle).count() < n {
        assert!(Instant::now() < end, "{needle} x{n}: {}", h.stderr());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// E2E `xpc_removal_requests_are_unknown_commands` (AC4, §8b, §13.7, §9b 030.02): removal-like
/// commands get `UnknownCommand` and the connection closes; no file changes; a new connection
/// still answers `Ping`.
#[test]
fn xpc_removal_requests_are_unknown_commands() {
    let root = Root::new(true, None);
    let before = root.snapshot();
    let h = start(&root, &[]);
    wait_count(&h, "self_check_kept", 1);
    for name in [
        "SelfRemove",
        "Uninstall",
        "Remove",
        "RemoveHelper",
        "Bootout",
        "Zz02901Test",
    ] {
        let mut s = h.session();
        let body = serde_json::to_vec(&serde_json::json!({ "type": name })).unwrap();
        send_raw(&mut s, &frame(&body));
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::UnknownCommand
            }),
            "{name}"
        );
    }
    wait_count(&h, "self_check_kept", 3);
    assert_eq!(root.snapshot(), before);
    h.assert_serves();
}

/// E2E `env_and_flags_do_not_start_removal` (AC4, §13.7): an environment variable named for
/// removal changes nothing; a removal flag is refused with exit 2 before anything starts.
#[test]
fn env_and_flags_do_not_start_removal() {
    let root = Root::new(true, None);
    let before = root.snapshot();
    let uid = common::my_uid().to_string();
    let h = Helper::start_opts(
        &[
            "--allowed-uid",
            &uid,
            "--test-self-check-root",
            root.arg(),
            "--log-level",
            "debug",
        ],
        &[
            ("OCUI_SELF_REMOVE", std::ffi::OsStr::new("1")),
            ("ZZ_029_01_REMOVE", std::ffi::OsStr::new("now")),
        ],
        None,
    );
    wait_count(&h, "self_check_kept", 2);
    assert_eq!(root.snapshot(), before);
    h.assert_serves();
    for flag in ["--self-remove", "--uninstall"] {
        let (status, _) = run_helper(&[
            std::ffi::OsStr::new(flag),
            std::ffi::OsStr::new("--test-self-check-root"),
            std::ffi::OsStr::new(root.arg()),
        ]);
        assert_eq!(status.code(), Some(2), "{flag}");
    }
    assert_eq!(root.snapshot(), before);
}

/// E2E `killed_mid_removal_next_start_finishes` (AC6, §13.8) and `ready_before_any_check`
/// (F2): a root due for removal whose plist step already ran: the Helper prints `ready` (the
/// check runs after it), then removes the rest, spawns the bootout and exits 0.
#[test]
fn killed_mid_removal_next_start_finishes() {
    let root = Root::new(false, Some(now() - 25 * H));
    fs::remove_file(root.paths().path(Target::Plist)).unwrap();
    let h = start(&root, &[]);
    assert_eq!(h.wait_code(), Some(0), "{}", h.stderr());
    assert!(root.all_gone());
    assert!(h.stderr().contains("helper_self_removed"));
    let log = root.root.join("launchctl.log");
    let end = Instant::now() + WAIT;
    while !log.exists() {
        assert!(Instant::now() < end, "no bootout");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        format!("bootout system/{BUNDLE_ID}.helper\n")
    );
}

/// E2E `moved_app_running_keeps_the_helper` (F1, D14, AC3): the recorded path gone and the
/// timer 25 h old, but the app (a connected client) holds its subscription: the checks reset
/// the timer and nothing is removed.
#[test]
fn moved_app_running_keeps_the_helper() {
    let root = Root::new(true, None);
    let h = start(&root, &[]);
    wait_count(&h, "self_check_kept", 1);
    let mut s = h.session();
    send(&mut s, &Request::Subscribe {});
    assert!(matches!(
        read_reply(&mut s),
        Some(Reply::StateChanged { .. })
    ));
    // Moved away, and a timer as if it had been missing for 25 h.
    fs::remove_dir(root.root.join("Apps/OpenConnect UI.app")).unwrap();
    let rec = root.paths().path(Target::InstalledBy);
    let mut text = fs::read_to_string(&rec).unwrap();
    let _ = writeln!(text, "missing_since = {}", now() - 25 * H);
    fs::write(&rec, text).unwrap();
    wait_count(&h, "self_check_reset", 1);
    wait_count(&h, "self_check_kept", 3);
    assert_eq!(root.missing_since(), None);
    assert!(!root.all_gone());
    assert!(root.paths().path(Target::HelperBinary).exists());
    assert!(!h.stderr().contains("helper_self_removed"));
    drop(s);
}

/// E2E `deferred_removal_exits_1_and_keeps_files` (F3, D16): a root due for removal with a
/// kill switch whose `pfctl -F` fails: the Helper exits 1 after `ready` and keeps every file.
#[test]
fn deferred_removal_exits_1_and_keeps_files() {
    let root = Root::new(false, Some(now() - 25 * H));
    let before = root.snapshot();
    let pf = FakePf::new();
    pf.fail("F", true);
    let dir = pf.dir().to_str().unwrap().to_owned();
    let h = start(&root, &["--test-killswitch-dir", &dir]);
    assert_eq!(h.wait_code(), Some(1), "{}", h.stderr());
    assert!(h.stderr().contains("self_removal_deferred"));
    assert_eq!(root.snapshot(), before);
}

/// E2E `ready_before_any_check` (F2, D15; round 2 F2): `ready` comes first (the start waits
/// for it), a `Ping` sent right after it answers, and the stderr line `listening` (logged with
/// `ready`) precedes the first `self_check` line.
#[test]
fn ready_before_any_check() {
    let root = Root::new(true, None);
    let h = start(&root, &[]);
    h.assert_serves();
    wait_count(&h, "self_check_kept", 1);
    let err = h.stderr();
    let listening = err.find("listening").expect("listening logged");
    let first_check = err.find("self_check").expect("a check logged");
    assert!(listening < first_check, "{err}");
}
