//! Task 009 T22–T27, T24b, T47: the subscription loop against test-local servers.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream as StdStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ocui_core::credentials::{CredentialStore, MemoryCredentialStore, SessionCookie};
use ocui_core::ipc::{
    ExitReason, IpcError, Reply, Request, TunnelError, TunnelState, decode_request, encode,
};
use ocui_core::profile::ProfileId;
use ocui_core::redact::ExposeSecret;
use tokio::sync::mpsc;

use super::*;
use crate::runtime::cookies::CookieKeeper;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const WAIT: Duration = Duration::from_secs(10);

fn id() -> ProfileId {
    ProfileId::parse(P1).unwrap()
}

struct ChanSink(mpsc::UnboundedSender<UiMsg>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.send(msg).is_ok()
    }
}

/// Records each wait and returns at once; `false` (stop) from the `limit`-th wait on.
#[derive(Clone)]
struct Rec {
    delays: Arc<Mutex<Vec<Duration>>>,
    limit: usize,
}

impl Rec {
    fn new(limit: usize) -> Self {
        Self {
            delays: Arc::default(),
            limit,
        }
    }
    fn delays(&self) -> Vec<Duration> {
        self.delays.lock().unwrap().clone()
    }
}

impl Sleeper for Rec {
    fn sleep(&mut self, d: Duration) -> impl Future<Output = bool> + Send {
        let mut v = self.delays.lock().unwrap();
        v.push(d);
        let go = v.len() < self.limit;
        async move { go }
    }
}

fn read_frame(s: &mut StdStream) -> Option<Vec<u8>> {
    let mut header = [0u8; 4];
    s.read_exact(&mut header).ok()?;
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).unwrap()];
    s.read_exact(&mut body).ok()?;
    Some(body)
}

fn write(s: &mut StdStream, reply: &Reply) {
    s.write_all(&encode(reply).unwrap()).unwrap();
}

fn raw_frame(body: &[u8]) -> Vec<u8> {
    let mut f = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    f.extend_from_slice(body);
    f
}

/// Reads `Hello`, acks it with version 2, reads `Subscribe`.
fn handshake(s: &mut StdStream) {
    let hello = decode_request(&read_frame(s).unwrap()).unwrap();
    assert!(matches!(
        hello,
        Request::Hello {
            protocol_version: 2
        }
    ));
    write(
        s,
        &Reply::Hello {
            protocol_version: 2,
        },
    );
    let sub = decode_request(&read_frame(s).unwrap()).unwrap();
    assert_eq!(sub, Request::Subscribe {});
}

type Script = Box<dyn FnOnce(&mut StdStream) + Send>;

/// A server on `<tmp>/s.sock` that serves one connection per script, in order, and keeps every
/// connection open until the test ends.
fn serve(scripts: Vec<Script>) -> (tempfile::TempDir, HelperEndpoint) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.sock");
    let listener = UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for script in scripts {
            let (mut s, _) = listener.accept().unwrap();
            script(&mut s);
            held.push(s);
        }
        // Hold the listener and every stream open.
        std::thread::park();
        drop((held, listener));
    });
    let helper = HelperEndpoint::socket(path.to_str().unwrap().parse().unwrap());
    (dir, helper)
}

fn idle() -> Reply {
    Reply::StateChanged {
        state: TunnelState::Idle {},
    }
}

fn connected() -> TunnelState {
    TunnelState::Connected {
        profile_id: id(),
        ip: "10.0.0.1".parse().unwrap(),
        since: 1,
    }
}

struct Run {
    rx: mpsc::UnboundedReceiver<UiMsg>,
    task: tokio::task::JoinHandle<()>,
    keeper: CookieKeeper,
    rec: Rec,
}

