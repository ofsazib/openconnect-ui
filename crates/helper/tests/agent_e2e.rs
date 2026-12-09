//! The real `agent --ping-helper` against the real Helper, run as a test launchd job (task
//! 030.01: the agent reaches the Helper only over XPC). The agent binary is the one built next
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

use common::helper_bin;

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

/// T38 (D7, task 030.01): the agent reaches a Helper run by launchd over its (test) Mach service.
#[test]
fn agent_ping_helper_over_xpc_prints_version() {
    let j = common::xpc::job(&[]);
    let home = tempfile::tempdir().unwrap();
    let out = agent(&home)
        .args(["--ping-helper", "--test-mach-service", &j.service])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&out.stderr),
        j.job.stderr()
    );
    // KF-020 (task 047): `env!` here is the helper crate's version, the one the Helper reports.
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("helper {}\n", env!("CARGO_PKG_VERSION"))
    );
}

/// T38: a Helper allowing another uid refuses the agent: exit 1 naming the service; the Helper's
/// log names the uid check.
#[test]
fn agent_ping_helper_refused_by_another_uid_exits_1() {
    let j = common::xpc::job_with(common::my_uid() + 1, &[], true);
    let home = tempfile::tempdir().unwrap();
    let out = agent(&home)
        .args([
            "--ping-helper",
            "--timeout-ms",
            "3000",
            "--test-mach-service",
            &j.service,
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stdout, b"");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.starts_with(&format!(
            "agent: cannot reach the Helper at {}: ",
            j.service
        )),
        "{err}"
    );
    assert!(
        j.job
            .wait_stderr("check=\"uid\"", std::time::Duration::from_secs(10)),
        "{}",
        j.job.stderr()
    );
}
