//! Task 020 T13–T19, T24, T44c: one sign-in against an in-test launcher and a test-local Helper.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use ocui_core::credentials::SessionCookie;
use ocui_core::ipc::{Reply, Request, TunnelState, decode_request, encode};
use ocui_core::profile::{
    PinnedProfile, Profile, ProfileFields, ProfileInput, ProfileName, SsoProfile,
};
use ocui_core::redact::ExposeSecret;
use ocui_core::ui_model::{ClickId, Effect, MenuId, ProfileEntry, UiModel};
use tokio::io::{AsyncWriteExt as _, DuplexStream};

use super::*;
use crate::runtime::connect::ResultKind;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const CK: &str = "PLANTED-cookie-020";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const LONG: Duration = Duration::from_secs(60);

fn sso_profile() -> SsoProfile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "https://planted-host.example".into(),
        username: "PLANTEDuser".into(),
        server_fingerprint: Some(PIN.into()),
        auth: Some("sso".into()),
        ..ProfileInput::default()
    })
    .unwrap();
    let p = Profile::new(ProfileId::parse(P1).unwrap(), fields);
    SsoProfile::try_from(PinnedProfile::try_from(p).unwrap()).unwrap()
}

/// A click id the way the controller gets one: from a model's `Connect` effect.
fn click() -> ClickId {
    let t = Instant::now();
    let id = ProfileId::parse(P1).unwrap();
    let name = ProfileName::try_from("Work").unwrap();
    let mut m = UiModel::new(
        vec![ProfileEntry {
            id,
            name,
            auth: ocui_core::profile::Auth::Sso,
            address: None,
        }],
        false,
        t,
    );
    m.on_state(TunnelState::Idle {}, t, 0);
    match m.on_click(MenuId::Profile(id), t).as_slice() {
        [Effect::Connect(_, c)] => *c,
        other => panic!("not one Connect: {other:?}"),
    }
}

/// A test Helper on a temp socket: records each request after the `Hello` exchange and answers
/// `Connecting`.
struct Server {
    _dir: tempfile::TempDir,
    helper: HelperEndpoint,
    requests: Arc<Mutex<Vec<Request>>>,
}

fn read_frame(s: &mut UnixStream) -> Option<Vec<u8>> {
    let mut header = [0u8; 4];
    s.read_exact(&mut header).ok()?;
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).ok()?];
    s.read_exact(&mut body).ok()?;
    Some(body)
}

