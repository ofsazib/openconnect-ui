//! The real menu-bar loop: `agent --self-test-quit` creates the menu-bar item after the loop
//! starts (here on the first Helper answer: no Helper serves the test Mach service) within 1 s
//! of spawn, logs `tray_created`, then quits through the same menu-event path a click on "Quit"
//! takes. `--self-test-popover` (task 043.01) also opens the popover by two `Activate`s and
//! checks it is still open, inside the primary screen's visible area, 1 s later.
//! `--self-test-tray-place` (task 043.02) prints the item's place at its one check, 500 ms after
//! it is made (`tray-place on-bar=<yes|no|unknown>`), then quits; a run killed with SIGKILL
//! before that check is followed by a relaunch in the same `HOME`.
//! `--test-tray-fail` (`test-connector` builds) makes the item's build fail: `tray_failed` and
//! exit status 1. Needs a logged-in GUI session (`WindowServer`) and a debug build
//! (`--test-mach-service` is debug-only).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::io::{BufRead as _, BufReader, Read as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The agent with a temp `HOME` (the Profile store and the logs never touch the real home) and a
/// Mach service nothing registers (an installed Helper is never asked), plus `extra`.
fn spawn_agent(home: &Path, extra: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .env("HOME", home)
        .arg("--test-mach-service")
        .arg(format!(
            "{}.test.absent.{}",
            ocui_core::BUNDLE_ID,
            std::process::id()
        ))
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Waits at most 30 s for `child` to end; kills it and fails past that.
fn wait_30s(child: &mut Child) -> std::process::ExitStatus {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() > end {
            child.kill().unwrap();
            panic!("the agent did not end within 30 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every line of the agent's log files under `home`.
fn agent_log(home: &Path) -> String {
    let dir = home.join("Library/Logs").join(ocui_core::BUNDLE_ID);
    let mut all = String::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        all.push_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap());
    }
    all
}

#[test]
fn agent_quits_from_its_tray_menu_with_status_0() {
    let home = tempfile::tempdir().unwrap();
    // The first exec of a freshly built binary waits on macOS's scan of it (measured 1.5 s
    // before `main` runs, then 0.09 s to `tray-ready` on the next run): one `--version` run takes
    // that wait, so the bound below times the app's own launch.
    let warm = Command::new(env!("CARGO_BIN_EXE_agent"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(warm.status.success());
    let spawned_at = Instant::now();
    let mut child = spawn_agent(home.path(), &["--self-test-quit"]);
    // Each stdout line with the instant it was read (task 043.01 F2: AC 1's "within 1 s").
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let _ = tx.send((line.unwrap(), Instant::now()));
        }
    });
    let status = wait_30s(&mut child);
    reader.join().unwrap();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert_eq!(status.code(), Some(0), "{stderr}");
    let lines: Vec<(String, Instant)> = rx.try_iter().collect();
    let texts: Vec<&str> = lines.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(texts, ["tray-ready"]);
    let took = lines[0].1 - spawned_at;
    assert!(took < Duration::from_secs(1), "tray-ready after {took:?}");
    // Task 043.01 D5: the item's creation is logged; task 043.02 AC 1: with the fixed autosave
    // name, as `AppKit`'s `NSStatusItem` holds it.
    let log = agent_log(home.path());
    assert!(log.contains("event=\"tray_created\""), "{log}");
    assert!(
        log.contains("autosave=dev.ofsazib.openconnect-ui.status"),
        "{log}"
    );
}

/// Runs the agent with `--self-test-tray-place` in `home` to its end; its exit status and
/// stdout.
fn tray_place_run(home: &Path) -> (std::process::ExitStatus, String, String) {
    let mut child = spawn_agent(home, &["--self-test-tray-place"]);
    let status = wait_30s(&mut child);
    let out = child.wait_with_output().unwrap();
    (
        status,
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The two outputs a `--self-test-tray-place` run may print where macOS decides whether the
/// item is drawn: on the menu bar (`yes`) or hidden by Control Center (`no`, task 043.02.01).
/// `unknown` and any other output fail.
const TRAY_PLACE_OUTPUTS: [&str; 2] = [
    "tray-ready\ntray-place on-bar=yes\n",
    "tray-ready\ntray-place on-bar=no\n",
];

/// Task 043.02 §8 (relaunch after a crash), §13 L3, D6; task 043.02.02: run 1 is killed with
/// SIGKILL once the item exists (before its place check); run 2, in the same `HOME`, makes the
/// item, prints its place and quits 0; run 3, after that clean quit, does the same. Neither run
/// logs `tray_failed`. The place is `yes` or `no`: macOS 26 Control Center files the item under
/// the app that launched the agent (here the test runner's terminal, IDE or agent, task
/// 043.02.01) and may not draw it, which the code doesn't control. The real on-bar check is
/// `agent_reports_tray_place_on_the_real_menu_bar` (ignored by default).
#[test]
fn agent_reports_tray_place_on_bar_after_a_crash() {
    use std::os::unix::process::ExitStatusExt as _;
    let home = tempfile::tempdir().unwrap();
    let mut child = spawn_agent(home.path(), &["--self-test-tray-place"]);
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send(line);
    });
    let first = rx.recv_timeout(Duration::from_secs(30));
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert_eq!(first.as_deref(), Ok("tray-ready\n"), "run 1's first line");
    assert_eq!(status.code(), None, "run 1 ended by a signal");
    assert_eq!(status.signal(), Some(9), "run 1 SIGKILLed");
    for run in ["relaunch after the crash", "relaunch after a clean quit"] {
        let (status, out, err) = tray_place_run(home.path());
        assert_eq!(status.code(), Some(0), "{run}: {err}");
        assert!(TRAY_PLACE_OUTPUTS.contains(&out.as_str()), "{run}: {out:?}");
    }
    let log = agent_log(home.path());
    assert!(!log.contains("event=\"tray_failed\""), "{log}");
}

/// Task 043.02.02, human-only: the item lands on the visible menu bar. It depends on macOS 26
/// Control Center's record for the app that launched the test (task 043.02.01), so it runs only
/// when opted in: `cargo nextest run -p agent --all-features --test tray_quit --run-ignored only`
/// from a terminal launched from Finder, after the Troubleshooting reset in docs/user-guide.md.
#[test]
#[ignore = "needs the real menu bar; run from a Finder-launched terminal, see docs/user-guide.md"]
fn agent_reports_tray_place_on_the_real_menu_bar() {
    let home = tempfile::tempdir().unwrap();
    let (status, out, err) = tray_place_run(home.path());
    assert_eq!(status.code(), Some(0), "{err}");
    assert_eq!(out, "tray-ready\ntray-place on-bar=yes\n");
}

/// Task 043.01 repro (AC 2, AC 3): the popover a second launch's `Activate` opens (sent twice:
/// one window) is still open 1 s later and lies inside the primary screen's visible area. Red
/// before the fix on a display with scale > 1: winit's `ScaleFactorChanged` at window creation
/// closed it (`popover-closed`).
#[test]
fn agent_popover_stays_open_after_activate() {
    let home = tempfile::tempdir().unwrap();
    let mut child = spawn_agent(home.path(), &["--self-test-popover"]);
    let status = wait_30s(&mut child);
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "tray-ready\npopover-open visible-area=yes\n"
    );
}

/// Task 043.01 AC 4 (F3): when the item can't be made the Agent logs `tray_failed` and exits 1
/// (no window-less run); it never prints `tray-ready`. `--test-tray-fail` exists because the
/// integration build of `agent` has the `test-connector` feature.
#[test]
fn agent_exits_1_when_the_item_cannot_be_made() {
    let home = tempfile::tempdir().unwrap();
    let mut child = spawn_agent(home.path(), &["--test-tray-fail"]);
    let status = wait_30s(&mut child);
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "");
    let log = agent_log(home.path());
    assert!(log.contains("event=\"tray_failed\""), "{log}");
    assert!(log.contains("test failure"), "{log}");
    assert!(!log.contains("event=\"tray_created\""), "{log}");
}
