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

/// Spawns the fake with a piped stdin and stderr; returns the child.
fn spawn_piped(fake: &ocui_test_support::fake::FakeDir) -> std::process::Child {
    use std::process::{Command, Stdio};
    Command::new(fake.openconnect())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn wait_has(fake: &ocui_test_support::fake::FakeDir, pid: u32, name: &str) {
    let end = std::time::Instant::now() + ocui_test_support::fake::FAKE_WAIT;
    while !fake.has(pid, name) {
        assert!(std::time::Instant::now() < end, "never {name}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// T85 (task 018): `ready` after the first line; later lines are added; `stdin-eof` at close.
#[test]
fn stdin_first_line_then_rest() {
    use std::io::Write;
    let fake = ocui_test_support::fake::FakeDir::new(&["exit=0"]);
    let mut child = spawn_piped(&fake);
    let pid = child.id();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"pw\n").unwrap();
    stdin.flush().unwrap();
    wait_has(&fake, pid, "ready");
    assert_eq!(fake.record(pid).stdin, b"pw\n");
    assert!(!fake.has(pid, "stdin-eof"));
    drop(stdin);
    assert!(child.wait().unwrap().success());
    let fake2 = ocui_test_support::fake::FakeDir::new(&[]);
    let mut child = spawn_piped(&fake2);
    let pid = child.id();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"pw\n").unwrap();
    wait_has(&fake2, pid, "ready");
    stdin.write_all(b"more\n").unwrap();
    drop(stdin);
    wait_has(&fake2, pid, "stdin-eof");
    assert_eq!(fake2.record(pid).stdin, b"pw\nmore\n");
    child.kill().unwrap();
    child.wait().unwrap();
}

/// T86 (task 018): the prompt modes print the prompt files on stderr in order.
#[test]
fn prompt_modes() {
    use ocui_test_support::fake::FakeDir;
    use std::io::{Read, Write};
    // `prompt` + `prompt-split`: prompt 1 answered, prompt 2 released without an answer.
    let fake = FakeDir::new(&["prompt", "prompt-split", "exit=0"]);
    fake.set_prompts(&[b"Code: ", b"Again: "]);
    let mut child = spawn_piped(&fake);
    let pid = child.id();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"pw\n").unwrap();
    stdin.flush().unwrap();
    wait_has(&fake, pid, "prompted-1");
    stdin.write_all(b"123\n").unwrap();
    stdin.flush().unwrap();
    wait_has(&fake, pid, "answered-1");
    wait_has(&fake, pid, "prompted-2");
    fake.prompt_go(2);
    assert!(child.wait().unwrap().success());
    let mut err = Vec::new();
    child.stderr.take().unwrap().read_to_end(&mut err).unwrap();
    assert_eq!(err, b"Code: Again: ");
    assert!(!fake.has(pid, "answered-2"));
    drop(stdin);

    // `prompt-early`: prompt 1 before the first line; `prompt-gate` holds prompt 1.
    let early = FakeDir::new(&["prompt", "prompt-early", "exit=0"]);
    early.set_prompts(&[b"Username: "]);
    let mut child = spawn_piped(&early);
    let pid = child.id();
    wait_has(&early, pid, "prompted-1");
    assert!(!early.has(pid, "ready"));
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"pw\n").unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());

    let gated = FakeDir::new(&["prompt", "prompt-gate", "exit=0"]);
    gated.set_prompts(&[b"Code: "]);
    let mut child = spawn_piped(&gated);
    let pid = child.id();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"pw\n").unwrap();
    stdin.flush().unwrap();
    wait_has(&gated, pid, "ready");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!gated.has(pid, "prompted-1"), "prompted before the gate");
    gated.prompt_go(0);
    wait_has(&gated, pid, "prompted-1");
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

/// T12 (task 030.02): `plant_socket_file` leaves a socket-type file nobody listens on.
#[test]
fn plant_socket_file_makes_a_stale_socket() {
    use std::os::unix::fs::FileTypeExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("a-long-enough-directory-name")
        .join("helper.sock");
    std::fs::create_dir(path.parent().unwrap()).unwrap();
    ocui_test_support::plant_socket_file(&path);
    assert!(
        std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_socket()
    );
    let err = std::os::unix::net::UnixStream::connect(&path).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
}

/// Task 041: `set_modes` rewrites `<tmp>/mode`, and the next run of the same fake uses the new
/// modes (`output` prints; without it the fake prints nothing).
#[test]
fn set_modes_applies_to_the_next_run() {
    use ocui_test_support::fake::FakeDir;
    let fake = FakeDir::new(&["exit=0"]);
    fake.set_output(b"to stdout\n", b"");
    assert_eq!(
        std::fs::read_to_string(fake.root().join("mode")).unwrap(),
        "exit=0"
    );
    let (first, out, _) = run(&fake);
    assert_eq!(out, b"");
    assert!(!fake.has(first, "printed"));
    fake.set_modes(&["output", "exit=0"]);
    assert_eq!(
        std::fs::read_to_string(fake.root().join("mode")).unwrap(),
        "output\nexit=0"
    );
    let (second, out, _) = run(&fake);
    assert_eq!(out, b"to stdout\n");
    assert!(fake.has(second, "printed"));
}
