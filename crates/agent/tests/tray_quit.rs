//! The real menu-bar loop: `agent --self-test-quit` creates the menu-bar item after the loop
//! starts, then quits through the same menu-event path a click on "Quit" takes. Needs a logged-in
//! GUI session (`WindowServer`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn agent_quits_from_its_tray_menu_with_status_0() {
    // The Agent opens its Profile store under HOME at start-up: keep it off the real home.
    let home = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent"))
        .arg("--self-test-quit")
        .env("HOME", home.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > end {
            child.kill().unwrap();
            panic!("the agent did not quit within 30 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "tray-ready\n");
}
