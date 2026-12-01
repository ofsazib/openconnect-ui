//! Task 036 T-S1..T-S28, T-LG1 (Guard 1): the Agent's control socket server (`runtime::control`)
//! with a fake controller, injected peer sources and verifiers, and a short frame deadline.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener as StdListener, UnixStream as StdStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent::runtime::control::{
    BindRefusal, ControlReplies, ControlSignature, ControlVerifier, OsPeers, PeerSource, Router,
    ServerConfig, Token, bind, serve,
};
use agent::runtime::{UiMsg, UiSink};
use ocui_core::control::{ControlCommand, ControlError, ControlReply, HelperLink, decode_reply};
use ocui_core::ipc::{PeerPolicy, SignatureFailure};

const DEADLINE: Duration = Duration::from_millis(300);
const WAIT: Duration = Duration::from_secs(5);

fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

/// A served socket: its path, the sink's receiver and the router.
struct Served {
    _dir: tempfile::TempDir,
    path: PathBuf,
    rx: Receiver<UiMsg>,
    router: Arc<Router>,
    _rt: tokio::runtime::Runtime,
}

fn serve_with(policy_uid: u32, signature: ControlSignature, peers: Arc<dyn PeerSource>) -> Served {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (listener, socket) = bind(&data).unwrap();
    let (tx, rx) = mpsc::channel();
    let router = Arc::new(Router::new());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let config = ServerConfig {
        policy: PeerPolicy {
            allowed_uid: policy_uid,
        },
        signature,
        peers,
        deadline: DEADLINE,
    };
    agent::runtime::spawn_traced(
        rt.handle(),
        serve(
            listener,
            config,
            Arc::new(ChanSink(Mutex::new(tx))),
            Arc::clone(&router),
        ),
    );
    Served {
        path: socket.path().to_owned(),
        _dir: dir,
        rx,
        router,
        _rt: rt,
    }
}

fn served() -> Served {
    serve_with(euid(), ControlSignature::Disabled, Arc::new(OsPeers))
}

fn connect(path: &Path) -> StdStream {
    let s = StdStream::connect(path).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    s
}

fn frame(body: &[u8]) -> Vec<u8> {
    let mut f = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    f.extend_from_slice(body);
    f
}

const HELLO: &[u8] = br#"{"type":"Hello","version":1}"#;

/// The next reply, or `None` at end of file.
fn reply(s: &mut StdStream) -> Option<ControlReply> {
    let mut h = [0u8; 4];
    s.read_exact(&mut h).ok()?;
    let mut body = vec![0u8; u32::from_be_bytes(h) as usize];
    s.read_exact(&mut body).ok()?;
    Some(decode_reply(&body).unwrap())
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "compared with `reply`, which is an Option"
)]
fn error(e: ControlError) -> Option<ControlReply> {
    Some(ControlReply::Error { error: e })
}

/// Sends `frames` and returns the first reply after the `Hello` reply (when `hello`), then
/// checks the connection closed.
fn refused_after(path: &Path, hello: bool, raw: &[u8]) -> Option<ControlReply> {
    let mut s = connect(path);
    if hello {
        s.write_all(&frame(HELLO)).unwrap();
        assert_eq!(reply(&mut s), Some(ControlReply::Hello { version: 1 }));
    }
    s.write_all(raw).unwrap();
    let r = reply(&mut s);
    assert_eq!(reply(&mut s), None, "closed after the refusal");
    r
}

fn no_message(rx: &Receiver<UiMsg>) {
    assert!(
        rx.recv_timeout(Duration::from_millis(100)).is_err(),
        "a message reached the controller"
    );
}