fn start(helper: HelperEndpoint, store: Arc<dyn CredentialStore>, deadline: Duration) -> Run {
    let (tx, rx) = mpsc::unbounded_channel();
    let keeper = CookieKeeper::spawn(store).unwrap();
    let rec = Rec::new(usize::MAX);
    let task = tokio::spawn(subscribe_loop(
        helper,
        Arc::new(ChanSink(tx)),
        keeper.sender(),
        rec.clone(),
        deadline,
    ));
    Run {
        rx,
        task,
        keeper,
        rec,
    }
}

impl Run {
    async fn take(&mut self, n: usize) -> Vec<UiMsg> {
        let mut out = Vec::new();
        for _ in 0..n {
            out.push(
                tokio::time::timeout(WAIT, self.rx.recv())
                    .await
                    .unwrap()
                    .unwrap(),
            );
        }
        out
    }

    /// Stops the loop and the keeper (every queued keeper message applied).
    async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
        self.keeper.finish().unwrap();
    }
}

/// T22: 1, 2, 4, 8, 16, then 30 s.
#[test]
fn backoff_sequence() {
    let got: Vec<u64> = (0..9).map(|a| backoff(a).as_secs()).collect();
    assert_eq!(got, [1, 2, 4, 8, 16, 30, 30, 30, 30]);
    assert_eq!(backoff(u32::MAX), Duration::from_secs(30));
}

/// T23: no socket → one `HelperDown`, then waits 1, 2, 4, 8, 16, 30, 30 s.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscribe_without_socket_retries_with_backoff() {
    let dir = tempfile::tempdir().unwrap();
    let helper = HelperEndpoint::socket(
        dir.path()
            .join("none.sock")
            .to_str()
            .unwrap()
            .parse()
            .unwrap(),
    );
    let (tx, mut rx) = mpsc::unbounded_channel();
    let keeper = CookieKeeper::spawn(Arc::new(MemoryCredentialStore::new())).unwrap();
    let rec = Rec::new(7);
    subscribe_loop(
        helper,
        Arc::new(ChanSink(tx)),
        keeper.sender(),
        rec.clone(),
        FIRST_EVENT_DEADLINE,
    )
    .await;
    let secs: Vec<u64> = rec.delays().iter().map(Duration::as_secs).collect();
    assert_eq!(secs, [1, 2, 4, 8, 16, 30, 30]);
    let mut msgs = Vec::new();
    while let Ok(m) = rx.try_recv() {
        msgs.push(m);
    }
    assert_eq!(msgs, [UiMsg::HelperDown]);
}

/// T24: the Helper closes after `Idle`; the next subscription's first event is delivered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resubscribes_after_helper_restart() {
    let (_dir, helper) = serve(vec![
        Box::new(|s| {
            handshake(s);
            write(s, &idle());
            s.shutdown(std::net::Shutdown::Both).unwrap();
        }),
        Box::new(|s| {
            handshake(s);
            write(s, &Reply::StateChanged { state: connected() });
        }),
    ]);
    let mut run = start(helper, Arc::new(MemoryCredentialStore::new()), WAIT);
    assert_eq!(
        run.take(3).await,
        [
            UiMsg::State(TunnelState::Idle {}),
            UiMsg::HelperDown,
            UiMsg::State(connected())
        ]
    );
    assert_eq!(run.rec.delays(), [Duration::from_secs(1)]);
    run.stop().await;
}

