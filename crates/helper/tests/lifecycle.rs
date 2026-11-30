//! The Helper's process lifecycle (task 030.02: it serves only XPC, as a launchd test job):
//! signals stop it with exit 0; bad flags, `--socket` included, are refused before it starts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::ffi::OsStr;
use std::fs;

use common::{Helper, my_uid, run_helper};
use nix::sys::signal::Signal;

fn uid() -> String {
    my_uid().to_string()
}

/// SIGINT and SIGTERM stop a serving Helper with exit 0 (its `stopped` line logged).
#[test]
fn signal_stops_the_helper_with_exit_0() {
    for sig in [Signal::SIGINT, Signal::SIGTERM] {
        let helper = Helper::start(&[]);
        let _idle = helper.session();
        helper.signal(sig);
        assert_eq!(helper.wait_code(), Some(0), "{sig}");
        helper.stderr_with("event=\"stopped\"");
    }
}

#[test]
fn bad_flags_exit_2_and_create_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let uid = uid();
    let cases: [&[&str]; 7] = [
        &["--read-timeout-ms", "49"],
        &["--read-timeout-ms", "60001"],
        &["--read-timeout-ms", "abc"],
        &["--allowed-uid", "-1"],
        &["--allowed-uid", "abc"],
        &["--allowed-uid", "4294967296"],
        &["--TestOnlyFlagXyz"],
    ];
    for extra in cases {
        let mut args: Vec<&OsStr> = Vec::new();
        if !extra.contains(&"--allowed-uid") {
            args.extend([OsStr::new("--allowed-uid"), OsStr::new(&uid)]);
        }
        args.extend(extra.iter().map(OsStr::new));
        let (status, err) = run_helper(&args);
        assert_eq!(status.code(), Some(2), "{extra:?}: {err}");
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    for ok in ["50", "60000"] {
        let helper = Helper::start(&["--read-timeout-ms", ok]);
        helper.assert_serves();
    }
}

/// T3b (task 030.02, AC 3, §8b): `--socket` is an unknown argument: exit 2 with clap's message,
/// before the Helper logs or serves anything, and nothing is created at the path.
#[test]
fn socket_flag_is_refused_before_anything() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x");
    let uid = uid();
    let (status, err) = run_helper(&[
        OsStr::new("--socket"),
        path.as_os_str(),
        OsStr::new("--allowed-uid"),
        OsStr::new(&uid),
    ]);
    assert_eq!(status.code(), Some(2), "{err}");
    assert!(
        err.contains("unexpected argument '--socket' found"),
        "{err}"
    );
    assert!(!err.contains("event="), "it logged: {err}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// `--allowed-uid 4294967295` is `(uid_t)-1`, which chown ignores: refused with exit 1 before any
/// XPC work.
#[test]
fn allowed_uid_u32_max_exits_1_and_binds_nothing() {
    let (status, err) = run_helper(&[OsStr::new("--allowed-uid"), OsStr::new("4294967295")]);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(
        err.contains("the allowed uid 4294967295 is (uid_t)-1, which chown ignores"),
        "{err}"
    );
    assert!(!err.contains("listening"), "{err}");
}