/// T-S1, T-L1 shape: mode 0600 in a 0700 dir owned by the euid; `List` reaches the controller
/// and its reply is written.
#[test]
fn socket_modes_and_a_list_round_trip() {
    let s = served();
    let meta = std::fs::symlink_metadata(&s.path).unwrap();
    assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
    assert_eq!(meta.uid(), euid());
    let dir = std::fs::metadata(s.path.parent().unwrap()).unwrap();
    assert_eq!(dir.permissions().mode() & 0o7777, 0o700);
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    assert_eq!(reply(&mut c), Some(ControlReply::Hello { version: 1 }));
    c.write_all(&frame(br#"{"type":"List"}"#)).unwrap();
    let UiMsg::Control(t, ControlCommand::List) = s.rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    let profiles = ControlReply::Profiles {
        profiles: Vec::new(),
        helper: HelperLink::Up,
    };
    assert!(s.router.send(t, profiles.clone()));
    assert_eq!(reply(&mut c), Some(profiles));
    assert_eq!(reply(&mut c), None, "closed after the final reply");
    no_message(&s.rx);
}

/// T-S2: a data directory that is a symlink is refused; nothing is created at its target.
#[test]
fn symlinked_data_dir_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    std::fs::create_dir(&target).unwrap();
    let link = dir.path().join("data");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(matches!(bind(&link), Err(BindRefusal::Dir(_))));
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
}

/// T-S3: a peer of another uid is refused before anything is read.
#[test]
fn other_uid_is_refused_before_reading() {
    let s = serve_with(euid() + 1, ControlSignature::Disabled, Arc::new(OsPeers));
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    assert_eq!(reply(&mut c), error(ControlError::PeerRejected));
    assert_eq!(reply(&mut c), None);
    no_message(&s.rx);
}

/// A peer source with scripted answers.
struct Scripted {
    uid: io::Result<u32>,
    tokens: Mutex<Vec<io::Result<Token>>>,
}

impl PeerSource for Scripted {
    fn uid(&self, _: &tokio::net::UnixStream) -> io::Result<u32> {
        self.uid
            .as_ref()
            .map(|u| *u)
            .map_err(|e| io::Error::new(e.kind(), "scripted"))
    }
    fn token(&self, _: &tokio::net::UnixStream) -> io::Result<Token> {
        let mut t = self.tokens.lock().unwrap();
        if t.len() > 1 {
            t.remove(0)
        } else {
            t[0].as_ref()
                .map(|t| *t)
                .map_err(|e| io::Error::new(e.kind(), "scripted"))
        }
    }
}

fn scripted(uid: io::Result<u32>, tokens: Vec<io::Result<Token>>) -> Arc<dyn PeerSource> {
    Arc::new(Scripted {
        uid,
        tokens: Mutex::new(tokens),
    })
}

/// T-S4: the uid can't be read → refused.
#[test]
fn unreadable_uid_is_refused() {
    let s = serve_with(
        euid(),
        ControlSignature::Disabled,
        scripted(Err(io::ErrorKind::Other.into()), vec![Ok([0; 8])]),
    );
    let mut c = connect(&s.path);
    assert_eq!(reply(&mut c), error(ControlError::PeerRejected));
    no_message(&s.rx);
}

struct Verdict(Result<(), SignatureFailure>);

impl ControlVerifier for Verdict {
    fn verify(&self, _: &Token) -> Result<(), SignatureFailure> {
        self.0
    }
}

/// A verifier type made in this test that panics.
struct Panicking;

impl ControlVerifier for Panicking {
    fn verify(&self, _: &Token) -> Result<(), SignatureFailure> {
        panic!("a verifier no detector knows")
    }
}

/// A verifier that answers after the 2 s deadline.
struct Slow;

impl ControlVerifier for Slow {
    fn verify(&self, _: &Token) -> Result<(), SignatureFailure> {
        std::thread::sleep(Duration::from_secs(3));
        Ok(())
    }
}

/// T-S5, T-S6, T-S7, T-S8: in a team-id build only `Ok` passes; an unsigned or wrongly signed
/// peer, a panic and a timeout are refused before any frame is read.
#[test]
fn signature_check_refusals() {
    let verifiers: Vec<(&str, Arc<dyn ControlVerifier>)> = vec![
        (
            "unsigned",
            Arc::new(Verdict(Err(SignatureFailure::Unsigned))),
        ),
        (
            "requirement",
            Arc::new(Verdict(Err(SignatureFailure::RequirementNotMet))),
        ),
        (
            "invalid",
            Arc::new(Verdict(Err(SignatureFailure::Invalid { status: -1 }))),
        ),
        ("panic", Arc::new(Panicking)),
        ("slow", Arc::new(Slow)),
    ];
    for (what, v) in verifiers {
        let s = serve_with(euid(), ControlSignature::Enforced(v), Arc::new(OsPeers));
        let mut c = connect(&s.path);
        c.write_all(&frame(HELLO)).unwrap();
        assert_eq!(reply(&mut c), error(ControlError::PeerRejected), "{what}");
        no_message(&s.rx);
    }
    // A passing verifier: the session runs.
    let s = serve_with(
        euid(),
        ControlSignature::Enforced(Arc::new(Verdict(Ok(())))),
        Arc::new(OsPeers),
    );
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    assert_eq!(reply(&mut c), Some(ControlReply::Hello { version: 1 }));
}

/// T-S6b: the token read before a frame differs from the checked one → refused; an unreadable
/// token at accept → refused.
#[test]
fn changed_or_unreadable_token_is_refused() {
    let ok: Arc<dyn ControlVerifier> = Arc::new(Verdict(Ok(())));
    let s = serve_with(
        euid(),
        ControlSignature::Enforced(Arc::clone(&ok)),
        scripted(Ok(euid()), vec![Ok([1; 8]), Ok([2; 8])]),
    );
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    assert_eq!(reply(&mut c), error(ControlError::PeerRejected));
    no_message(&s.rx);
    let s = serve_with(
        euid(),
        ControlSignature::Enforced(ok),
        scripted(Ok(euid()), vec![Err(io::ErrorKind::Other.into())]),
    );
    let mut c = connect(&s.path);
    assert_eq!(reply(&mut c), error(ControlError::PeerRejected));
}

/// T-S9..T-S16: each hostile frame gets its error, the connection closes, nothing reaches the
/// controller.
#[test]
fn hostile_frames_are_refused() {
    let s = served();
    let long = format!(
        r#"{{"type":"Connect","profile":{{"Name":"{}"}}}}"#,
        "a".repeat(10_240)
    );
    let rows: Vec<(&str, bool, Vec<u8>, ControlError)> = vec![
        (
            "zero length",
            false,
            vec![0, 0, 0, 0],
            ControlError::Malformed,
        ),
        (
            "bad json",
            true,
            frame(b"{not json"),
            ControlError::Malformed,
        ),
        (
            "non utf-8",
            true,
            frame(&[0xff, 0xfe]),
            ControlError::Malformed,
        ),
        (
            "unknown type",
            true,
            frame(br#"{"type":"Frob"}"#),
            ControlError::UnknownMessage,
        ),
        (
            "extra field",
            true,
            frame(br#"{"type":"List","x":1}"#),
            ControlError::Malformed,
        ),
        (
            "hello extra",
            false,
            frame(br#"{"type":"Hello","version":1,"x":1}"#),
            ControlError::Malformed,
        ),
        (
            "connect extra",
            true,
            frame(br#"{"type":"Connect","profile":"Default","y":1}"#),
            ControlError::Malformed,
        ),
        (
            "65 KiB",
            true,
            65_537u32.to_be_bytes().to_vec(),
            ControlError::FrameTooLarge,
        ),
        (
            "10 KiB name",
            true,
            frame(long.as_bytes()),
            ControlError::Malformed,
        ),
        (
            "NUL name",
            true,
            frame(br#"{"type":"Connect","profile":{"Name":"a\u0000b"}}"#),
            ControlError::Malformed,
        ),
        (
            "ESC name",
            true,
            frame(br#"{"type":"Connect","profile":{"Name":"a\u001b[31m"}}"#),
            ControlError::Malformed,
        ),
        (
            "before hello",
            false,
            frame(br#"{"type":"List"}"#),
            ControlError::HelloRequired,
        ),
        (
            "version 2",
            false,
            frame(br#"{"type":"Hello","version":2}"#),
            ControlError::UnsupportedVersion,
        ),
        (
            "second hello",
            true,
            frame(HELLO),
            ControlError::UnexpectedMessage,
        ),
    ];
    for (what, hello, raw, want) in rows {
        assert_eq!(refused_after(&s.path, hello, &raw), error(want), "{what}");
        no_message(&s.rx);
    }
}

/// T-S10: end of file in the middle of a frame closes with no reply and gives the slot back.
#[test]
fn eof_mid_frame_closes_silently() {
    let s = served();
    for _ in 0..6 {
        let mut c = connect(&s.path);
        c.write_all(&frame(HELLO)).unwrap();
        assert_eq!(reply(&mut c), Some(ControlReply::Hello { version: 1 }));
        let mut raw = 100u32.to_be_bytes().to_vec();
        raw.extend_from_slice(&[b'x'; 10]);
        c.write_all(&raw).unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(reply(&mut c), None);
    }
    no_message(&s.rx);
    // Six closed connections later a fifth-at-once still fits: every slot came back.
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    assert_eq!(reply(&mut c), Some(ControlReply::Hello { version: 1 }));
}

/// T-S11b, T-S22: a frame after the command ends the connection with `UnexpectedMessage` and
/// tells the controller `ControlGone`; a client that leaves after `Started` gives `ControlGone`
/// and the later final reply is dropped.
#[test]
fn frames_after_the_command_and_leaving_clients() {
    let s = served();
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    let _ = reply(&mut c);
    c.write_all(&frame(br#"{"type":"Disconnect"}"#)).unwrap();
    let UiMsg::Control(t, ControlCommand::Disconnect) = s.rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    c.write_all(&frame(br#"{"type":"List"}"#)).unwrap();
    assert_eq!(reply(&mut c), error(ControlError::UnexpectedMessage));
    assert_eq!(s.rx.recv_timeout(WAIT).unwrap(), UiMsg::ControlGone(t));

    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    let _ = reply(&mut c);
    c.write_all(&frame(br#"{"type":"Connect","profile":"Default"}"#))
        .unwrap();
    let UiMsg::Control(t, ControlCommand::Connect(_)) = s.rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    assert!(s.router.send(
        t,
        ControlReply::Stopping {
            what: ocui_core::control::StopKind::Disconnect
        }
    ));
    let _ = reply(&mut c);
    drop(c);
    assert_eq!(s.rx.recv_timeout(WAIT).unwrap(), UiMsg::ControlGone(t));
    assert!(!s.router.send(t, ControlReply::HelperDown {}), "dropped");
}

/// T-S21: the fifth connection at once gets `TooManyClients`.
#[test]
fn fifth_connection_is_refused() {
    let s = served();
    let held: Vec<StdStream> = (0..4)
        .map(|_| {
            let mut c = connect(&s.path);
            c.write_all(&frame(HELLO)).unwrap();
            assert_eq!(reply(&mut c), Some(ControlReply::Hello { version: 1 }));
            c
        })
        .collect();
    let mut fifth = connect(&s.path);
    assert_eq!(reply(&mut fifth), error(ControlError::TooManyClients));
    drop(held);
}

/// T-S23a..e: each stall shape is closed at the frame deadline and its slot comes back; after
/// four stalled `Hello`s a real `List` still gets through.
#[test]
fn stalled_clients_time_out() {
    let s = served();
    let shapes: Vec<(&str, Vec<u8>, Option<ControlReply>)> = vec![
        ("nothing", Vec::new(), error(ControlError::ReadTimeout)),
        (
            "hello then silence",
            frame(HELLO),
            error(ControlError::ReadTimeout),
        ),
        (
            "half a header",
            vec![0, 0],
            error(ControlError::ReadTimeout),
        ),
        (
            "header, no body",
            [frame(HELLO), 30u32.to_be_bytes().to_vec()].concat(),
            error(ControlError::ReadTimeout),
        ),
        (
            "half a body",
            [frame(HELLO), 30u32.to_be_bytes().to_vec(), vec![b'{'; 10]].concat(),
            error(ControlError::ReadTimeout),
        ),
    ];
    for (what, raw, want) in shapes {
        let mut c = connect(&s.path);
        c.write_all(&raw).unwrap();
        let mut r = reply(&mut c);
        if r == Some(ControlReply::Hello { version: 1 }) {
            r = reply(&mut c);
        }
        assert_eq!(r, want, "{what}");
        assert_eq!(reply(&mut c), None, "{what}");
    }
    let stalled: Vec<StdStream> = (0..4)
        .map(|_| {
            let mut c = connect(&s.path);
            c.write_all(&frame(HELLO)).unwrap();
            c
        })
        .collect();
    std::thread::sleep(DEADLINE * 3);
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    assert_eq!(reply(&mut c), Some(ControlReply::Hello { version: 1 }));
    drop(stalled);
}

/// T-S17..T-S20: the stale-socket rule.
#[test]
fn stale_socket_rule() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = data.join("agent.sock");
    // Symlink to a live socket elsewhere: refused, target untouched.
    let elsewhere = dir.path().join("other.sock");
    let _other = StdListener::bind(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    assert!(matches!(bind(&data), Err(BindRefusal::Symlink)));
    assert!(elsewhere.exists());
    std::fs::remove_file(&path).unwrap();
    // A regular file: refused, left.
    std::fs::write(&path, b"keep").unwrap();
    assert!(matches!(bind(&data), Err(BindRefusal::NotASocket)));
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");
    std::fs::remove_file(&path).unwrap();
    // A stale socket (nobody accepts): removed and bound.
    drop(StdListener::bind(&path).unwrap());
    let (listener, _bound) = bind(&data).unwrap();
    // A live socket: refused.
    assert!(matches!(bind(&data), Err(BindRefusal::LiveSocket)));
    drop(listener);
}

/// T-S24: a socket path of 104 bytes is refused; 103 binds.
#[test]
fn socket_path_length_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().as_os_str().len() + 1;
    let suffix = "/agent.sock".len();
    for (total, ok) in [(103usize, true), (104, false)] {
        let pad = total - suffix - base;
        let data = dir.path().join("d".repeat(pad));
        let r = bind(&data);
        assert_eq!(r.is_ok(), ok, "{total}");
        if !ok {
            assert!(matches!(r, Err(BindRefusal::PathTooLong)));
        }
    }
}

/// T-S25..T-S28: the socket file goes only when it is still the one this Agent bound.
#[test]
fn removal_only_of_our_socket() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (l, mut ours) = bind(&data).unwrap();
    assert!(ours.remove_if_ours());
    assert!(!ours.path().exists());
    assert!(!ours.remove_if_ours(), "at most once");
    drop(l);
    // A second Agent refused at bind has nothing to remove; the first one's socket still accepts.
    let (first, _first_bound) = bind(&data).unwrap();
    assert!(matches!(bind(&data), Err(BindRefusal::LiveSocket)));
    assert!(StdStream::connect(data.join("agent.sock")).is_ok());
    drop(first);
    // Replaced after the bind: left alone.
    let (l, mut ours) = bind(&data).unwrap();
    drop(l);
    std::fs::remove_file(ours.path()).unwrap();
    let _replacement = StdListener::bind(ours.path()).unwrap();
    assert!(!ours.remove_if_ours());
    assert!(ours.path().exists());
}

/// T-LG1: the server's log lines carry the ticket and kinds only, never a Profile name.
#[test]
fn logs_carry_no_name() {
    let logs = ocui_test_support::capture_logs();
    let s = served();
    let mut c = connect(&s.path);
    c.write_all(&frame(HELLO)).unwrap();
    let _ = reply(&mut c);
    c.write_all(&frame(
        br#"{"type":"Connect","profile":{"Name":"MarkerName"}}"#,
    ))
    .unwrap();
    let UiMsg::Control(t, _) = s.rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    assert!(s.router.send(t, ControlReply::HelperDown {}));
    let _ = reply(&mut c);
    let mut bad = connect(&s.path);
    bad.write_all(&frame(br#"{"type":"Frob","name":"MarkerName"}"#))
        .unwrap();
    let _ = reply(&mut bad);
    std::thread::sleep(Duration::from_millis(100));
    let text = logs.text();
    assert!(text.contains("control_command"), "{text}");
    assert!(text.contains("control_refused"), "{text}");
    assert!(!text.contains("MarkerName"), "{text}");
}
