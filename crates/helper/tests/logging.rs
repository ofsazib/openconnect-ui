//! The Helper's logging when not root (as in every test): stderr only, no file, the level from
//! `--log-level` and never from `RUST_LOG`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::ffi::OsStr;
use std::fs;
use std::process::{Command, Stdio};

use common::{Helper, helper_bin, my_uid, wait_with_deadline};

/// Starts a Helper job with `HOME` and its working directory set to `home`, `RUST_LOG` as given
/// (else unset in the job's plist), plus `extra`; stops it with SIGTERM and returns its stderr.
fn run_and_stop(home: &tempfile::TempDir, rust_log: Option<&str>, extra: &[&str]) -> String {
    let uid = my_uid().to_string();
    let mut args = vec!["--allowed-uid", uid.as_str()];
    args.extend_from_slice(extra);
    let mut env: Vec<(&str, &OsStr)> = vec![("HOME", home.path().as_os_str())];
    if let Some(v) = rust_log {
        env.push(("RUST_LOG", OsStr::new(v)));
    }
    let helper = Helper::start_opts(&args, &env, Some(home.path()));
    helper.stderr_with("event=\"listening\"");
    helper.signal(nix::sys::signal::Signal::SIGTERM);
    assert_eq!(helper.wait_code(), Some(0));
    helper.stderr_with("event=\"stopped\"")
}

#[test]
fn helper_not_root_logs_to_stderr_and_creates_no_file() {
    let home = tempfile::tempdir().unwrap();
    let err = run_and_stop(&home, None, &[]);
    assert!(err.contains("event=\"started\""), "{err}");
    assert!(!err.contains("log_dir_unusable"), "{err}");
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn helper_level_and_rust_log() {
    let home = tempfile::tempdir().unwrap();
    let err = run_and_stop(&home, Some("trace"), &[]);
    assert!(err.contains("event=\"started\""), "{err}");
    assert!(!err.contains("event=\"log_level\""), "{err}");

    let err = run_and_stop(&home, None, &["--log-level", "debug"]);
    assert!(err.contains("event=\"log_level\" level=debug"), "{err}");
}

#[test]
fn bad_log_level_exits_2_and_binds_nothing() {
    for bad in ["INFO", "verbose", ""] {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(helper_bin())
            .current_dir(dir.path())
            .args(["--log-level", bad])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        assert_eq!(wait_with_deadline(&mut child).code(), Some(2), "{bad:?}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "{bad:?}");
    }
}