/// T24b: `Lagged` and `TooManySubscribers` resubscribe without `HelperDown`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lagged_and_too_many_subscribers_resubscribe_without_helper_down() {
    let second = || -> Script {
        Box::new(|s| {
            handshake(s);
            write(s, &Reply::StateChanged { state: connected() });
        })
    };
    let (_d1, helper) = serve(vec![
        Box::new(|s| {
            handshake(s);
            write(s, &idle());
            write(
                s,
                &Reply::Error {
                    code: IpcError::Lagged,
                },
            );
        }),
        second(),
    ]);
    let mut run = start(helper, Arc::new(MemoryCredentialStore::new()), WAIT);
    assert_eq!(
        run.take(2).await,
        [
            UiMsg::State(TunnelState::Idle {}),
            UiMsg::State(connected())
        ]
    );
    assert_eq!(run.rec.delays(), [Duration::from_secs(1)]);
    run.stop().await;

    let (_d2, helper) = serve(vec![
        Box::new(|s| {
            handshake(s);
            write(
                s,
                &Reply::Error {
                    code: IpcError::TooManySubscribers,
                },
            );
        }),
        second(),
    ]);
    let mut run = start(helper, Arc::new(MemoryCredentialStore::new()), WAIT);
    assert_eq!(run.take(1).await, [UiMsg::State(connected())]);
    assert_eq!(run.rec.delays(), [Duration::from_secs(1)]);
    assert!(run.rx.try_recv().is_err());
    run.stop().await;
}

