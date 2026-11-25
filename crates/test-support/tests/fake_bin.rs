//! Having an integration test makes cargo build this package's `fake-openconnect` binary on
//! every `--workspace` test build, so the Helper tests that run it never meet a stale copy (task
//! 006 round 2). This test also checks that `fake_bin()` finds the binary cargo just built.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[test]
fn fake_bin_is_the_binary_cargo_built() {
    let built = std::fs::canonicalize(env!("CARGO_BIN_EXE_fake-openconnect")).unwrap();
    let found = std::fs::canonicalize(ocui_test_support::fake::fake_bin()).unwrap();
    assert_eq!(found, built);
}

/// Runs the fake of `fake` with an empty stdin; returns its pid, stdout and stderr.
fn run(fake: &ocui_test_support::fake::FakeDir) -> (u32, Vec<u8>, Vec<u8>) {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(fake.openconnect())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let mut out = Vec::new();
    let mut err = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    child.stderr.take().unwrap().read_to_end(&mut err).unwrap();
    assert!(child.wait().unwrap().success());
    (pid, out, err)
}

/// T39 (task 007): `output` prints both files on their streams; `output-gate` waits for its gate;
/// `orphan` records a live pid.
#[test]
fn output_modes() {
    use ocui_test_support::fake::FakeDir;
    let fake = FakeDir::new(&["output", "exit=0"]);
    fake.set_output(b"to stdout\n", b"to stderr\n");
    let (pid, out, err) = run(&fake);
    assert_eq!(out, b"to stdout\n");
    assert_eq!(err, b"to stderr\n");
    assert!(fake.has(pid, "printed"));

    let paced = FakeDir::new(&["output", "output-paced", "exit=0"]);
    paced.set_output(b"a\nb\nc", b"");
    assert_eq!(run(&paced).1, b"a\nb\nc");

    let gated = FakeDir::new(&["output-gate", "exit=0"]);
    gated.set_output(b"late\n", b"");
    let handle = std::thread::spawn({
        let bin = gated.openconnect();
        move || {
            let out = std::process::Command::new(bin)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            out.stdout
        }
    });
    let pid = gated.wait_for("ready");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!gated.has(pid, "printed"), "printed before the gate");
    gated.open_output_gate();
    assert_eq!(handle.join().unwrap(), b"late\n");
    assert!(gated.has(pid, "printed"));

    let orphan = FakeDir::new(&["orphan", "exit=0"]);
    let mut child = std::process::Command::new(orphan.openconnect())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(child.wait().unwrap().success());
    let sleeper = orphan.orphan_pid(child.id()).unwrap();
    let pid = nix::unistd::Pid::from_raw(i32::try_from(sleeper).unwrap());
    assert!(nix::sys::signal::kill(pid, None).is_ok(), "orphan alive");
    nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL).unwrap();
}