impl Server {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let r = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let _hello = read_frame(&mut s);
                let _ = s.write_all(
                    &encode(&Reply::Hello {
                        protocol_version: 2,
                    })
                    .unwrap(),
                );
                if let Some(body) = read_frame(&mut s) {
                    r.lock().unwrap().push(decode_request(&body).unwrap());
                }
                let _ = s.write_all(
                    &encode(&Reply::Connecting {
                        profile_id: ProfileId::parse(P1).unwrap(),
                    })
                    .unwrap(),
                );
            }
        });
        Self {
            helper: HelperEndpoint::socket(path.to_str().unwrap().parse().unwrap()),
            _dir: dir,
            requests,
        }
    }

    fn requests(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

struct CountKills(Arc<AtomicUsize>);

impl ChildControl for CountKills {
    fn kill(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// What the in-test launcher does (closed list).
enum Plan {
    /// Spawn a child whose stdout is this stream.
    Child(DuplexStream),
    /// Refuse with this error.
    Refuse(LaunchError),
}

/// An in-test launcher: one launch, through `KillCell::spawn_with`.
struct TestLauncher {
    plan: Mutex<Option<Plan>>,
    kills: Arc<AtomicUsize>,
    spawned: AtomicUsize,
}

impl TestLauncher {
    fn new(plan: Plan) -> Arc<Self> {
        Arc::new(Self {
            plan: Mutex::new(Some(plan)),
            kills: Arc::new(AtomicUsize::new(0)),
            spawned: AtomicUsize::new(0),
        })
    }

    fn kills(&self) -> usize {
        self.kills.load(Ordering::SeqCst)
    }
}

impl Launcher for TestLauncher {
    fn launch(&self, _args: &AuthArgs, cell: &KillCell) -> Result<SignInChild, LaunchError> {
        let plan = self.plan.lock().unwrap().take().unwrap();
        match plan {
            Plan::Refuse(e) => Err(e),
            Plan::Child(stdout) => cell.spawn_with(|| {
                self.spawned.fetch_add(1, Ordering::SeqCst);
                Ok(SignInChild::new(
                    Box::new(stdout),
                    Arc::new(CountKills(Arc::clone(&self.kills))),
                ))
            }),
        }
    }
}

/// A sink that records every message and, on `ConnectBuilt`, sends a held cancel (T16's
/// "cancel after the cookie, before the write").
#[derive(Default)]
struct Sink {
    msgs: Mutex<Vec<UiMsg>>,
    cancel_on_built: Mutex<Option<oneshot::Sender<()>>>,
}

impl UiSink for Sink {
    fn send(&self, msg: UiMsg) -> bool {
        if matches!(msg, UiMsg::ConnectBuilt { .. })
            && let Some(c) = self.cancel_on_built.lock().unwrap().take()
        {
            let _ = c.send(());
        }
        self.msgs.lock().unwrap().push(msg);
        true
    }
}

struct Run {
    msgs: Vec<UiMsg>,
    keeper: Vec<KeeperMsg>,
}

async fn run_with(
    server: &Server,
    launcher: Arc<TestLauncher>,
    deadline: Duration,
    cell: Arc<KillCell>,
    cancel: oneshot::Receiver<()>,
    sink: Arc<Sink>,
) -> Run {
    let (keeper, rx) = KeeperSender::test_channel();
    let c = click();
    sso_task(
        SignInDeps {
            helper: server.helper.clone(),
            launcher,
            keeper,
            sink: sink.clone(),
            deadline,
        },
        sso_profile(),
        cell,
        cancel,
        ClickResult::new(sink.clone(), c, ResultKind::Connect),
    )
    .await;
    let msgs = std::mem::take(&mut *sink.msgs.lock().unwrap());
    Run {
        msgs,
        keeper: rx.try_iter().collect(),
    }
}

async fn run(server: &Server, launcher: Arc<TestLauncher>, deadline: Duration) -> Run {
    let (keep, rx) = oneshot::channel();
    let r = run_with(
        server,
        launcher,
        deadline,
        KillCell::new(),
        rx,
        Arc::new(Sink::default()),
    )
    .await;
    drop(keep);
    r
}

fn outcome(msgs: &[UiMsg]) -> ConnectOutcome {
    match msgs.last() {
        Some(UiMsg::ConnectOutcome(_, o)) => *o,
        other => panic!("no outcome: {other:?}"),
    }
}

fn started(msgs: &[UiMsg]) -> bool {
    msgs.iter().any(|m| matches!(m, UiMsg::SignInStarted(_)))
}

async fn write(w: &mut DuplexStream, bytes: &[u8]) {
    w.write_all(bytes).await.unwrap();
    w.flush().await.unwrap();
}

/// T13 (AC3, AC4): a cookie line → `SignInStarted`, then one `Connect { Cookie }` and `Sent`;
/// the keeper gets `UserConnect` then `Issued`; the child is killed.
#[tokio::test]
async fn cookie_line_connects_with_the_cookie() {
    let server = Server::start();
    let (r, mut w) = tokio::io::duplex(4096);
    write(
        &mut w,
        format!("HOST='planted-host.example'\nCOOKIE='{CK}'\n").as_bytes(),
    )
    .await;
    let launcher = TestLauncher::new(Plan::Child(r));
    let got = run(&server, launcher.clone(), LONG).await;
    let c = click();
    assert!(matches!(got.msgs.first(), Some(UiMsg::SignInStarted(x)) if *x == c));
    assert_eq!(outcome(&got.msgs), ConnectOutcome::Sent);
    let requests = server.requests.lock().unwrap();
    match requests.as_slice() {
        [
            Request::Connect {
                profile,
                secret: Secret::Cookie(cookie),
            },
        ] => {
            assert_eq!(cookie.expose_secret(), CK);
            assert_eq!(profile.profile().id(), ProfileId::parse(P1).unwrap());
        }
        other => panic!("not one cookie Connect: {other:?}"),
    }
    let id = ProfileId::parse(P1).unwrap();
    assert_eq!(
        got.keeper,
        vec![
            KeeperMsg::UserConnect { profile_id: id },
            KeeperMsg::Issued {
                profile_id: id,
                cookie: SessionCookie::from_bytes(CK.as_bytes()).unwrap(),
            },
        ]
    );
    assert!(launcher.kills() >= 1);
}

/// T13b (Outbound order): the largest valid Profile plus a 4096-byte cookie fits one frame;
/// task 025 T11: with both route lists full of the longest canonical networks (64 + 64); task
/// 026 (sibling, Outbound order): with the DNS lists full too (4 of the longest servers, 8
/// distinct 253-byte search domains).
#[test]
fn largest_cookie_frame_fits() {
    let net = |n: usize| format!("2fff:ffff:ffff:ffff:ffff:ffff:ffff:ff{n:02x}/128");
    let fields = ProfileFields::parse(&ProfileInput {
        name: "N".repeat(64),
        server_url: format!("https://{}.example/{}", "h".repeat(60), "p".repeat(900)),
        username: "u".repeat(256),
        auth_group: Some("g".repeat(128)),
        reconnect_timeout_secs: Some(3600),
        server_fingerprint: Some(PIN.into()),
        auth: Some("sso".into()),
        routing: ocui_core::profile::RoutingInput {
            mode: Some("only".into()),
            include: (0..64).map(net).collect(),
            extra: (64..128).map(net).collect(),
        },
        dns: ocui_core::profile::DnsInput {
            mode: Some("custom".into()),
            servers: (0..4)
                .map(|n| format!("2fff:ffff:ffff:ffff:ffff:ffff:ffff:fff{n:x}"))
                .collect(),
            search_domains: (0..8)
                .map(|n| {
                    format!(
                        "{n}{}.{}.{}.{}",
                        "a".repeat(62),
                        "b".repeat(63),
                        "c".repeat(63),
                        "d".repeat(61)
                    )
                })
                .collect(),
        },
        ..ProfileInput::default()
    })
    .unwrap();
    let p = PinnedProfile::try_from(Profile::new(ProfileId::parse(P1).unwrap(), fields)).unwrap();
    let cookie = SessionCookie::from_bytes(&[b'a'; 4096]).unwrap();
    let sink = Sink::default();
    let frame = connect_frame(p, Secret::Cookie(cookie), &sink).unwrap();
    assert!(frame.len() <= usize::try_from(ocui_core::ipc::frame::MAX_FRAME_LEN).unwrap() + 4);
}

/// T14 (AC4): stdout ends with no cookie → `sign-in failed`; nothing sent; killed.
#[tokio::test]
async fn eof_without_cookie_is_sign_in_failed() {
    let server = Server::start();
    let (r, mut w) = tokio::io::duplex(4096);
    write(&mut w, b"HOST='x'\n").await;
    drop(w);
    let launcher = TestLauncher::new(Plan::Child(r));
    let got = run(&server, launcher.clone(), LONG).await;
    assert!(started(&got.msgs));
    assert_eq!(
        outcome(&got.msgs),
        ConnectOutcome::Notice(Notice::SignInFailed)
    );
    assert_eq!(server.requests(), 0);
    assert_eq!(got.keeper, vec![]);
    assert!(launcher.kills() >= 1);
}

/// T15 (AC4, §13 never exits): the deadline (50 ms injected) → `sign-in timed out`; killed.
#[tokio::test]
async fn deadline_is_sign_in_timed_out() {
    let server = Server::start();
    let (r, w) = tokio::io::duplex(4096);
    let launcher = TestLauncher::new(Plan::Child(r));
    let got = run(&server, launcher.clone(), Duration::from_millis(50)).await;
    drop(w);
    assert_eq!(
        outcome(&got.msgs),
        ConnectOutcome::Notice(Notice::SignInTimedOut)
    );
    assert_eq!(server.requests(), 0);
    assert_eq!(got.keeper, vec![]);
    assert!(launcher.kills() >= 1);
}

/// T16 (AC5): a cancel kills and sends nothing — alone, when the cookie is ready in the same
/// poll, and when it arrives after the cookie was read but before the write.
#[tokio::test]
async fn cancel_kills_and_sends_nothing() {
    // Alone (stdout silent).
    let server = Server::start();
    let (r, w) = tokio::io::duplex(4096);
    let launcher = TestLauncher::new(Plan::Child(r));
    let (tx, rx) = oneshot::channel();
    tx.send(()).unwrap();
    let got = run_with(
        &server,
        launcher.clone(),
        LONG,
        KillCell::new(),
        rx,
        Arc::default(),
    )
    .await;
    drop(w);
    assert_eq!(outcome(&got.msgs), ConnectOutcome::SignInCancelled);
    assert_eq!(server.requests(), 0);
    assert_eq!(got.keeper, vec![]);
    assert!(launcher.kills() >= 1);

    // Cancel and cookie ready together: the cancel wins.
    let (r, mut w) = tokio::io::duplex(4096);
    write(&mut w, format!("COOKIE='{CK}'\n").as_bytes()).await;
    let launcher = TestLauncher::new(Plan::Child(r));
    let (tx, rx) = oneshot::channel();
    tx.send(()).unwrap();
    let got = run_with(
        &server,
        launcher.clone(),
        LONG,
        KillCell::new(),
        rx,
        Arc::default(),
    )
    .await;
    assert_eq!(outcome(&got.msgs), ConnectOutcome::SignInCancelled);
    assert_eq!(server.requests(), 0);
    assert_eq!(got.keeper, vec![]);

    // After the cookie, before the write (the sink sends the cancel on `ConnectBuilt`).
    let (r, mut w) = tokio::io::duplex(4096);
    write(&mut w, format!("COOKIE='{CK}'\n").as_bytes()).await;
    let launcher = TestLauncher::new(Plan::Child(r));
    let (tx, rx) = oneshot::channel();
    let sink = Arc::new(Sink::default());
    *sink.cancel_on_built.lock().unwrap() = Some(tx);
    let got = run_with(&server, launcher.clone(), LONG, KillCell::new(), rx, sink).await;
    assert_eq!(outcome(&got.msgs), ConnectOutcome::SignInCancelled);
    assert_eq!(server.requests(), 0);
    assert_eq!(got.keeper, vec![]);
    assert!(launcher.kills() >= 1);

    // A dropped cancel sender also cancels.
    let (r, w) = tokio::io::duplex(4096);
    let launcher = TestLauncher::new(Plan::Child(r));
    let (tx, rx) = oneshot::channel::<()>();
    drop(tx);
    let got = run_with(&server, launcher, LONG, KillCell::new(), rx, Arc::default()).await;
    drop(w);
    assert_eq!(outcome(&got.msgs), ConnectOutcome::SignInCancelled);
    assert_eq!(server.requests(), 0);
}

/// T17 (AC3): a refused binary is `openconnect unavailable`, a spawn error `could not start`;
/// neither starts the sign-in nor sends anything.
#[tokio::test]
async fn launch_refusals_start_nothing() {
    let server = Server::start();
    for (e, want) in [
        (
            LaunchError::Unavailable(PinReason::Symlink),
            ConnectOutcome::Notice(Notice::OpenconnectUnavailable),
        ),
        (
            LaunchError::Unavailable(PinReason::Writable),
            ConnectOutcome::Notice(Notice::OpenconnectUnavailable),
        ),
        (
            LaunchError::Spawn(io::ErrorKind::PermissionDenied),
            ConnectOutcome::Notice(Notice::SpawnFailed),
        ),
        (LaunchError::Closed, ConnectOutcome::SignInCancelled),
    ] {
        let got = run(&server, TestLauncher::new(Plan::Refuse(e)), LONG).await;
        assert!(!started(&got.msgs), "{e:?}");
        assert_eq!(outcome(&got.msgs), want, "{e:?}");
        assert_eq!(got.keeper, vec![]);
    }
    assert_eq!(server.requests(), 0);
}

/// T18 (§8): a cookie line that breaks the rule, then EOF → `sign-in failed`.
#[tokio::test]
async fn bad_cookie_then_eof_is_sign_in_failed() {
    let server = Server::start();
    let (r, mut w) = tokio::io::duplex(4096);
    write(&mut w, b"COOKIE='a b'\nCOOKIE='$(id)'\n").await;
    drop(w);
    let got = run(&server, TestLauncher::new(Plan::Child(r)), LONG).await;
    assert_eq!(
        outcome(&got.msgs),
        ConnectOutcome::Notice(Notice::SignInFailed)
    );
    assert_eq!(server.requests(), 0);
}

/// T19 (AC6): the cookie, the server and the other output lines never reach the logs, an
/// outcome or a `Debug`; the `sso_ended` line is there.
#[tokio::test]
async fn planted_cookie_and_lines_never_logged() {
    let logs = ocui_test_support::capture_logs();
    let server = Server::start();
    let out = format!(
        "HOST='planted-host.example'\nFINGERPRINT='pin-sha256:PLANTEDfp'\nCOOKIE='{CK}'\nRESOLVE='planted-host.example:10.9.9.9'\n"
    );
    let (r, mut w) = tokio::io::duplex(4096);
    write(&mut w, out.as_bytes()).await;
    let got = run(&server, TestLauncher::new(Plan::Child(r)), LONG).await;
    let (r, mut w) = tokio::io::duplex(4096);
    write(&mut w, out.replace("COOKIE='", "COOKIE='bad ").as_bytes()).await;
    drop(w);
    let failed = run(&server, TestLauncher::new(Plan::Child(r)), LONG).await;
    let text = logs.text();
    assert!(text.contains("sso_ended"), "{text}");
    assert!(text.contains("dropped_lines"), "{text}");
    let debug = format!(
        "{:?} {:?} {:?} {:?} {:?}",
        got.msgs,
        got.keeper,
        failed.msgs,
        LaunchError::Unavailable(PinReason::Acl),
        authenticate_args(&sso_profile()),
    );
    for hay in [&text, &debug] {
        for m in [CK, "planted-host", "PLANTEDfp", "10.9.9.9", "PLANTEDuser"] {
            assert!(!hay.contains(m), "{m} in {hay}");
        }
    }
}

/// Tells a channel when a sign-in started (T24).
struct Notify(Mutex<mpsc::Sender<()>>);
impl UiSink for Notify {
    fn send(&self, msg: UiMsg) -> bool {
        if matches!(msg, UiMsg::SignInStarted(_)) {
            let _ = self.0.lock().unwrap().send(());
        }
        true
    }
}

/// T24 (§4c): dropping the task (runtime shutdown) kills the child.
#[test]
fn runtime_shutdown_kills_the_child() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = Server::start();
    let (r, w) = tokio::io::duplex(4096);
    let launcher = TestLauncher::new(Plan::Child(r));
    let (keeper, _rx) = KeeperSender::test_channel();
    let (done_tx, done_rx) = mpsc::channel();
    let sink: Arc<dyn UiSink> = Arc::new(Notify(Mutex::new(done_tx)));
    let (_cancel_tx, cancel_rx) = oneshot::channel();
    rt.spawn(sso_task(
        SignInDeps {
            helper: server.helper.clone(),
            launcher: launcher.clone(),
            keeper,
            sink: Arc::clone(&sink),
            deadline: LONG,
        },
        sso_profile(),
        KillCell::new(),
        cancel_rx,
        ClickResult::new(sink, click(), ResultKind::Connect),
    ));
    done_rx.recv_timeout(LONG).unwrap();
    assert_eq!(launcher.kills(), 0);
    rt.shutdown_timeout(Duration::from_secs(1));
    assert!(launcher.kills() >= 1);
    drop(w);
}

/// T44c (G6): a closed cell refuses the spawn (`Closed` → `SignInCancelled`, nothing spawned);
/// `register` on a closed cell kills the child; `close` kills a registered child.
#[tokio::test]
async fn closed_cell_refuses_spawn_and_kills_late_children() {
    let server = Server::start();
    let (r, w) = tokio::io::duplex(4096);
    let launcher = TestLauncher::new(Plan::Child(r));
    let cell = KillCell::new();
    cell.close();
    let (_tx, rx) = oneshot::channel();
    let got = run_with(&server, launcher.clone(), LONG, cell, rx, Arc::default()).await;
    drop(w);
    assert_eq!(outcome(&got.msgs), ConnectOutcome::SignInCancelled);
    assert_eq!(launcher.spawned.load(Ordering::SeqCst), 0);
    assert!(!started(&got.msgs));

    let kills = Arc::new(AtomicUsize::new(0));
    let (r, _w) = tokio::io::duplex(16);
    let child = SignInChild::new(Box::new(r), Arc::new(CountKills(Arc::clone(&kills))));
    let cell = KillCell::new();
    assert!(cell.register(&child));
    cell.close();
    assert_eq!(kills.load(Ordering::SeqCst), 1);
    cell.close();
    assert!(cell.is_closed());
    let (r, _w) = tokio::io::duplex(16);
    let late = SignInChild::new(Box::new(r), Arc::new(CountKills(Arc::clone(&kills))));
    assert!(!cell.register(&late));
    assert_eq!(kills.load(Ordering::SeqCst), 3);
    drop(child);
    drop(late);
}