/// T25 (Guard 1): each hostile frame after a first `Idle` → `HelperDown`, a new subscription, no
/// message from the frame itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hostile_stream_frames_reconnect_without_ui_change() {
    let unknown = ProfileId::parse("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9").unwrap();
    let json = |s: &str| raw_frame(s.as_bytes());
    let ip_row = |ip: &str| {
        json(&format!(
            r#"{{"type":"StateChanged","state":{{"kind":"Connected","profile_id":"{P1}","ip":"{ip}","since":1}}}}"#
        ))
    };
    let mut oversize = (ocui_core::ipc::MAX_FRAME_LEN + 1).to_be_bytes().to_vec();
    oversize.extend_from_slice(b"{}");
    let rows: Vec<(&str, Vec<u8>)> = vec![
        ("unknown type", json(r#"{"type":"TestOnlyEventXyz"}"#)),
        (
            "unknown kind",
            json(r#"{"type":"StateChanged","state":{"kind":"TestOnlyKind"}}"#),
        ),
        (
            "extra field",
            json(r#"{"type":"StateChanged","state":{"kind":"Idle"},"x":1}"#),
        ),
        ("ip with text", ip_row("10.0.0.1; x")),
        ("ip a name", ip_row("vpn.example")),
        ("oversize", oversize),
        ("zero length", vec![0, 0, 0, 0]),
        ("not json", raw_frame(b"not json")),
        (
            "pong",
            encode(&Reply::Pong {
                helper_version: ocui_core::ipc::Version {
                    major: 1,
                    minor: 0,
                    patch: 0,
                },
            })
            .unwrap(),
        ),
        (
            "status",
            encode(&Reply::Status {
                state: TunnelState::Connecting {
                    profile_id: unknown,
                },
                kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
            })
            .unwrap(),
        ),
        (
            "refused",
            encode(&Reply::Refused {
                error: TunnelError::NotConnected,
            })
            .unwrap(),
        ),
        (
            "error malformed",
            encode(&Reply::Error {
                code: IpcError::Malformed,
            })
            .unwrap(),
        ),
    ];
    for (name, bytes) in rows {
        let (_dir, helper) = serve(vec![
            Box::new(move |s| {
                handshake(s);
                write(s, &idle());
                s.write_all(&bytes).unwrap();
            }),
            Box::new(|s| {
                handshake(s);
                write(s, &Reply::StateChanged { state: connected() });
            }),
        ]);
        let mut run = start(helper, Arc::new(MemoryCredentialStore::new()), WAIT);
        assert_eq!(
            run.take(3).await,
            [
                UiMsg::State(TunnelState::Idle {}),
                UiMsg::HelperDown,
                UiMsg::State(connected())
            ],
            "{name}"
        );
        assert_eq!(run.rec.delays(), [Duration::from_secs(1)], "{name}");
        assert!(run.rx.try_recv().is_err(), "{name}");
        run.stop().await;
    }
}

/// T26: the stream forwards `CookieIssued` and `CookieRejected` to the keeper.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stream_forwards_keeper_msgs() {
    let store = Arc::new(MemoryCredentialStore::new());
    let (_d1, helper) = serve(vec![Box::new(|s| {
        handshake(s);
        write(
            s,
            &Reply::CookieIssued {
                profile_id: id(),
                cookie: SessionCookie::from_bytes(b"A").unwrap(),
            },
        );
        write(s, &idle());
    })]);
    let mut run = start(helper, store.clone(), WAIT);
    assert_eq!(run.take(1).await, [UiMsg::State(TunnelState::Idle {})]);
    run.stop().await;
    assert_eq!(store.get_cookie(id()).unwrap().expose_secret(), "A");

    let rejected = TunnelState::Exited {
        profile_id: id(),
        reason: ExitReason::CookieRejected,
        at: 0,
        was_connected: false,
    };
    let state = rejected.clone();
    let (_d2, helper) = serve(vec![Box::new(move |s| {
        handshake(s);
        write(s, &Reply::StateChanged { state });
    })]);
    let mut run = start(helper, store.clone(), WAIT);
    assert_eq!(run.take(1).await, [UiMsg::State(rejected)]);
    run.stop().await;
    assert!(store.get_cookie(id()).is_err());
}

/// T27: an ack with another protocol version is refused: no `Subscribe`, `HelperDown`, retry.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hello_ack_wrong_version_is_refused() {
    let (got_tx, got_rx) = std::sync::mpsc::channel();
    let (_dir, helper) = serve(vec![
        Box::new(move |s| {
            let _ = read_frame(s);
            write(
                s,
                &Reply::Hello {
                    protocol_version: 1,
                },
            );
            got_tx.send(read_frame(s).is_some()).unwrap();
        }),
        Box::new(|s| {
            handshake(s);
            write(s, &idle());
        }),
    ]);
    let mut run = start(helper, Arc::new(MemoryCredentialStore::new()), WAIT);
    assert_eq!(
        run.take(2).await,
        [UiMsg::HelperDown, UiMsg::State(TunnelState::Idle {})]
    );
    assert!(
        !got_rx.recv_timeout(WAIT).unwrap(),
        "a frame after a bad ack"
    );
    assert_eq!(run.rec.delays(), [Duration::from_secs(1)]);
    run.stop().await;
}

/// T47 (F1): a Helper that acks and goes silent (or sends half a header) fails the attempt at
/// the first-event deadline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn silent_subscription_counts_as_failed_attempt() {
    let rows: Vec<(&str, Script)> = vec![
        ("silent after Subscribe", Box::new(handshake)),
        (
            "Subscribe never read",
            Box::new(|s| {
                let _ = read_frame(s);
                write(
                    s,
                    &Reply::Hello {
                        protocol_version: 2,
                    },
                );
            }),
        ),
        (
            "partial length prefix",
            Box::new(|s| {
                handshake(s);
                s.write_all(&[0, 0]).unwrap();
            }),
        ),
    ];
    for (name, first) in rows {
        let (_dir, helper) = serve(vec![
            first,
            Box::new(|s| {
                handshake(s);
                write(s, &idle());
            }),
        ]);
        let mut run = start(
            helper,
            Arc::new(MemoryCredentialStore::new()),
            Duration::from_millis(100),
        );
        assert_eq!(
            run.take(2).await,
            [UiMsg::HelperDown, UiMsg::State(TunnelState::Idle {})],
            "{name}"
        );
        assert_eq!(run.rec.delays(), [Duration::from_secs(1)], "{name}");
        run.stop().await;
    }
}

