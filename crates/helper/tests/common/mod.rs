//! Starts the real `helper` binary as a test launchd job on a unique Mach service (task 030.02:
//! the Helper serves only XPC) and talks frames to it through `xpc-probe pipe` (one probe
//! process per connection, `ocui_test_support::xpc_probe_bin`).

#![allow(
    dead_code,
    reason = "each test file uses a different part of this module"
)]

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ocui_core::ipc::{
    PROTOCOL_VERSION, Reply, Request, Version, decode_reply, encode, split_frame,
};
use ocui_test_support::launchd::{JobExit, JobOptions, LaunchdJob, unique_service};

pub mod xpc;

/// Upper bound for any single wait in these tests (a safety net, not a timing assumption).
pub const WAIT: Duration = Duration::from_secs(10);

/// How long a dropped [`Conn`] waits for its probe to exit on stdin EOF before killing it.
const PROBE_EXIT: Duration = Duration::from_secs(5);

/// Upper bound for a Helper's `ready` line: `ocui_test_support::budget::TEST_WAIT`, since under
/// `--test-killswitch-dir` the restore (one kill-switch operation of the `Test` config) runs
/// before `ready` (a safety net, not a timing assumption).
pub const READY_WAIT: Duration = ocui_test_support::budget::TEST_WAIT;

/// The `--version` deadline, in seconds, of a Helper started by [`Helper::start_with_pins`]: 60 s,
/// the same value as the unit tests' `NO_LOAD_DEADLINE`, so a fake slowed by a loaded host
/// (coverage on) still answers in time. A blocking fake still ends in `VersionTimeout`; the 5 s
/// deadline has its own tests (`platform/openconnect_tests.rs`).
pub const NO_LOAD_DEADLINE_SECS: &str = "60";

pub fn helper_bin() -> &'static str {
    env!("CARGO_BIN_EXE_helper")
}

pub fn my_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

pub fn helper_version() -> Version {
    env!("CARGO_PKG_VERSION").parse().unwrap()
}

pub struct Helper {
    pub job: LaunchdJob,
    pub service: String,
}

impl Helper {
    /// Starts a Helper allowing this test's UID, plus `extra` flags.
    pub fn start(extra: &[&str]) -> Helper {
        let uid = my_uid().to_string();
        let mut args = vec!["--allowed-uid", uid.as_str()];
        args.extend_from_slice(extra);
        Helper::start_raw(&args)
    }

    /// Starts a Helper with exactly `args` (plus `--test-mach-service`), waiting for `ready`.
    pub fn start_raw(args: &[&str]) -> Helper {
        Helper::start_opts(args, &[], None)
    }

    /// [`Helper::start_raw`] with extra environment variables and a working directory.
    pub fn start_opts(args: &[&str], env: &[(&str, &OsStr)], cwd: Option<&Path>) -> Helper {
        let service = unique_service(ocui_core::BUNDLE_ID);
        let mut all: Vec<&str> = args.to_vec();
        all.extend(["--test-mach-service", service.as_str()]);
        let job = LaunchdJob::start_with(
            ocui_core::BUNDLE_ID,
            Path::new(helper_bin()),
            &all,
            &service,
            &JobOptions {
                run_at_load: true,
                env,
                cwd,
            },
        );
        let helper = Helper { job, service };
        assert!(
            helper.job.wait_stdout("ready\n", READY_WAIT),
            "helper did not start; stderr: {}",
            helper.stderr()
        );
        helper
    }

    /// A new connection (one `xpc-probe pipe` process); nothing is sent yet.
    pub fn connect(&self) -> Conn {
        Conn::open(&self.service)
    }

