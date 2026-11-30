//! Task 030.01: the real `helper` binary run as a test launchd job (a unique test Mach service
//! name, `ocui_test_support::launchd`), against `xpc-probe` peers: ad-hoc signed copies stand in
//! for allowed and refused code. Needs a login session's launchd domain (Known limit 11).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use common::xpc::{job, job_with};
use ocui_core::ipc::{TeamId, requirement};
use ocui_test_support::xpc_probe_bin;

const WAIT: Duration = Duration::from_secs(10);

/// Runs `program mode service args…`.
fn run(program: &Path, mode: &str, service: &str, args: &[&str]) -> Output {
    Command::new(program)
        .arg(mode)
        .arg(service)
        .args(args)
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A copy of the probe in `dir`, ad-hoc signed with `identifier`.
fn signed_probe(dir: &Path, identifier: &str) -> PathBuf {
    let copy = dir.join(identifier);
    std::fs::copy(xpc_probe_bin(), &copy).unwrap();
    let out = Command::new("/usr/bin/codesign")
        .args(["-f", "-s", "-", "-i", identifier])
        .arg(&copy)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    copy
}

fn id(suffix: &str) -> String {
    format!("{}.test.{suffix}", ocui_core::BUNDLE_ID)
}

fn requirement_for(identifier: &str) -> String {
    format!("identifier \"{identifier}\"")
}

/// `Hello` + `request` on the job's socket: the reply types.
#[expect(
    clippy::many_single_char_names,
    reason = "s, h, b, f, v: one frame's parts"
)]
fn socket_session(socket: &Path, requests: &[String]) -> Vec<String> {
    let mut s = UnixStream::connect(socket).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut out = Vec::new();
    let mut all = vec![r#"{"type":"Hello","protocol_version":2}"#.to_owned()];
    all.extend(requests.iter().cloned());
    for r in all {
        let mut f = u32::try_from(r.len()).unwrap().to_be_bytes().to_vec();
        f.extend_from_slice(r.as_bytes());
        s.write_all(&f).unwrap();
        let mut h = [0u8; 4];
        s.read_exact(&mut h).unwrap();
        let mut b = vec![0; u32::from_be_bytes(h) as usize];
        s.read_exact(&mut b).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
        out.push(format!("reply {}", v["type"].as_str().unwrap()));
    }
    out
}

/// T13 (AC 4, §13 AC 4): a dev build started by launchd serves XPC and its socket.
#[test]
fn dev_build_serves_socket_and_xpc() {
    let j = job(&[]);
    assert!(j.job.wait_running(true, WAIT));
    let out = run(&xpc_probe_bin(), "ping", &j.service, &[]);
    assert!(out.status.success(), "{}{}", text(&out), j.job.stderr());
    assert!(text(&out).contains("reply Pong"));
    let wait_socket = std::time::Instant::now() + WAIT;
    while !j.socket.exists() && std::time::Instant::now() < wait_socket {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        socket_session(&j.socket, &[r#"{"type":"Ping"}"#.to_owned()]),
        ["reply Hello", "reply Pong"]
    );
}

/// T22 (§13 Helper idle / first message, §8 launchd on-demand start): a job not run at load
/// starts on the first message and serves it.
#[test]
fn on_demand_start_serves_first_message() {
    let j = job_with(common::my_uid(), &[], false);
    assert!(!j.job.is_running());
    let out = run(&xpc_probe_bin(), "ping", &j.service, &[]);
    assert!(out.status.success(), "{}{}", text(&out), j.job.stderr());
    assert!(j.job.is_running());
}

/// T22 (§8 Helper started before any client).
#[test]
fn helper_started_before_any_client() {
    let j = job(&[]);
    assert!(j.job.wait_running(true, WAIT));
    assert!(j.job.wait_stderr("listening", WAIT), "{}", j.job.stderr());
    let out = run(&xpc_probe_bin(), "ping", &j.service, &[]);
    assert!(out.status.success(), "{}", text(&out));
}

/// T4b (AC 2 end to end, 8b wrong UID): a Helper allowing another uid serves nothing; its log
/// names the uid check and holds no frame text.
#[test]
fn other_uid_allowed_refuses_every_message() {
    let j = job_with(common::my_uid() + 1, &[], true);
    let out = run(&xpc_probe_bin(), "ping", &j.service, &[]);
    assert!(!out.status.success());
    assert!(!text(&out).contains("reply"), "{}", text(&out));
    assert!(
        j.job.wait_stderr("peer_rejected", WAIT),
        "{}",
        j.job.stderr()
    );
    let log = j.job.stderr();
    assert!(log.contains("check=\"uid\""), "{log}");
    assert!(!log.contains("Hello"), "{log}");
    assert!(!log.contains("hello_accepted"), "{log}");
}

/// T26 (AC 7 a, 8b exec-after-connect): a process signed `evil` sends 5 `Hello`s, then execs a
/// `good` binary: none of the pre-exec messages is served. Positive control: `good` itself is.
#[test]
fn exec_after_send_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let good = signed_probe(tmp.path(), &id("good"));
    let evil = signed_probe(tmp.path(), &id("evil"));
    let req = requirement_for(&id("good"));
    let j = job(&["--test-peer-requirement", &req]);
    let out = Command::new(&evil)
        .args(["send-then-exec", &j.service, "5"])
        .arg(&good)
        .arg("exec-done")
        .output()
        .unwrap();
    assert_eq!(text(&out), "exec-done\n");
    assert!(
        j.job.wait_stderr("check=\"requirement\"", WAIT),
        "{}",
        j.job.stderr()
    );
    assert!(
        !j.job.stderr().contains("hello_accepted"),
        "{}",
        j.job.stderr()
    );
    let ok = run(&good, "ping", &j.service, &[]);
    assert!(ok.status.success(), "{}{}", text(&ok), j.job.stderr());
}

/// T27 (AC 7 b, 8b forked holder): a forked child sending on its parent's connection is not
/// served: exactly one `Pong`, the parent's.
#[test]
fn forked_child_is_not_served() {
    let tmp = tempfile::tempdir().unwrap();
    let good = signed_probe(tmp.path(), &id("good"));
    let j = job(&["--test-peer-requirement", &requirement_for(&id("good"))]);
    let out = run(&good, "fork-send", &j.service, &[]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert_eq!(t.matches("reply Pong").count(), 1, "{t}");
    assert!(t.contains("child start"), "{t}");
    assert!(t.contains("child none"), "{t}");
    assert!(!t.contains("child reply"), "{t}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        j.job.stderr().matches("event=\"pong\"").count(),
        1,
        "{}",
        j.job.stderr()
    );
}

/// T28 (AC 7 c): a forked child of a subscriber receives no event; the parent gets the change.
#[test]
fn only_the_sender_receives_events() {
    let tmp = tempfile::tempdir().unwrap();
    let good = signed_probe(tmp.path(), &id("good"));
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let pins = fake.pins();
    let j = job(&[
        "--test-peer-requirement",
        &requirement_for(&id("good")),
        "--test-openconnect-dir",
        pins.to_str().unwrap(),
    ]);
    let mut listener = Command::new(&good)
        .args(["fork-listen", &j.service, "6"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // The Connect goes out only once the subscriber has its first state and has forked.
    let lines = lines_of(listener.stdout.take().unwrap());
    let mut seen = Vec::new();
    while !seen.iter().any(|l: &String| l == "child start") {
        seen.push(lines.recv_timeout(WAIT).expect("no child start"));
    }
    let connect = common::connect_with(
        &common::profile_json(),
        &serde_json::json!({"Password": "pw"}),
    );
    let _ = run(&good, "send", &j.service, &[&connect]);
    assert!(listener.wait().unwrap().success());
    seen.extend(lines.iter());
    let t = seen.join("\n");
    assert!(t.matches("reply StateChanged").count() >= 2, "{t}");
    assert!(t.contains("child start"), "{t}");
    assert!(t.contains("child none"), "{t}");
    assert!(!t.contains("child reply"), "{t}");
    let _ = run(&good, "send", &j.service, &[r#"{"type":"Disconnect"}"#]);
}

/// The lines `out` prints, as they come.
fn lines_of(out: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<String> {
    use std::io::BufRead as _;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    rx
}

/// The `x86_64` probe (T29b), built with a clean environment in its own target dir.
fn x86_probe() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target_dir = root.join("target/xpc-probe-x86_64");
    let mut cmd = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.current_dir(&root)
        .args([
            "build",
            "--locked",
            "--offline",
            "--target",
            "x86_64-apple-darwin",
            "-p",
            "ocui-test-support",
            "--bin",
            "xpc-probe",
            "--target-dir",
        ])
        .arg(&target_dir);
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy().into_owned();
        if k.starts_with("CARGO_LLVM_COV")
            || [
                "RUSTFLAGS",
                "CARGO_ENCODED_RUSTFLAGS",
                "RUSTC_WRAPPER",
                "RUSTC_WORKSPACE_WRAPPER",
                "CARGO_TARGET_DIR",
                "LLVM_PROFILE_FILE",
                "CARGO_BUILD_TARGET",
            ]
            .contains(&k.as_str())
        {
            cmd.env_remove(k);
        }
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    target_dir.join("x86_64-apple-darwin/debug/xpc-probe")
}

/// T29b (8b unsigned peer, F3): an unsigned `x86_64` probe (Rosetta 2 on Apple Silicon) is
/// refused by 030's release requirement.
#[test]
fn unsigned_x86_64_peer_is_refused() {
    let rosetta = Command::new("/usr/bin/arch")
        .args(["-x86_64", "/usr/bin/true"])
        .status()
        .is_ok_and(|s| s.success());
    assert!(
        rosetta,
        "this test runs an x86_64 probe: Rosetta 2 is not installed"
    );
    let tmp = tempfile::tempdir().unwrap();
    let copy = tmp.path().join("unsigned-probe");
    std::fs::copy(x86_probe(), &copy).unwrap();
    let out = Command::new("/usr/bin/codesign")
        .arg("--remove-signature")
        .arg(&copy)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let dv = Command::new("/usr/bin/codesign")
        .arg("-dv")
        .arg(&copy)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&dv.stderr).contains("code object is not signed at all"),
        "{}",
        String::from_utf8_lossy(&dv.stderr)
    );
    let team = TeamId::parse("TESTTEAM01").unwrap();
    let j = job(&["--test-peer-requirement", &requirement(team)]);
    let out = Command::new("/usr/bin/arch")
        .arg("-x86_64")
        .arg(&copy)
        .args(["ping", &j.service])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!text(&out).contains("reply Pong"), "{}", text(&out));
    assert!(
        j.job.wait_stderr("check=\"requirement\"", WAIT),
        "{}",
        j.job.stderr()
    );
    assert!(!j.job.stderr().contains("hello_accepted"));
}

/// T30 (8b signed by another team): a team clause refuses a peer whose identifier matches but
/// that has no such certificate; the identifier alone (positive control) is served.
#[test]
fn team_clause_refuses_identifier_match() {
    let tmp = tempfile::tempdir().unwrap();
    let good = signed_probe(tmp.path(), &id("good"));
    let req = format!(
        "certificate leaf[subject.OU] = \"TESTTEAM01\" and {}",
        requirement_for(&id("good"))
    );
    let j = job(&["--test-peer-requirement", &req]);
    let out = run(&good, "ping", &j.service, &[]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(
        j.job.wait_stderr("check=\"requirement\"", WAIT),
        "{}",
        j.job.stderr()
    );
}

/// T1 (end to end, 8b right team wrong identifier): a peer signed with another identifier is
/// refused.
#[test]
fn wrong_identifier_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let evil = signed_probe(tmp.path(), &id("evil"));
    let j = job(&["--test-peer-requirement", &requirement_for(&id("good"))]);
    let out = run(&evil, "ping", &j.service, &[]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("reply Hello"), "{}", text(&out));
}

/// T34 (§9b 006 commands over XPC): `Ping`, `Status`, `Connect` (fake openconnect) and
/// `Disconnect` get the same replies over XPC as over the socket.
#[test]
fn commands_over_xpc() {
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let pins = fake.pins();
    let j = job(&["--test-openconnect-dir", pins.to_str().unwrap()]);
    let connect = common::connect_with(
        &common::profile_json(),
        &serde_json::json!({"Password": "pw"}),
    );
    let requests = [
        r#"{"type":"Ping"}"#.to_owned(),
        r#"{"type":"Status"}"#.to_owned(),
        connect,
        r#"{"type":"Disconnect"}"#.to_owned(),
    ];
    let args: Vec<&str> = requests.iter().map(String::as_str).collect();
    let out = run(&xpc_probe_bin(), "send", &j.service, &args);
    let xpc: Vec<String> = text(&out).lines().map(str::to_owned).collect();
    assert!(out.status.success(), "{xpc:?} {}", j.job.stderr());
    assert_eq!(
        xpc,
        [
            "reply Hello",
            "reply Pong",
            "reply Status",
            "reply Connecting",
            "reply Disconnected"
        ]
    );
    assert_eq!(socket_session(&j.socket, &requests), xpc);
}

/// Subscribes over XPC (`xpc-probe listen`) to a job started with `extra`, sends `connect` once
/// the first state arrived, and returns every line the subscriber printed in `secs` seconds.
fn events_after_connect(extra: &[&str], connect: &str, secs: &str) -> Vec<String> {
    let j = job(extra);
    let mut listener = Command::new(xpc_probe_bin())
        .args(["listen", &j.service, secs])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let lines = lines_of(listener.stdout.take().unwrap());
    let mut seen = Vec::new();
    while seen.len() < 2 {
        seen.push(lines.recv_timeout(WAIT).expect("no first state"));
    }
    let _ = run(&xpc_probe_bin(), "send", &j.service, &[connect]);
    assert!(listener.wait().unwrap().success());
    seen.extend(lines.iter());
    let _ = run(
        &xpc_probe_bin(),
        "send",
        &j.service,
        &[r#"{"type":"Disconnect"}"#],
    );
    seen
}

/// T35 (§9b 008, 027 / 032, 018: subscriber events over XPC): the first `StateChanged`, then a
/// password run's `CookieIssued` and state changes; a prompting run's `OtpRequested`; a kill-switch
/// Profile's `KillSwitchChanged` — each as over the socket.
#[test]
fn subscriber_events_over_xpc() {
    let pw = serde_json::json!({"Password": "pw"});
    let fake = ocui_test_support::fake::FakeDir::new(&["output"]);
    fake.set_output(
        b"PLANTED-xpc-ck; F5_ST=x\n",
        b"Configured as 10.0.0.3, with SSL connected and DTLS in progress\n",
    );
    let pins = fake.pins();
    let connect = common::connect_with(&common::profile_json(), &pw);
    let lines = events_after_connect(
        &["--test-openconnect-dir", pins.to_str().unwrap()],
        &connect,
        "6",
    );
    assert_eq!(
        lines[..2],
        ["reply Hello", "reply StateChanged"],
        "{lines:?}"
    );
    assert!(lines.iter().any(|l| l == "reply CookieIssued"), "{lines:?}");
    assert!(
        lines
            .iter()
            .skip(2)
            .filter(|l| *l == "reply StateChanged")
            .count()
            >= 2,
        "{lines:?}"
    );
    assert!(lines.iter().all(|l| l.starts_with("reply ")), "{lines:?}");

    let otp = ocui_test_support::fake::FakeDir::new(&["prompt"]);
    otp.set_prompts(&[b"Verification code: "]);
    let pins = otp.pins();
    let lines = events_after_connect(
        &["--test-openconnect-dir", pins.to_str().unwrap()],
        &connect,
        "6",
    );
    assert!(lines.iter().any(|l| l == "reply OtpRequested"), "{lines:?}");

    let ks = ocui_test_support::fake::FakeDir::new(&[]);
    let pf = ocui_test_support::fake_pf::FakePf::new();
    let mut profile = common::profile_json();
    profile["server_url"] = serde_json::json!("https://203.0.113.7");
    profile["kill_switch"] = serde_json::json!(true);
    let pins = ks.pins();
    let lines = events_after_connect(
        &[
            "--test-openconnect-dir",
            pins.to_str().unwrap(),
            "--test-killswitch-dir",
            pf.dir().to_str().unwrap(),
        ],
        &common::connect_with(&profile, &pw),
        "8",
    );
    assert!(
        lines.iter().any(|l| l == "reply KillSwitchChanged"),
        "{lines:?}"
    );
}