/// Task 018: the stream forwards `OtpRequested` to the UI between its states, in order, with no
/// reconnect.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stream_forwards_otp_requested() {
    let store = Arc::new(MemoryCredentialStore::new());
    let label = ocui_core::ipc::OtpLabel::from_line(b"Verification code: ").unwrap();
    let sent = label.clone();
    let (_d, helper) = serve(vec![Box::new(move |s| {
        handshake(s);
        write(s, &idle());
        write(
            s,
            &Reply::OtpRequested {
                profile_id: id(),
                label: sent,
            },
        );
        write(
            s,
            &Reply::StateChanged {
                state: TunnelState::AwaitingOtp { profile_id: id() },
            },
        );
    })]);
    let mut run = start(helper, store, WAIT);
    assert_eq!(
        run.take(3).await,
        [
            UiMsg::State(TunnelState::Idle {}),
            UiMsg::OtpRequested {
                profile_id: id(),
                label,
            },
            UiMsg::State(TunnelState::AwaitingOtp { profile_id: id() }),
        ]
    );
    assert_eq!(run.rec.delays(), Vec::<Duration>::new());
    run.stop().await;
}

/// Task 014: `Suspended` and `Kicked` on the stream end it like every other command reply
/// (`Down`); a `Suspended` state is an ordinary `State`.
#[test]
fn stream_step_table_covers_suspend_and_kick_replies() {
    for reply in [
        Reply::Suspended {
            how: ocui_core::ipc::SuspendHow::Hangup,
        },
        Reply::Kicked {},
        Reply::Refused {
            error: ocui_core::ipc::TunnelError::Busy,
        },
    ] {
        assert!(matches!(step_of(&reply), Step::Down), "{reply:?}");
    }
    let state = TunnelState::Suspended {
        profile_id: ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap(),
        at: 1,
    };
    assert!(matches!(
        step_of(&Reply::StateChanged { state }),
        Step::State
    ));
}

/// T34 (task 032): `KillSwitchChanged` reaches the UI as `KillSwitch` in stream order, with no
/// reconnect; a `KillSwitchCleared` on the stream ends it like any command reply.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kill_switch_changed_reaches_ui() {
    use ocui_core::killswitch::KillSwitchStatus as K;
    let store = Arc::new(MemoryCredentialStore::new());
    let (_d, helper) = serve(vec![Box::new(move |s| {
        handshake(s);
        write(s, &idle());
        write(
            s,
            &Reply::KillSwitchChanged {
                kill_switch: K::Degraded,
            },
        );
        write(
            s,
            &Reply::KillSwitchChanged {
                kill_switch: K::Inactive,
            },
        );
    })]);
    let mut run = start(helper, store, WAIT);
    assert_eq!(
        run.take(3).await,
        [
            UiMsg::State(TunnelState::Idle {}),
            UiMsg::KillSwitch(K::Degraded),
            UiMsg::KillSwitch(K::Inactive),
        ]
    );
    run.stop().await;
    assert!(matches!(step_of(&Reply::KillSwitchCleared {}), Step::Down));
    assert!(matches!(
        step_of(&Reply::KillSwitchChanged {
            kill_switch: K::Active
        }),
        Step::KillSwitch
    ));
}

/// One scripted connection of [`FakeConnector`]: the events its handler hands on, and what the
/// Agent sent on it.
struct ScriptedLink {
    events: Vec<ocui_core::ipc::LinkEvent>,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
}

struct Out(Arc<Mutex<Vec<Vec<u8>>>>);

impl ocui_core::ipc::FrameTransport for Out {
    fn send(&self, frame: &[u8]) -> Result<(), ocui_core::ipc::LinkClosed> {
        self.0.lock().unwrap().push(frame.to_vec());
        Ok(())
    }
    fn cancel(&self) {}
}

/// A connector whose `open` hands out the scripted links in order; then `NotRunning`.
struct FakeConnector(Mutex<std::collections::VecDeque<ScriptedLink>>);

impl super::super::link::Connector for FakeConnector {
    fn open(&self) -> Result<super::super::link::Link, ClientError> {
        let Some(link) = self.0.lock().unwrap().pop_front() else {
            return Err(ClientError::NotRunning);
        };
        let (tx, rx) = mpsc::channel(16);
        for e in link.events {
            tx.try_send(e).unwrap();
        }
        // The sender stays open: the link ends only on its scripted event.
        std::mem::forget(tx);
        Ok(super::super::link::Link::new(Box::new(Out(link.sent)), rx))
    }

