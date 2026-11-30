//! Task 030 through the `helper` binary (this checkout's dev build: an empty team id): no flag
//! turns the signature check off (T13), the dev build logs its one line and serves on the uid check
//! (T18), and `--version` prints the line `packaging/check-release.sh` reads (T40).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use common::{Helper, helper_bin, run_helper};

/// T13 (AC4 flag, §8b): each disable-looking flag is an unknown flag (exit 2), nothing is bound.
#[test]
fn runtime_disable_flags_are_refused() {
    for flag in [
        "--no-codesign",
        "--no-signature-check",
        "--codesign=off",
        "--skip-codesign",
        "--dev-build",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("h.sock");
        let (status, err) =
            run_helper(&[OsStr::new("--socket"), socket.as_os_str(), OsStr::new(flag)]);
        assert_eq!(status.code(), Some(2), "{flag}: {err}");
        assert!(err.contains("unexpected argument"), "{flag}: {err}");
        assert!(!socket.exists(), "{flag}: a socket was bound");
    }
}

/// T18 (AC4 dev build, binary half): the line is logged once, and same-uid peers are served on
/// the uid check alone.
#[test]
fn dev_binary_logs_disabled_once() {
    let helper = Helper::start(&[]);
    helper.assert_serves();
    helper.assert_serves();
    let text = helper.stderr_with("pong");
    assert_eq!(
        text.matches("signature check disabled: dev build").count(),
        1,
        "{text}"
    );
}

/// T40 (D6): the real `--version` line, and the item-14 parser of `packaging/lib.sh` reads it as
/// a dev build.
#[test]
fn version_line_names_the_team() {
    let out = Command::new(helper_bin())
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let line = String::from_utf8(out.stdout).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(line, format!("helper {version} (team-id none)\n"));
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/lib.sh");
    let parsed = Command::new("/bin/bash")
        .arg("-c")
        .arg(". \"$1\"; helper_team_line \"$2\" \"$3\"")
        .arg("bash")
        .arg(&lib)
        .arg(line.trim_end_matches('\n'))
        .arg(version)
        .output()
        .unwrap();
    assert_eq!(parsed.status.code(), Some(0));
    assert_eq!(String::from_utf8(parsed.stdout).unwrap(), "none\n");
}
