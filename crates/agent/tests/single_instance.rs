//! Task 037: one Agent per user. The `agent.lock` flock (`platform::InstanceLock`), the second
//! launch's hand-over (`agent::instance::start`, `runtime::handover`) against a served control
//! socket and against test servers that answer wrongly or not at all, and real `agent`
//! processes: a holder killed with SIGKILL, a second launch, a `--ping-helper` and two launches at once.
//! The process tests need a logged-in GUI session (as `tray_quit.rs`) and a debug build
//! (`--test-mach-service`); their temp `HOME` sits under `/tmp`, so the socket path fits in
//! 103 bytes.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener as StdListener, UnixStream as StdStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use agent::instance::{Start, start};
use agent::runtime::control::{ControlSignature, OsPeers, Router, ServerConfig, bind, serve};
use agent::runtime::handover::{HandoverClient, check_peer, exchange};
use agent::runtime::{UiMsg, UiSink};
use agent::{InstanceLock, NotRespondingAlert};
use ocui_core::control::{
    ActivateTarget, CONTROL_SOCKET_NAME, ControlError, ControlReply, decode_request,
};
use ocui_core::instance::{
    DEADLINES, Deadlines, HANDOVER_DEADLINE, LOCK_FILE_NAME, LockProblem, LockTry,
    NOT_RESPONDING_TEXT, NoAnswer, STARTING_DEADLINE,
};
use ocui_core::ipc::{PeerPolicy, encode};

const WAIT: Duration = Duration::from_secs(10);
const SHORT: Duration = Duration::from_millis(300);
/// Both claim bounds `SHORT` (037's single deadline, for the tests that expect the alert).
const SHORT_BOTH: Deadlines = Deadlines {
    answer: SHORT,
    starting: SHORT,
};
/// The product's answer deadline as both bounds.
const D_BOTH: Deadlines = Deadlines {
    answer: HANDOVER_DEADLINE,
    starting: HANDOVER_DEADLINE,
};
/// Task 037.01 D3: one launch pair's wait — the loser hands over within `STARTING_DEADLINE`
/// (10 s; the gate measured a 3.764 s lock-to-serving stall) plus 5 s for its exec and exit.
const PAIR_WAIT: Duration = Duration::from_secs(STARTING_DEADLINE.as_secs() + 5);

fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// A temp dir under `/tmp` (short paths: a Unix socket path holds at most 103 bytes).
fn short_tempdir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oc")
        .tempdir_in("/tmp")
        .unwrap()
}

/// The alert a test sees: each text shown.
#[derive(Default)]
struct FakeAlert(RefCell<Vec<String>>);

impl NotRespondingAlert for FakeAlert {
    fn show(&self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }
}