    fn name(&self) -> String {
        "fake".to_owned()
    }
}

fn frame_event(reply: &Reply) -> ocui_core::ipc::LinkEvent {
    ocui_core::ipc::LinkEvent::Frame(ocui_core::redact::Zeroizing::new(encode(reply).unwrap()))
}

/// T16 (AC 5, fake transport, task 030.01): link 1 acks, reports `Connected`, then is
/// interrupted (the Helper restarted); the loop reports `HelperDown` once, opens link 2, sends
/// `Hello` then `Subscribe`, and its first `StateChanged` is the state the UI ends with.
#[tokio::test]
async fn interrupted_subscription_resubscribes_and_restores_state() {
    let ack = Reply::Hello {
        protocol_version: ocui_core::ipc::PROTOCOL_VERSION,
    };
    let (sent1, sent2) = (Arc::default(), Arc::default());
    let connector = FakeConnector(Mutex::new(
        [
            ScriptedLink {
                events: vec![
                    frame_event(&ack),
                    frame_event(&Reply::StateChanged { state: connected() }),
                    ocui_core::ipc::LinkEvent::Interrupted,
                ],
                sent: Arc::clone(&sent1),
            },
            ScriptedLink {
                events: vec![frame_event(&ack), frame_event(&idle())],
                sent: Arc::clone(&sent2),
            },
        ]
        .into(),
    ));
    let helper = HelperEndpoint::new(Arc::new(connector));
    let mut run = start(helper, Arc::new(MemoryCredentialStore::new()), WAIT);
    assert_eq!(
        run.take(3).await,
        [
            UiMsg::State(connected()),
            UiMsg::HelperDown,
            UiMsg::State(TunnelState::Idle {})
        ]
    );
    let requests: Vec<Request> = sent2
        .lock()
        .unwrap()
        .iter()
        .map(|f: &Vec<u8>| decode_request(&f[4..]).unwrap())
        .collect();
    assert_eq!(
        requests,
        [
            Request::Hello {
                protocol_version: ocui_core::ipc::PROTOCOL_VERSION
            },
            Request::Subscribe {}
        ]
    );
    assert_eq!(
        sent1.lock().unwrap().len(),
        2,
        "Hello + Subscribe on link 1"
    );
    run.stop().await;
}

/// Task 036.02: one scripted connection for [`command`]: its events, whether the handler's
/// channel ends after them, whether every send is refused (a cancelled connection), and what
/// was sent on it.
struct EndingLink {
    events: Vec<ocui_core::ipc::LinkEvent>,
    end: bool,
    refuse_send: bool,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
}

struct MaybeOut {
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
    refuse: bool,
}

impl ocui_core::ipc::FrameTransport for MaybeOut {
    fn send(&self, frame: &[u8]) -> Result<(), ocui_core::ipc::LinkClosed> {
        if self.refuse {
            return Err(ocui_core::ipc::LinkClosed);
        }
        self.sent.lock().unwrap().push(frame.to_vec());
        Ok(())
    }
    fn cancel(&self) {}
}

/// Hands out its one [`EndingLink`]; then `NotRunning`.
struct EndingConnector(Mutex<Option<EndingLink>>);

impl super::super::link::Connector for EndingConnector {
    fn open(&self) -> Result<super::super::link::Link, ClientError> {
        let Some(link) = self.0.lock().unwrap().take() else {
            return Err(ClientError::NotRunning);
        };
        let (tx, rx) = mpsc::channel(16);
        for e in link.events {
            tx.try_send(e).unwrap();
        }
        if !link.end {
            // The sender stays open: the link ends only on its scripted event.
            std::mem::forget(tx);
        }
        let out = MaybeOut {
            sent: link.sent,
            refuse: link.refuse_send,
        };
        Ok(super::super::link::Link::new(Box::new(out), rx))
    }

