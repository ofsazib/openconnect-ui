//! Task 036 T-E1 (AC2, AC5): the `ocui` binary against the real Helper run as a test launchd job
//! (a unique test Mach service, `ocui_test_support::launchd`) over XPC: `status --json` reports
//! `Idle` with no Agent running, `disconnect` without the Agent reaches the Helper (`not
//! connected`), and right after the Helper's job is booted out (launchd may still be tearing it
//! down) `status` exits 4 (task 036.02). Needs a login session's launchd domain and a debug build
//! (`--test-mach-service`).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use ocui_test_support::launchd::{LaunchdJob, unique_service};

const WAIT: Duration = Duration::from_secs(15);

fn helper_bin() -> PathBuf {
    let path = Path::new(env!("CARGO_BIN_EXE_ocui")).with_file_name("helper");
    assert!(
        path.exists(),
        "{} is missing: run the tests with --workspace",
        path.display()
    );
    path
}

fn ocui(service: &str, socket: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ocui"))
        .args(["--test-mach-service", service])
        .args(["--test-agent-socket", socket.to_str().unwrap()])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn status_and_disconnect_reach_the_real_helper_over_xpc() {
    if !cfg!(debug_assertions) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let service = unique_service(ocui_core::BUNDLE_ID);
    let uid = nix::unistd::geteuid().as_raw().to_string();
    let args = [
        "--allowed-uid",
        uid.as_str(),
        "--test-mach-service",
        service.as_str(),
    ];
    let job = LaunchdJob::start(ocui_core::BUNDLE_ID, &helper_bin(), &args, &service, true);
    assert!(job.wait_running(true, WAIT));
    let no_agent = dir.path().join("agent.sock");

    let out = ocui(&service, &no_agent, &["status", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["state"], "Idle");
    assert_eq!(v["profile_id"], serde_json::Value::Null);

    let out = ocui(&service, &no_agent, &["disconnect"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "Not connected\n");

    drop(job);
    let out = ocui(&service, &no_agent, &["status"]);
    assert_eq!(
        out.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "ocui: the Helper is not running\n"
    );
}
