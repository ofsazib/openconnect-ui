//! Starts the real `helper` binary on a socket in a temp dir and talks raw frames to it.

#![allow(
    dead_code,
    reason = "each test file uses a different part of this module"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ocui_core::ipc::{PROTOCOL_VERSION, Reply, Request, Version, decode_reply, encode};
use tempfile::TempDir;

/// Upper bound for any single wait in these tests (a safety net, not a timing assumption).
pub const WAIT: Duration = Duration::from_secs(10);

/// Upper bound for a Helper's `ready` line: [`WAIT`] plus one kill-switch operation budget of the
/// `Test` config (`helper::killswitch::TEST_BUDGET`), since under `--test-killswitch-dir` the
/// restore runs before `ready` (a safety net, not a timing assumption).
pub const READY_WAIT: Duration =
    Duration::from_secs(WAIT.as_secs() + helper::killswitch::TEST_BUDGET.as_secs());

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
    pub child: Child,
    pub dir: TempDir,
    pub socket: PathBuf,
    stderr: Arc<Mutex<Vec<u8>>>,
}

impl Helper {
    /// Starts a Helper on `<tmp>/h.sock` allowing this test's UID, plus `extra` flags.
    pub fn start(extra: &[&str]) -> Helper {
        let uid = my_uid().to_string();
        let mut args = vec!["--allowed-uid", uid.as_str()];
        args.extend_from_slice(extra);
        Helper::start_raw(&args)
    }

    /// Starts a Helper with exactly `args` (plus `--socket`), waiting for `ready`.
    pub fn start_raw(args: &[&str]) -> Helper {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("h.sock");
        Helper::start_at(dir, socket, args)
    }

    pub fn start_at(dir: TempDir, socket: PathBuf, args: &[&str]) -> Helper {
        let mut cmd = Command::new(helper_bin());
        cmd.arg("--socket")
            .arg(&socket)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Helper::from_command(dir, socket, cmd)
    }

    /// Spawns `cmd` (a helper command with piped stdout and stderr, listening on `socket`),
    /// waiting for `ready`.
    pub fn from_command(dir: TempDir, socket: PathBuf, mut cmd: Command) -> Helper {
        let mut child = cmd.spawn().unwrap();
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let _ = drain(child.stderr.take().unwrap(), Arc::clone(&stderr));
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout).read_line(&mut line);
            let _ = tx.send(line);
        });
        let line = rx.recv_timeout(READY_WAIT).unwrap_or_default();
        let helper = Helper {
            child,
            dir,
            socket,
            stderr,
        };
        assert_eq!(
            line,
            "ready\n",
            "helper did not start; stderr: {}",
            helper.stderr()
        );
        helper
    }

    pub fn connect(&self) -> UnixStream {
        let stream = UnixStream::connect(&self.socket).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream
    }

    /// A full Hello + Ping on a fresh connection gets the ack and `Pong` with the Helper version.
    pub fn assert_serves(&self) {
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
        send(&mut s, &Request::Ping {});
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Pong {
                helper_version: helper_version()
            })
        );
    }

    pub fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.stderr.lock().unwrap()).into_owned()
    }

    /// The Helper's stderr once it holds `needle` (log lines reach stderr through the log
    /// writer thread, after the reply that follows them); fails after [`WAIT`].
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

    pub fn signal(&self, sig: nix::sys::signal::Signal) {
        let pid = nix::unistd::Pid::from_raw(i32::try_from(self.child.id()).unwrap());
        nix::sys::signal::kill(pid, sig).unwrap();
    }

    pub fn wait(&mut self) -> ExitStatus {
        wait_with_deadline(&mut self.child)
    }
}

impl Drop for Helper {
    /// SIGTERM first (a clean exit, which also writes coverage data), SIGKILL if it is still up.
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            if let Ok(pid) = i32::try_from(self.child.id()) {
                let _ = nix::sys::signal::kill(
                    nix::unistd::Pid::from_raw(pid),
                    nix::sys::signal::Signal::SIGTERM,
                );
            }
            let end = Instant::now() + WAIT;
            while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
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

/// Serialises [`with_umask`]: the umask is process-wide.
static UMASK: Mutex<()> = Mutex::new(());

/// Runs `f` with the process umask set to `mask` (a child spawned in `f` inherits it), then
/// restores the previous umask.
pub fn with_umask<T>(mask: nix::sys::stat::Mode, f: impl FnOnce() -> T) -> T {
    let _guard = UMASK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let old = nix::sys::stat::umask(mask);
    let out = f();
    nix::sys::stat::umask(old);
    out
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

pub fn send(s: &mut UnixStream, request: &Request) {
    s.write_all(&encode(request).unwrap()).unwrap();
}

pub fn send_raw(s: &mut UnixStream, bytes: &[u8]) {
    s.write_all(bytes).unwrap();
}

/// The next reply, or `None` at EOF.
pub fn read_reply(s: &mut UnixStream) -> Option<Reply> {
    let mut header = [0u8; 4];
    match s.read_exact(&mut header) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return None,
        Err(e) => panic!("read failed: {e}"),
    }
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).unwrap()];
    s.read_exact(&mut body).unwrap();
    Some(decode_reply(&body).unwrap())
}

/// Asserts the connection is at EOF (the Helper closed it) without more bytes.
pub fn assert_eof(s: &mut UnixStream) {
    let mut rest = Vec::new();
    match s.read_to_end(&mut rest) {
        Ok(_) => assert!(
            rest.is_empty(),
            "extra bytes after the last reply: {rest:?}"
        ),
        Err(e) => assert_eq!(
            e.kind(),
            std::io::ErrorKind::ConnectionReset,
            "expected EOF: {e}"
        ),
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
    pub fn session(&self) -> UnixStream {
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