    fn name(&self) -> String {
        "ending".to_owned()
    }
}

/// One row of [`command_link_end_table`].
struct EndRow {
    row: &'static str,
    events: Vec<ocui_core::ipc::LinkEvent>,
    /// The handler's channel ends after `events`.
    end: bool,
    /// Every send is refused.
    refuse_send: bool,
    want: ClientError,
    /// `Status` reached the Helper.
    status_sent: bool,
}

/// Runs `r`'s `command(Status)` and checks its result and what was sent.
async fn check_end_row(r: EndRow) {
    let sent: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let connector = EndingConnector(Mutex::new(Some(EndingLink {
        events: r.events,
        end: r.end,
        refuse_send: r.refuse_send,
        sent: Arc::clone(&sent),
    })));
    let helper = HelperEndpoint::new(Arc::new(connector));
    let got = tokio::time::timeout(WAIT, command(&helper, &Request::Status {}))
        .await
        .unwrap();
    assert_eq!(got, Err(r.want), "{}", r.row);
    let requests: Vec<Request> = sent
        .lock()
        .unwrap()
        .iter()
        .map(|f| decode_request(&f[4..]).unwrap())
        .collect();
    let mut expected = Vec::new();
    if !r.refuse_send {
        expected.push(Request::Hello {
            protocol_version: ocui_core::ipc::PROTOCOL_VERSION,
        });
    }
    if r.status_sent {
        expected.push(Request::Status {});
    }
    assert_eq!(requests, expected, "{}", r.row);
}

/// Task 036.02 (AC2, §8): how a one-shot `command` (the `ocui` CLI's exchange) ends when the
/// Helper's connection ends, per XPC event shape and moment: before the ack (the Helper exited
/// between lookup and send), after the ack (it exited after the request was sent, before the
/// reply), a refused send, and the "another error" shapes. `ocui` maps `NotRunning` and
/// `Closed` to exit 4, the rest to exit 1 (`crates/cli/tests/run_table.rs`).
#[tokio::test]
async fn command_link_end_table() {
    use ocui_core::ipc::LinkEvent::{Interrupted, Invalid, PeerRejected};
    let ack = || {
        frame_event(&Reply::Hello {
            protocol_version: ocui_core::ipc::PROTOCOL_VERSION,
        })
    };
    let malformed = ocui_core::ipc::LinkEvent::Frame(ocui_core::redact::Zeroizing::new(
        b"\0\0\0\x09not json!".to_vec(),
    ));
    let row = |row, events, end, refuse_send, want, status_sent| EndRow {
        row,
        events,
        end,
        refuse_send,
        want,
        status_sent,
    };
    let rows = [
        row(
            "interrupted before the ack",
            vec![Interrupted],
            false,
            false,
            ClientError::Closed,
            false,
        ),
        row(
            "invalid before the ack",
            vec![Invalid],
            false,
            false,
            ClientError::NotRunning,
            false,
        ),
        row(
            "interrupted after the ack",
            vec![ack(), Interrupted],
            false,
            false,
            ClientError::Closed,
            true,
        ),
        row(
            "invalid after the ack",
            vec![ack(), Invalid],
            false,
            false,
            ClientError::Closed,
            true,
        ),
        row(
            "channel ends after the ack",
            vec![ack()],
            true,
            false,
            ClientError::Closed,
            true,
        ),
        row(
            "send refused, channel ended",
            vec![],
            true,
            true,
            ClientError::Closed,
            false,
        ),
        row(
            "peer rejected",
            vec![PeerRejected],
            false,
            false,
            ClientError::Refused(IpcError::PeerRejected),
            false,
        ),
        row(
            "malformed reply after the ack",
            vec![ack(), malformed],
            false,
            false,
            ClientError::BadReply,
            true,
        ),
    ];
    for r in rows {
        check_end_row(r).await;
    }
}
