//! The real `agent --ping-helper` against the real Helper. The agent binary is the one built next
//! to this crate's `helper` (`cargo nextest run --workspace` builds both; `test-related` selects
//! this crate whenever `agent` changes through `test-uses-bins`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::path::PathBuf;
use std::process::Command;

use common::{Helper, helper_bin};

/// The agent with `HOME` set to a fresh temp dir, so its log files never go to the real
/// `~/Library/Logs`.
fn agent(home: &tempfile::TempDir) -> Command {
    let mut cmd = Command::new(agent_bin());
    cmd.env("HOME", home.path());
    cmd
}

fn agent_bin() -> PathBuf {
    let path = std::path::Path::new(helper_bin()).with_file_name("agent");
    assert!(
        path.exists(),
        "{} is missing: run the tests with --workspace so the agent binary is built",
        path.display()
    );
    path
}

#[test]
fn agent_ping_helper_prints_version_and_exits_0() {
    let helper = Helper::start(&[]);
    let home = tempfile::tempdir().unwrap();
    let out = agent(&home)
        .arg("--ping-helper")
        .arg("--socket")
        .arg(&helper.socket)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "helper 0.1.0\n");
}

#[test]
fn agent_ping_helper_refused_by_another_uid_exits_1() {
    let other = (common::my_uid() + 1).to_string();
    let helper = Helper::start_raw(&["--allowed-uid", &other]);
    let home = tempfile::tempdir().unwrap();
    let out = agent(&home)
        .arg("--ping-helper")
        .arg("--socket")
        .arg(&helper.socket)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stdout, b"");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("PeerRejected"), "{err}");
}