impl FakeAlert {
    fn shown(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

/// A first Agent in this process: the lock taken and the control socket served with a channel
/// for the main thread.
struct Holder {
    dir: PathBuf,
    _tmp: tempfile::TempDir,
    _lock: InstanceLock,
    rx: Receiver<UiMsg>,
    _rt: tokio::runtime::Runtime,
}

fn holder() -> Holder {
    let tmp = short_tempdir();
    let dir = tmp.path().join("data");
    let LockTry::Acquired(lock) = InstanceLock::acquire(&dir) else {
        panic!("the holder takes the lock")
    };
    let (rx, rt) = serve_on(&dir);
    Holder {
        dir,
        _tmp: tmp,
        _lock: lock,
        rx,
        _rt: rt,
    }
}

/// Binds the control socket in `dir` and serves it as the Agent does (dev build: no signature
/// check); `Activate` reaches the returned channel. Serves until the runtime drops.
fn serve_on(dir: &Path) -> (Receiver<UiMsg>, tokio::runtime::Runtime) {
    let (listener, socket) = bind(dir).unwrap();
    std::mem::forget(socket);
    let (tx, rx) = mpsc::channel();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    agent::runtime::spawn_traced(
        rt.handle(),
        serve(
            listener,
            ServerConfig {
                policy: PeerPolicy {
                    allowed_uid: euid(),
                },
                signature: ControlSignature::Disabled,
                peers: Arc::new(OsPeers),
                deadline: Duration::from_secs(5),
                activate: Arc::new(agent::runtime::control::ActivateGate::new()),
            },
            Arc::new(ChanSink(Mutex::new(tx))),
            Arc::new(Router::new()),
        ),
    );
    (rx, rt)
}

fn dev_ino(path: &Path) -> (u64, u64) {
    let m = fs::symlink_metadata(path).unwrap();
    (m.dev(), m.ino())
}

/// AC1 / §13 line 1: a second launch while the holder runs sends `Activate { Menu }` and exits
/// 0; nothing new is bound or locked, no alert.
#[test]
fn second_launch_hands_over_menu_and_exits_0() {
    let h = holder();
    let sock = h.dir.join(CONTROL_SOCKET_NAME);
    let before = (dev_ino(&sock), dev_ino(&h.dir.join(LOCK_FILE_NAME)));
    let alert = FakeAlert::default();
    let logs = ocui_test_support::capture_logs();
    let got = start(Some(&h.dir), ActivateTarget::Menu, DEADLINES, &alert);
    assert!(matches!(got, Start::Exit(0)), "{got:?}");
    assert_eq!(
        h.rx.recv_timeout(WAIT).unwrap(),
        UiMsg::Activate(ActivateTarget::Menu)
    );
    assert!(h.rx.recv_timeout(Duration::from_millis(100)).is_err());
    assert_eq!(alert.shown(), Vec::<String>::new());
    assert_eq!(
        (dev_ino(&sock), dev_ino(&h.dir.join(LOCK_FILE_NAME))),
        before
    );
    let text = logs.text();
    assert!(
        text.contains("event=\"handed_over\" what=\"menu\""),
        "{text}"
    );
    assert!(!text.contains('/'), "{text}");
}

/// AC2 / §13 line 2: with `--settings` the hand-over carries `Settings`.
#[test]
fn settings_launch_hands_over_settings() {
    let h = holder();
    let alert = FakeAlert::default();
    let got = start(Some(&h.dir), ActivateTarget::Settings, DEADLINES, &alert);
    assert!(matches!(got, Start::Exit(0)), "{got:?}");
    assert_eq!(
        h.rx.recv_timeout(WAIT).unwrap(),
        UiMsg::Activate(ActivateTarget::Settings)
    );
    assert_eq!(alert.shown(), Vec::<String>::new());
}

/// A lock held by this test in a fresh dir; the dir's control socket is left to the caller.
fn locked_dir() -> (tempfile::TempDir, PathBuf, InstanceLock) {
    let tmp = short_tempdir();
    let dir = tmp.path().join("data");
    let LockTry::Acquired(lock) = InstanceLock::acquire(&dir) else {
        panic!()
    };
    (tmp, dir, lock)
}

/// A test server on `dir`'s socket: each accepted connection is handed to `serve_one` on its
/// own thread (the listener runs until the test process ends).
fn test_server(dir: &Path, serve_one: fn(StdStream)) {
    let listener = StdListener::bind(dir.join(CONTROL_SOCKET_NAME)).unwrap();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || serve_one(s));
        }
    });
}

fn write_reply(s: &mut StdStream, r: &ControlReply) {
    let _ = s.write_all(&encode(r).unwrap());
}

/// Reads one frame's body.
fn read_frame(s: &mut StdStream) -> Option<Vec<u8>> {
    let mut h = [0u8; 4];
    s.read_exact(&mut h).ok()?;
    let mut b = vec![0u8; u32::from_be_bytes(h) as usize];
    s.read_exact(&mut b).ok()?;
    Some(b)
}

fn hold_open(mut s: StdStream) {
    let mut buf = [0u8; 64];
    while matches!(s.read(&mut buf), Ok(n) if n > 0) {}
}

fn hello_then_silent(mut s: StdStream) {
    let _ = read_frame(&mut s);
    write_reply(&mut s, &ControlReply::Hello { version: 1 });
    hold_open(s);
}

/// AC3 / §13 line 3: the lock is held and the socket (a) is absent, (b) accepts and never
/// writes, (c) is never accepted on (backlog only), (d) answers `Hello` and then nothing → the
/// alert once with the exact text, exit 1, one `instance_not_responding` line. Task 037.01: the
/// absent socket (the holder still starting) is waited for until the starting bound (3 × SHORT
/// here; lower bound only, the upper one is pinned on the fake clock in `ocui_core::instance`);
/// a reached socket alerts after the answer bound (SHORT) and not much later.
#[test]
fn unresponsive_holder_alerts_and_exits_1() {
    type Setup = fn(&Path) -> Option<StdListener>;
    let cases: [(&str, Setup, &str); 4] = [
        ("absent", |_| None, "absent"),
        (
            "never writes",
            |d| {
                test_server(d, hold_open);
                None
            },
            "timeout",
        ),
        (
            "never accepts",
            |d| Some(StdListener::bind(d.join(CONTROL_SOCKET_NAME)).unwrap()),
            "timeout",
        ),
        (
            "hello only",
            |d| {
                test_server(d, hello_then_silent);
                None
            },
            "timeout",
        ),
    ];
    for (name, setup, last) in cases {
        let (_tmp, dir, _lock) = locked_dir();
        let _listener = setup(&dir);
        let alert = FakeAlert::default();
        let logs = ocui_test_support::capture_logs();
        let t0 = Instant::now();
        let deadlines = Deadlines {
            answer: SHORT,
            starting: SHORT * 3,
        };
        let got = start(Some(&dir), ActivateTarget::Menu, deadlines, &alert);
        let took = t0.elapsed();
        assert!(matches!(got, Start::Exit(1)), "{name}: {got:?}");
        assert_eq!(alert.shown(), [NOT_RESPONDING_TEXT], "{name}");
        assert_eq!(
            NOT_RESPONDING_TEXT,
            "OpenConnect UI is already running but not responding"
        );
        if last == "absent" {
            assert!(took >= SHORT * 3, "{name}: {took:?}");
        } else {
            assert!(
                took >= SHORT && took < SHORT + Duration::from_millis(500),
                "{name}: {took:?}"
            );
        }
        let text = logs.text();
        assert_eq!(count(&text, "instance_not_responding"), 1, "{name}: {text}");
        assert!(
            text.contains(&format!(
                "event=\"instance_not_responding\" last=\"{last}\""
            )),
            "{name}: {text}"
        );
        assert!(!text.contains('/'), "{name}: {text}");
    }
}