    /// A full Hello + Ping on a fresh connection gets the ack and `Pong` with the Helper version.
    pub fn assert_serves(&self) {
        let mut s = self.session();
        send(&mut s, &Request::Ping {});
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Pong {
                helper_version: helper_version()
            })
        );
    }

    pub fn stderr(&self) -> String {
        self.job.stderr()
    }

    /// The Helper's stderr once it holds `needle`; fails after [`WAIT`].
    pub fn stderr_with(&self, needle: &str) -> String {
        let end = Instant::now() + WAIT;
        loop {
            let text = self.stderr();
            if text.contains(needle) {
                return text;
            }
            assert!(Instant::now() < end, "stderr never held {needle:?}: {text}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The running Helper's pid.
    pub fn pid(&self) -> u32 {
        self.job
            .pid()
            .unwrap_or_else(|| panic!("the Helper is not running: {}", self.stderr()))
    }

    pub fn signal(&self, sig: nix::sys::signal::Signal) {
        let pid = nix::unistd::Pid::from_raw(i32::try_from(self.pid()).unwrap());
        nix::sys::signal::kill(pid, sig).unwrap();
    }

    /// How the Helper ended, once it stopped (fails after [`WAIT`]).
    pub fn wait_exit(&self) -> JobExit {
        self.job
            .wait_exit(WAIT)
            .unwrap_or_else(|| panic!("helper did not exit within {WAIT:?}"))
    }

    /// The Helper's exit code once it stopped; `None` when a signal ended it.
    pub fn wait_code(&self) -> Option<i32> {
        if let JobExit::Code(c) = self.wait_exit() {
            Some(c)
        } else {
            None
        }
    }

    /// Kills the Helper and starts it again (`launchctl kickstart -k`), waiting for its `ready`.
    pub fn restart(&self) {
        let before = self.job.stdout().matches("ready\n").count();
        self.job.kickstart_kill();
        let end = Instant::now() + READY_WAIT;
        while self.job.stdout().matches("ready\n").count() <= before {
            assert!(
                Instant::now() < end,
                "no ready after restart: {}",
                self.stderr()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// One XPC connection to a Helper: an `xpc-probe pipe` child. Lines it prints are read by a
/// thread into a channel.
pub struct Conn {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    wait: Duration,
    ended: bool,
}

impl Conn {
    /// Starts a probe on `service`.
    pub fn open(service: &str) -> Conn {
        let mut child = Command::new(ocui_test_support::xpc_probe_bin())
            .args(["pipe", service])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Conn {
            child,
            stdin,
            lines,
            wait: WAIT,
            ended: false,
        }
    }

    /// The wait of each later read (default [`WAIT`]).
    pub fn set_wait(&mut self, wait: Duration) {
        self.wait = wait;
    }

    /// The probe's pid (to kill the client process).
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Sends `bytes` as one message's whole `data` value.
    pub fn send_raw(&mut self, bytes: &[u8]) {
        use std::fmt::Write as _;
        let mut line = String::with_capacity(bytes.len() * 2 + 1);
        for b in bytes {
            let _ = write!(line, "{b:02x}");
        }
        line.push('\n');
        if let Some(stdin) = self.stdin.as_mut() {
            let _ = stdin.write_all(line.as_bytes());
            let _ = stdin.flush();
        }
    }

    /// The next line within the wait; `None` when the probe ended; a panic past the wait.
    fn next_line(&mut self) -> Option<String> {
        match self.lines.recv_timeout(self.wait) {
            Ok(line) => Some(line),
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("no reply or event within {:?}", self.wait)
            }
        }
    }

    /// The next reply's whole frame, or `None` when the connection ended (an `event` line or
    /// the probe's end).
    pub fn read_frame(&mut self) -> Option<Vec<u8>> {
        if self.ended {
            return None;
        }
        let Some(line) = self.next_line() else {
            self.ended = true;
            return None;
        };
        if let Some(hex) = line.strip_prefix("frame ") {
            Some(from_hex(hex))
        } else if line.starts_with("event ") {
            self.ended = true;
            None
        } else {
            panic!("unexpected probe line: {line}")
        }
    }

    /// Whether a line arrives within `wait` (it is consumed).
    pub fn quiet_for(&mut self, wait: Duration) -> bool {
        matches!(
            self.lines.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    }
}

impl Drop for Conn {
    /// Closes the probe's stdin (it then exits by itself) and waits up to [`PROBE_EXIT`] for it
    /// before a SIGKILL: a kill that lands while the probe writes its coverage profile at exit
    /// (`cargo llvm-cov` runs) leaves a partial `.profraw` that fails the profile merge (task 047).
    fn drop(&mut self) {
        drop(self.stdin.take());
        let end = Instant::now() + PROBE_EXIT;
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn from_hex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn drain(
    mut from: impl Read + Send + 'static,
    into: Arc<Mutex<Vec<u8>>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            into.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    })
}

pub fn wait_with_deadline(child: &mut Child) -> ExitStatus {
    let end = Instant::now() + WAIT;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < end, "process did not exit within {WAIT:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs the helper binary with `args` to completion (for start-up refusals). A Helper still
/// running after [`WAIT`] (it started serving) is killed and the test fails.
pub fn run_helper(args: &[&std::ffi::OsStr]) -> (ExitStatus, String) {
    let mut child = Command::new(helper_bin())
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let err = Arc::new(Mutex::new(Vec::new()));
    let reader = drain(child.stderr.take().unwrap(), Arc::clone(&err));
    let end = Instant::now() + WAIT;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            panic!("helper did not exit within {WAIT:?} (it started serving?)");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let _ = reader.join();
    let err = String::from_utf8_lossy(&err.lock().unwrap()).into_owned();
    (status, err)
}

pub fn frame(body: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    out.extend_from_slice(body);
    out
}

pub fn send(s: &mut Conn, request: &Request) {
    s.send_raw(&encode(request).unwrap());
}

pub fn send_raw(s: &mut Conn, bytes: &[u8]) {
    s.send_raw(bytes);
}

/// Sends `bytes`, a socket-era byte stream of frames, as XPC messages: each whole frame (4-byte
/// length, then that many bytes) as its own message, and a last piece that is not a whole frame
/// (a header announcing more than is left, or fewer than 4 bytes) as one message.
pub fn send_stream(s: &mut Conn, bytes: &[u8]) {
    let mut rest = bytes;
    while rest.len() >= 4 {
        let len =
            usize::try_from(u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]])).unwrap();
        if len == 0 || rest.len() - 4 < len {
            break;
        }
        s.send_raw(&rest[..4 + len]);
        rest = &rest[4 + len..];
    }
    if !rest.is_empty() {
        s.send_raw(rest);
    }
}

/// The next reply, or `None` when the connection ended without one.
pub fn read_reply(s: &mut Conn) -> Option<Reply> {
    let frame = s.read_frame()?;
    Some(decode_reply(split_frame(&frame).unwrap()).unwrap())
}

/// Asserts the connection ended (the Helper cancelled it) without another reply.
pub fn assert_eof(s: &mut Conn) {
    if let Some(frame) = s.read_frame() {
        panic!("a reply after the last one: {frame:?}");
    }
}

pub fn path_arg(p: &Path) -> &std::ffi::OsStr {
    p.as_os_str()
}

/// The test Profile's id.
pub const PROFILE_ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";

/// A valid wire Profile as JSON.
pub fn profile_json() -> serde_json::Value {
    serde_json::json!({
        "id": PROFILE_ID,
        "name": "Work",
        "server_url": "https://vpn.example.com",
        "protocol": "anyconnect",
        "username": "alice",
        "auth_group": "Staff",
        "reconnect_timeout_secs": 60,
        "routing": {"mode": "server", "include": [], "extra": []},
        "dns": {"mode": "server", "servers": [], "search_domains": []},
        "kill_switch": false,
        "allow_lan": false
    })
}

/// A `Connect` body, `type` first.
pub fn connect_with(profile: &serde_json::Value, secret: &serde_json::Value) -> String {
    format!(r#"{{"type":"Connect","profile":{profile},"secret":{secret}}}"#)
}

/// A `Connect` with a Session cookie secret (task 008).
pub fn cookie_body(cookie: &str) -> String {
    connect_with(&profile_json(), &serde_json::json!({ "Cookie": cookie }))
}

/// A `ProbeFingerprint` body (task 013), `type` first.
pub fn probe_with(profile: &serde_json::Value) -> String {
    format!(r#"{{"type":"ProbeFingerprint","profile":{profile}}}"#)
}

/// A valid `Connect` body with this password.
pub fn connect_body(password: &str) -> String {
    connect_with(
        &profile_json(),
        &serde_json::json!({ "Password": password }),
    )
}

impl Helper {
    /// Starts a Helper whose Tunnel verifies `pins` (debug-build `--test-openconnect-dir`) with
    /// the [`NO_LOAD_DEADLINE_SECS`] `--version` deadline in place of the 5 s one.
    pub fn start_with_pins(pins: &Path, extra: &[&str]) -> Helper {
        let pins = pins.to_str().unwrap().to_owned();
        let mut args = vec![
            "--test-openconnect-dir",
            pins.as_str(),
            "--test-version-deadline-secs",
            NO_LOAD_DEADLINE_SECS,
        ];
        args.extend_from_slice(extra);
        Helper::start(&args)
    }

    /// A connection that has sent `Hello` and read its ack.
    pub fn session(&self) -> Conn {
        let mut s = self.connect();
        send(
            &mut s,
            &Request::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
        );
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Hello {
                protocol_version: PROTOCOL_VERSION
            })
        );
        s
    }
}