/// Plan fix F2 H6: a holder whose control socket answers every connection `TooManyClients` for
/// the whole deadline (as 036's server does: the error is written before any read, then the
/// connection closes) → the alert, exit 1. The last attempt's kind is `bad_reply` (the error
/// frame was read) or `closed` (the server's close reset the connection first); nothing else.
/// Task 037.01: an attempt the deadline cuts (`Timeout`) no longer replaces that kind; the
/// deadline is the product's 2 s (the gate ran this test 0.94 s for 300 ms), with no upper
/// bound on the wall time.
#[test]
fn busy_control_socket_until_deadline_alerts() {
    let (_tmp, dir, _lock) = locked_dir();
    test_server(&dir, |mut s| {
        write_reply(
            &mut s,
            &ControlReply::Error {
                error: ControlError::TooManyClients,
            },
        );
    });
    let alert = FakeAlert::default();
    let logs = ocui_test_support::capture_logs();
    let t0 = Instant::now();
    let got = start(Some(&dir), ActivateTarget::Menu, D_BOTH, &alert);
    let took = t0.elapsed();
    assert!(matches!(got, Start::Exit(1)), "{got:?}");
    assert!(took >= HANDOVER_DEADLINE, "{took:?}");
    assert_eq!(alert.shown(), [NOT_RESPONDING_TEXT]);
    let text = logs.text();
    assert_eq!(count(&text, "instance_not_responding"), 1, "{text}");
    assert!(
        ["bad_reply", "closed"]
            .iter()
            .any(|k| text.contains(&format!("event=\"instance_not_responding\" last=\"{k}\""))),
        "{text}"
    );
}

/// Task 037.01 AC5 (real ports): the gate's race. The lock is held and the socket is bound and
/// served only `HANDOVER_DEADLINE + 500 ms` later (the holder still starting; `sleep` waits at
/// least that long, so the bind always comes after the answer deadline). The launch keeps
/// waiting (socket absent) and hands over: exit 0, `Activate(Menu)`, no alert. Under 037's single
/// 2 s deadline it gave up with the alert and exit 1.
#[test]
fn holder_bound_after_the_answer_deadline_hands_over() {
    let (_tmp, dir, _lock) = locked_dir();
    let late = HANDOVER_DEADLINE + Duration::from_millis(500);
    let (tx, rx) = mpsc::channel();
    let bind_dir = dir.clone();
    let binder = std::thread::spawn(move || {
        std::thread::sleep(late);
        tx.send(serve_on(&bind_dir)).unwrap();
    });
    let alert = FakeAlert::default();
    let logs = ocui_test_support::capture_logs();
    let t0 = Instant::now();
    let got = start(
        Some(&dir),
        ActivateTarget::Menu,
        Deadlines {
            answer: HANDOVER_DEADLINE,
            starting: WAIT,
        },
        &alert,
    );
    let took = t0.elapsed();
    binder.join().unwrap();
    let (ui, _rt) = rx.recv().unwrap();
    assert!(matches!(got, Start::Exit(0)), "{got:?}");
    assert!(took >= late, "{took:?}");
    assert_eq!(
        ui.recv_timeout(WAIT).unwrap(),
        UiMsg::Activate(ActivateTarget::Menu)
    );
    assert_eq!(alert.shown(), Vec::<String>::new());
    let text = logs.text();
    assert_eq!(count(&text, "handed_over"), 1, "{text}");
    assert_eq!(count(&text, "instance_not_responding"), 0, "{text}");
}

/// Task 037.01 N1 (§8b 1–3, §13 Guards row): the credential-read classifier over a table made
/// here. Only the same uid goes on; another uid and every read error other than `ENOTCONN` are
/// `Peer`; `ENOTCONN` (the peer already closed) is `Closed`.
#[test]
fn credential_read_classifier_table() {
    let me = euid();
    let errno = |n: i32| -> std::io::Result<u32> { Err(std::io::Error::from_raw_os_error(n)) };
    let cases: [(&str, std::io::Result<u32>, Result<(), NoAnswer>); 7] = [
        ("same uid", Ok(me), Ok(())),
        ("other uid", Ok(me.wrapping_add(1)), Err(NoAnswer::Peer)),
        ("ENOTCONN", errno(libc::ENOTCONN), Err(NoAnswer::Closed)),
        (
            "NotConnected kind",
            Err(std::io::ErrorKind::NotConnected.into()),
            Err(NoAnswer::Closed),
        ),
        ("EINVAL", errno(libc::EINVAL), Err(NoAnswer::Peer)),
        ("EBADF", errno(libc::EBADF), Err(NoAnswer::Peer)),
        ("ECONNRESET", errno(libc::ECONNRESET), Err(NoAnswer::Peer)),
    ];
    for (name, cred, want) in cases {
        assert_eq!(check_peer(cred, me), want, "{name}");
    }
    if me != 0 {
        assert_eq!(check_peer(Ok(me), 0), Err(NoAnswer::Peer), "expected uid 0");
    }
}

/// Task 037.01 N1 on a real socket: the server accepts and drops the stream, then signals; only
/// then the client reads the peer's uid → `ENOTCONN` → `Closed` (037's mapping gave `Peer`).
/// Nothing is written: `exchange` returns on this error before its first write.
#[test]
fn peer_closed_before_the_credential_read_is_closed() {
    let tmp = short_tempdir();
    let path = tmp.path().join(CONTROL_SOCKET_NAME);
    let listener = StdListener::bind(&path).unwrap();
    let (tx, rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        drop(s);
        tx.send(()).unwrap();
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let got = rt.block_on(async {
        let stream = tokio::net::UnixStream::connect(&path).await.unwrap();
        rx.recv().unwrap();
        check_peer(stream.peer_cred().map(|c| c.uid()), euid())
    });
    server.join().unwrap();
    assert_eq!(got, Err(NoAnswer::Closed));
}

/// G4: the client counts only `Hello { version: 1 }` then `Activated {}` as an answer (servers
/// made here); the uid of the socket's peer must be the expected one.
#[test]
fn handover_refuses_every_other_reply() {
    type Serve = fn(StdStream);
    let cases: [(&str, Serve, NoAnswer); 5] = [
        (
            "hello v2",
            |mut s| {
                let _ = read_frame(&mut s);
                write_reply(&mut s, &ControlReply::Hello { version: 2 });
            },
            NoAnswer::BadReply,
        ),
        (
            "error after hello",
            |mut s| {
                let _ = read_frame(&mut s);
                write_reply(&mut s, &ControlReply::Hello { version: 1 });
                let _ = read_frame(&mut s);
                write_reply(
                    &mut s,
                    &ControlReply::Error {
                        error: ControlError::UnknownMessage,
                    },
                );
            },
            NoAnswer::BadReply,
        ),
        (
            "profiles instead of activated",
            |mut s| {
                let _ = read_frame(&mut s);
                write_reply(&mut s, &ControlReply::Hello { version: 1 });
                let _ = read_frame(&mut s);
                write_reply(&mut s, &ControlReply::NotConnected {});
            },
            NoAnswer::BadReply,
        ),
        (
            "eof after hello",
            |mut s| {
                let _ = read_frame(&mut s);
                write_reply(&mut s, &ControlReply::Hello { version: 1 });
                let _ = read_frame(&mut s);
            },
            NoAnswer::Closed,
        ),
        (
            "70 KiB header",
            |mut s| {
                let _ = read_frame(&mut s);
                let _ = s.write_all(&(70 * 1024u32).to_be_bytes());
                hold_open(s);
            },
            NoAnswer::BadReply,
        ),
    ];
    let rt = tokio::runtime::Runtime::new().unwrap();
    for (name, serve_one, want) in cases {
        let tmp = short_tempdir();
        test_server(tmp.path(), serve_one);
        let path = tmp.path().join(CONTROL_SOCKET_NAME);
        let got = rt.block_on(exchange(&path, euid(), ActivateTarget::Menu));
        assert_eq!(got, Err(want), "{name}");
    }
    // The peer's uid is not the expected one.
    let tmp = short_tempdir();
    test_server(tmp.path(), hello_then_silent);
    let path = tmp.path().join(CONTROL_SOCKET_NAME);
    assert_eq!(
        rt.block_on(exchange(&path, euid() + 1, ActivateTarget::Menu)),
        Err(NoAnswer::Peer)
    );
    // A file that is not a socket, and a stale socket nobody listens on.
    let tmp = short_tempdir();
    let path = tmp.path().join(CONTROL_SOCKET_NAME);
    fs::write(&path, b"").unwrap();
    assert_eq!(
        rt.block_on(exchange(&path, euid(), ActivateTarget::Menu)),
        Err(NoAnswer::Absent)
    );
    let tmp = short_tempdir();
    let path = tmp.path().join(CONTROL_SOCKET_NAME);
    drop(StdListener::bind(&path).unwrap());
    assert_eq!(
        rt.block_on(exchange(&path, euid(), ActivateTarget::Menu)),
        Err(NoAnswer::Refused)
    );
}

/// G4: the client sends `Hello` and then `Activate { what }`, nothing else.
#[test]
fn handover_sends_hello_then_activate() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let tmp = short_tempdir();
    let (tx, rx) = mpsc::channel::<Vec<Vec<u8>>>();
    let listener = StdListener::bind(tmp.path().join(CONTROL_SOCKET_NAME)).unwrap();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let a = read_frame(&mut s).unwrap();
        write_reply(&mut s, &ControlReply::Hello { version: 1 });
        let b = read_frame(&mut s).unwrap();
        write_reply(&mut s, &ControlReply::Activated {});
        tx.send(vec![a, b]).unwrap();
    });
    let path = tmp.path().join(CONTROL_SOCKET_NAME);
    assert_eq!(
        rt.block_on(exchange(&path, euid(), ActivateTarget::Settings)),
        Ok(())
    );
    let frames = rx.recv_timeout(WAIT).unwrap();
    assert_eq!(
        decode_request(&frames[0]).unwrap(),
        ocui_core::control::ControlRequest::Hello { version: 1 }
    );
    assert_eq!(
        decode_request(&frames[1]).unwrap(),
        ocui_core::control::ControlRequest::Activate {
            what: ActivateTarget::Settings
        }
    );
}

/// The exchange runs on the client's worker thread, and its budget ends it (`Timeout`).
#[test]
fn handover_runs_off_the_calling_thread() {
    let tmp = short_tempdir();
    test_server(tmp.path(), hello_then_silent);
    let client = HandoverClient::new(tmp.path().join(CONTROL_SOCKET_NAME), euid()).unwrap();
    assert_ne!(client.worker_thread(), std::thread::current().id());
    let t0 = Instant::now();
    assert_eq!(
        client.activate(ActivateTarget::Menu, SHORT),
        Err(NoAnswer::Timeout)
    );
    assert!(t0.elapsed() < SHORT + Duration::from_millis(300));
}

/// AC4 (in process): the lock is free again once its holder drops it.
#[test]
fn lock_is_released_when_the_holder_drops() {
    let tmp = short_tempdir();
    let dir = tmp.path().join("data");
    let LockTry::Acquired(first) = InstanceLock::acquire(&dir) else {
        panic!()
    };
    assert!(matches!(InstanceLock::acquire(&dir), LockTry::Held));
    drop(first);
    assert!(matches!(InstanceLock::acquire(&dir), LockTry::Acquired(_)));
}

/// AC5 (a): two threads released together by a barrier race for the lock, 20 times: exactly one
/// takes it (flock conflicts between two open files of one process).
#[test]
fn two_threads_race_for_the_lock_20_times() {
    for i in 0..20 {
        let tmp = short_tempdir();
        let dir = Arc::new(tmp.path().join("data"));
        fs::create_dir(&*dir).unwrap();
        fs::set_permissions(&*dir, fs::Permissions::from_mode(0o700)).unwrap();
        let gate = Arc::new(Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (dir, gate) = (Arc::clone(&dir), Arc::clone(&gate));
                std::thread::spawn(move || {
                    gate.wait();
                    InstanceLock::acquire(&dir)
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let acquired = results
            .iter()
            .filter(|r| matches!(r, LockTry::Acquired(_)))
            .count();
        let held = results
            .iter()
            .filter(|r| matches!(r, LockTry::Held))
            .count();
        assert_eq!((acquired, held), (1, 1), "iteration {i}");
    }
}

/// §8 edge 1 (Known limit 1): a lock file deleted while held lets a second lock in.
#[test]
fn deleted_lock_file_lets_a_second_lock_in() {
    let tmp = short_tempdir();
    let dir = tmp.path().join("data");
    let LockTry::Acquired(_first) = InstanceLock::acquire(&dir) else {
        panic!()
    };
    fs::remove_file(dir.join(LOCK_FILE_NAME)).unwrap();
    assert!(matches!(InstanceLock::acquire(&dir), LockTry::Acquired(_)));
}

/// §8 edge 2: an unusable lock location → the launch runs without the lock, a warning with
/// its kind and no path, no alert.
#[test]
fn unusable_lock_location_runs_without_lock() {
    type Setup = fn(&Path) -> PathBuf;
    let cases: [(&str, Setup, LockProblem); 6] = [
        (
            "parent missing",
            |t| t.join("missing/data"),
            LockProblem::Dir,
        ),
        (
            "dir is a file",
            |t| {
                fs::write(t.join("data"), b"").unwrap();
                t.join("data")
            },
            LockProblem::Dir,
        ),
        (
            "dir is a symlink",
            |t| {
                fs::create_dir(t.join("real")).unwrap();
                std::os::unix::fs::symlink(t.join("real"), t.join("data")).unwrap();
                t.join("data")
            },
            LockProblem::Dir,
        ),
        (
            "lock file is a directory",
            |t| {
                let d = t.join("data");
                fs::create_dir(&d).unwrap();
                fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
                fs::create_dir(d.join("agent.lock")).unwrap();
                d
            },
            LockProblem::Open,
        ),
        (
            "lock file is a symlink",
            |t| {
                let d = t.join("data");
                fs::create_dir(&d).unwrap();
                fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
                fs::write(t.join("elsewhere"), b"").unwrap();
                std::os::unix::fs::symlink(t.join("elsewhere"), d.join("agent.lock")).unwrap();
                d
            },
            LockProblem::Open,
        ),
        (
            "lock file is a socket",
            |t| {
                let d = t.join("data");
                fs::create_dir(&d).unwrap();
                fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
                std::mem::forget(StdListener::bind(d.join("agent.lock")).unwrap());
                d
            },
            LockProblem::Open,
        ),
    ];
    for (name, setup, kind) in cases {
        let tmp = short_tempdir();
        let dir = setup(tmp.path());
        assert!(
            matches!(InstanceLock::acquire(&dir), LockTry::Unavailable(k) if k == kind),
            "{name}"
        );
        let alert = FakeAlert::default();
        let logs = ocui_test_support::capture_logs();
        let got = start(Some(&dir), ActivateTarget::Menu, SHORT_BOTH, &alert);
        assert!(matches!(got, Start::Run(None)), "{name}: {got:?}");
        assert_eq!(alert.shown(), Vec::<String>::new(), "{name}");
        let text = logs.text();
        assert!(
            text.contains(&format!(
                "event=\"instance_lock_unavailable\" kind=\"{}\"",
                kind.kind()
            )),
            "{name}: {text}"
        );
        assert!(!text.contains('/'), "{name}: {text}");
    }
    // No usable home.
    let alert = FakeAlert::default();
    assert!(matches!(
        start(None, ActivateTarget::Menu, SHORT_BOTH, &alert),
        Start::Run(None)
    ));
}

/// §8 edge 2: Application Support not writable (mode 0500 on the parent the data directory is
/// made in) → `Dir`.
#[test]
fn read_only_parent_is_unavailable() {
    let tmp = short_tempdir();
    let parent = tmp.path().join("ro");
    fs::create_dir(&parent).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();
    let got = InstanceLock::acquire(&parent.join("data"));
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    if euid() == 0 {
        return; // root writes anywhere
    }
    assert!(
        matches!(got, LockTry::Unavailable(LockProblem::Dir)),
        "{got:?}"
    );
}

/// Stored data: `agent.lock` is empty and mode 0600; a pre-existing 0644 file gets 0600 and
/// keeps its content.
#[test]
fn lock_file_is_0600_and_empty() {
    let tmp = short_tempdir();
    let dir = tmp.path().join("data");
    let LockTry::Acquired(lock) = InstanceLock::acquire(&dir) else {
        panic!()
    };
    let meta = fs::metadata(dir.join(LOCK_FILE_NAME)).unwrap();
    assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
    assert_eq!(meta.len(), 0);
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    drop(lock);
    let file = dir.join(LOCK_FILE_NAME);
    fs::write(&file, b"x").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let LockTry::Acquired(_lock) = InstanceLock::acquire(&dir) else {
        panic!()
    };
    let meta = fs::metadata(&file).unwrap();
    assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
    assert_eq!(fs::read(&file).unwrap(), b"x");
}

/// The lock's descriptor is close-on-exec: a child the Agent starts does not keep the lock.
#[test]
fn lock_fd_is_close_on_exec() {
    let tmp = short_tempdir();
    let LockTry::Acquired(lock) = InstanceLock::acquire(&tmp.path().join("data")) else {
        panic!()
    };
    let flags = nix::fcntl::fcntl(lock.as_fd(), nix::fcntl::FcntlArg::F_GETFD).unwrap();
    assert!(nix::fcntl::FdFlag::from_bits_truncate(flags).contains(nix::fcntl::FdFlag::FD_CLOEXEC));
}

/// The lock is a `flock` (not an fcntl lock): a raw `flock` on another open file conflicts.
#[test]
fn lock_conflicts_with_a_raw_flock() {
    let tmp = short_tempdir();
    let dir = tmp.path().join("data");
    let LockTry::Acquired(_lock) = InstanceLock::acquire(&dir) else {
        panic!()
    };
    let other = fs::File::open(dir.join(LOCK_FILE_NAME)).unwrap();
    let Err((_, errno)) =
        nix::fcntl::Flock::lock(other, nix::fcntl::FlockArg::LockExclusiveNonblock)
    else {
        panic!("a raw flock got the held lock")
    };
    assert_eq!(errno, nix::errno::Errno::EWOULDBLOCK);
}

// ---- real `agent` processes ----

/// Kills its children on every exit path.
struct Kids(Vec<Child>);

impl Drop for Kids {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn absent_service() -> String {
    format!(
        "{}.test.absent.{}",
        ocui_core::BUNDLE_ID,
        std::process::id()
    )
}

/// A temp `HOME` with `Library/Application Support`, so the Agent's data dir can be made.
fn agent_home() -> tempfile::TempDir {
    let home = short_tempdir();
    fs::create_dir_all(home.path().join("Library/Application Support")).unwrap();
    home
}

fn data_dir(home: &Path) -> PathBuf {
    home.join("Library/Application Support")
        .join(ocui_core::BUNDLE_ID)
}

fn agent(home: &Path, args: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .env("HOME", home)
        .args(args)
        .arg("--test-mach-service")
        .arg(absent_service())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Every Agent log line written under `home` so far.
fn log_text(home: &Path) -> String {
    let dir = ocui_core::logging::agent_log_dir(home);
    let Ok(entries) = fs::read_dir(dir) else {
        return String::new();
    };
    let mut out = String::new();
    for e in entries.flatten() {
        out.push_str(&fs::read_to_string(e.path()).unwrap_or_default());
    }
    out
}

fn count(text: &str, event: &str) -> usize {
    text.matches(&format!("event=\"{event}\"")).count()
}

/// Waits until `pred` holds, or fails naming `what`.
fn wait_for(what: &str, mut pred: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !pred() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn serving(home: &Path) -> bool {
    StdStream::connect(data_dir(home).join(CONTROL_SOCKET_NAME)).is_ok()
}

/// A holder Agent that stays up (it quits through Quit after 60 s), once its socket serves.
fn running_holder(home: &Path, kids: &mut Kids, extra: &[&str]) {
    let mut args = vec!["--perf-quit-after-secs", "60"];
    args.extend_from_slice(extra);
    kids.0.push(agent(home, &args));
    wait_for("the holder's control socket", || {
        serving(home) && count(&log_text(home), "control_socket_serving") == 1
    });
}

/// Waits at most `limit` for `child` to exit.
fn exit_within(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let end = Instant::now() + limit;
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return Some(s);
        }
        if Instant::now() > end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stdout_of(child: &mut Child) -> String {
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    out
}

/// The start-up events only a starting Agent writes (closed list).
const START_UP_EVENTS: [&str; 8] = [
    "profiles_loaded",
    "profiles_load_failed",
    "profiles_open_failed",
    "app_settings_loaded",
    "app_settings_open_failed",
    "control_socket_serving",
    "launch_connect",
    "launch_connect_skipped",
];

/// Plan fix F3 (AC1 / §13 line 1 by process): a second launch while a holder runs exits 0
/// before any start-up work: no `tray-ready`, one `handed_over`, every start-up event count
/// unchanged, the holder's socket untouched. `--settings` so the holder opens no modal menu.
#[test]
fn second_launch_process_exits_before_start_up() {
    let home = agent_home();
    let mut kids = Kids(Vec::new());
    running_holder(home.path(), &mut kids, &[]);
    let sock = data_dir(home.path()).join(CONTROL_SOCKET_NAME);
    let before_sock = dev_ino(&sock);
    let before = log_text(home.path());
    let mut b = agent(home.path(), &["--settings", "--self-test-quit"]);
    let status = exit_within(&mut b, WAIT);
    let out = stdout_of(&mut b);
    kids.0.push(b);
    assert_eq!(status.and_then(|s| s.code()), Some(0), "{out}");
    assert_eq!(out, "", "the second launch made no tray");
    let after = log_text(home.path());
    assert_eq!(count(&after, "handed_over"), 1, "{after}");
    assert_eq!(count(&after, "instance_not_responding"), 0, "{after}");
    for e in START_UP_EVENTS {
        assert_eq!(count(&after, e), count(&before, e), "{e}: {after}");
    }
    assert_eq!(dev_ino(&sock), before_sock);
    assert!(serving(home.path()));
}

/// Plan fix F3b: `--ping-helper` takes no lock: with the lock held it still pings (exit 1, no
/// Helper) and does not hand over.
#[test]
fn ping_helper_with_the_lock_held_takes_no_lock() {
    let home = agent_home();
    let mut kids = Kids(Vec::new());
    running_holder(home.path(), &mut kids, &[]);
    let mut p = agent(home.path(), &["--ping-helper", "--timeout-ms", "200"]);
    let status = exit_within(&mut p, WAIT);
    let mut err = String::new();
    p.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    kids.0.push(p);
    assert_eq!(status.and_then(|s| s.code()), Some(1));
    assert!(
        err.starts_with("agent: cannot reach the Helper at "),
        "{err}"
    );
    assert_eq!(count(&log_text(home.path()), "handed_over"), 0);
}

/// AC4 / §13 line 4: after the holder is killed with SIGKILL, the next launch takes the lock and runs.
#[test]
fn after_sigkill_the_next_launch_runs() {
    let home = agent_home();
    let mut kids = Kids(Vec::new());
    running_holder(home.path(), &mut kids, &[]);
    let mut a = kids.0.pop().unwrap();
    a.kill().unwrap();
    a.wait().unwrap();
    let mut b = agent(home.path(), &["--self-test-quit"]);
    let status = exit_within(&mut b, Duration::from_secs(30));
    let out = stdout_of(&mut b);
    kids.0.push(b);
    assert_eq!(status.and_then(|s| s.code()), Some(0));
    assert_eq!(out, "tray-ready\n");
    assert_eq!(count(&log_text(home.path()), "instance_lock_taken"), 2);
}

/// The first exec of a freshly linked `agent` can wait about 10 s in `_dyld_start` while macOS
/// checks the new binary. One `agent --help` (it exits from clap before any start-up work) is
/// run to its end first, within 120 s, so the timed launches below don't pay that wait.
fn warm_up_binary() {
    let mut c = Command::new(env!("CARGO_BIN_EXE_agent"))
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let status = exit_within(&mut c, Duration::from_secs(120));
    if status.is_none() {
        let _ = c.kill();
        let _ = c.wait();
    }
    assert_eq!(status.and_then(|s| s.code()), Some(0), "agent --help");
}

/// Kills both children and returns their stdout and stderr, for a failure message.
fn outputs_of(kids: &mut Kids) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for (k, c) in kids.0.iter_mut().enumerate() {
        let _ = c.kill();
        let _ = c.wait();
        let (mut o, mut e) = (String::new(), String::new());
        if let Some(mut p) = c.stdout.take() {
            let _ = p.read_to_string(&mut o);
        }
        if let Some(mut p) = c.stderr.take() {
            let _ = p.read_to_string(&mut e);
        }
        let _ = writeln!(out, "[child {k}] stdout: {o:?} stderr: {e:?}");
    }
    out
}

/// AC5 (b) / §13 line 5: two Agents started together, 20 times: exactly one exits (0, handed
/// over, never "not responding") while the other runs and serves its socket. Each iteration
/// waits at most `PAIR_WAIT` (15 s) (after [`warm_up_binary`]); both children are killed on
/// every exit path.
#[test]
fn two_agents_launched_together_one_runs_20_times() {
    warm_up_binary();
    for i in 0..20 {
        let home = agent_home();
        let args = ["--settings", "--perf-quit-after-secs", "60"];
        let mut kids = Kids(vec![agent(home.path(), &args), agent(home.path(), &args)]);
        let end = Instant::now() + PAIR_WAIT;
        let exited = loop {
            let done: Vec<usize> = (0..2)
                .filter(|&k| kids.0[k].try_wait().unwrap().is_some())
                .collect();
            if !done.is_empty() {
                break done;
            }
            if Instant::now() >= end {
                let outputs = outputs_of(&mut kids);
                panic!(
                    "iteration {i}: neither launch ended within {PAIR_WAIT:?}\n{outputs}log: {}",
                    log_text(home.path())
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(exited.len(), 1, "iteration {i}: both ended");
        let loser = exited[0];
        let status = kids.0[loser].wait().unwrap();
        assert_eq!(status.code(), Some(0), "iteration {i}");
        assert!(
            kids.0[1 - loser].try_wait().unwrap().is_none(),
            "iteration {i}: the runner is still up"
        );
        wait_for("the runner's socket", || serving(home.path()));
        let text = log_text(home.path());
        assert_eq!(count(&text, "handed_over"), 1, "iteration {i}: {text}");
        assert_eq!(
            count(&text, "instance_not_responding"),
            0,
            "iteration {i}: {text}"
        );
        assert_eq!(
            count(&text, "instance_lock_unavailable"),
            0,
            "iteration {i}: {text}"
        );
        assert_eq!(
            count(&text, "instance_lock_taken"),
            1,
            "iteration {i}: {text}"
        );
    }
}
