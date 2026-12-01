//! Task 030.01: the XPC server — [`on_event`] against a fake transport, and the real libxpc
//! server code on an in-process anonymous listener with clients from its endpoint.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ocui_core::ipc::{
    DataView, EnvelopeRefusal, EnvelopeView, FrameTransport, Inbound, IpcError, LinkClosed,
    LinkEvent, MAX_ENVELOPE_LEN, PROTOCOL_VERSION, PeerPolicy, Reply, Request, TeamId,
    XpcErrorKind, decode_reply, encode, requirement, split_frame,
};
use ocui_test_support::capture_logs;
use tokio::sync::mpsc;

use super::*;
use crate::platform::xpc::test_client::{Got, Shape, TestClient, debug_samples, view_of_string};
use crate::platform::xpc::{ListenOn, Listener};
use crate::tunnel::{self, TeardownTimers, TunnelConfig, TunnelHandle};

/// Upper bound for any single wait (a safety net, not a timing assumption).
const WAIT: Duration = Duration::from_secs(10);
/// How long a test waits to see that nothing arrives.
const QUIET: Duration = Duration::from_secs(2);

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn policy() -> PeerPolicy {
    PeerPolicy { allowed_uid: me() }
}

// ---------- the fake transport ----------

#[derive(Default)]
struct FakeTransport {
    sent: Mutex<Vec<Vec<u8>>>,
    cancelled: AtomicBool,
}

impl FrameTransport for FakeTransport {
    fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(LinkClosed);
        }
        self.sent.lock().unwrap().push(frame.to_vec());
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

fn message(euid: u32, bytes: &[u8]) -> Inbound<'_> {
    Inbound::Message {
        sender_euid: euid,
        envelope: EnvelopeView::Dictionary {
            keys: 1,
            data: DataView::Bytes(bytes),
        },
    }
}

fn slot(capacity: usize) -> (InboundSlot, mpsc::Receiver<LinkEvent>) {
    let (tx, rx) = mpsc::channel(capacity);
    (Mutex::new(Some(tx)), rx)
}

fn frame(req: &Request) -> Vec<u8> {
    encode(req).unwrap()
}

fn hello() -> Vec<u8> {
    frame(&Request::Hello {
        protocol_version: PROTOCOL_VERSION,
    })
}

/// T4 (AC 2, fake transport): a message of another uid is not delivered and cancels the
/// connection; a valid message after it is not delivered either.
#[test]
fn wrong_uid_message_cancels_and_is_not_served() {
    let fake = Arc::new(FakeTransport::default());
    let (slot, mut rx) = slot(4);
    let cancel = || fake.cancel();
    on_event(&cancel, &slot, policy(), message(me() + 1, &hello()));
    assert!(fake.cancelled.load(Ordering::SeqCst));
    assert!(slot.lock().unwrap().is_none());
    on_event(&cancel, &slot, policy(), message(me(), &hello()));
    assert!(rx.try_recv().is_err(), "nothing delivered");
}

/// T21 (fake part, §13 cancelled / message after cancel): a refused event drops the sender;
/// a later valid message is dropped.
#[test]
fn message_after_cancel_is_dropped() {
    let fake = Arc::new(FakeTransport::default());
    let (slot, mut rx) = slot(4);
    let cancel = || fake.cancel();
    on_event(&cancel, &slot, policy(), Inbound::NotDictionary);
    on_event(&cancel, &slot, policy(), message(me(), &hello()));
    assert!(fake.cancelled.load(Ordering::SeqCst));
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::error::TryRecvError::Disconnected)
    ));
}

/// T15 (§13 bounded channel full): 16 frames queue; the 17th returns at once (no wait), cancels
/// and logs `inbound_full`; nothing more is delivered.
#[test]
fn full_inbound_queue_cancels_without_blocking() {
    let logs = capture_logs();
    let fake = Arc::new(FakeTransport::default());
    let (slot, mut rx) = slot(XPC_INBOUND_QUEUE);
    let cancel = || fake.cancel();
    let bytes = hello();
    for _ in 0..XPC_INBOUND_QUEUE {
        on_event(&cancel, &slot, policy(), message(me(), &bytes));
    }
    assert!(!fake.cancelled.load(Ordering::SeqCst));
    let start = std::time::Instant::now();
    on_event(&cancel, &slot, policy(), message(me(), &bytes));
    assert!(start.elapsed() < QUIET, "the handler waited");
    assert!(fake.cancelled.load(Ordering::SeqCst));
    assert!(logs.text().contains("inbound_full"), "{}", logs.text());
    let mut n = 0;
    while let Ok(LinkEvent::Frame(_)) = rx.try_recv() {
        n += 1;
    }
    assert_eq!(n, XPC_INBOUND_QUEUE);
    assert!(rx.try_recv().is_err());
}

/// T25 (AC 6 logs): every refusal kind, `inbound_full` and the frame-error replies log ids and
/// kinds only: no planted secret, no `Connect`, no `data`, no pid field.
#[test]
fn refusal_logs_carry_ids_only() {
    let logs = capture_logs();
    let secret = br#"{"type":"Connect","profile":{"name":"PLANTED-SECRET-7f3a"}}"#;
    let mut whole = (u32::try_from(secret.len()).unwrap())
        .to_be_bytes()
        .to_vec();
    whole.extend_from_slice(secret);
    let inbounds = [
        message(me() + 1, &whole),
        Inbound::Message {
            sender_euid: me(),
            envelope: EnvelopeView::Dictionary {
                keys: 2,
                data: DataView::Bytes(&whole),
            },
        },
        Inbound::NotDictionary,
        Inbound::Error(XpcErrorKind::PeerRequirement),
        Inbound::Error(XpcErrorKind::Other),
        Inbound::Error(XpcErrorKind::Invalid),
    ];
    for inbound in inbounds {
        let fake = Arc::new(FakeTransport::default());
        let (slot, _rx) = slot(1);
        on_event(&|| fake.cancel(), &slot, policy(), inbound);
    }
    let fake = Arc::new(FakeTransport::default());
    let (slot, _rx) = slot(1);
    on_event(&|| fake.cancel(), &slot, policy(), message(me(), &whole));
    on_event(&|| fake.cancel(), &slot, policy(), message(me(), &whole));
    let text = logs.text();
    for want in [
        "check=\"uid\"",
        "envelope_refused",
        "kind=\"extra_key\"",
        "kind=\"not_dictionary\"",
        "check=\"requirement\"",
        "check=\"unknown_error\"",
        "inbound_full",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    for banned in ["PLANTED", "Connect", "data", "pid="] {
        assert!(!text.contains(banned), "{banned}: {text}");
    }
}

// ---------- the in-process server ----------

/// An anonymous listener served by the real server code, with a Tunnel whose verify fails.
struct Server {
    listener: Listener,
    served: Arc<AtomicUsize>,
    _task: tokio::task::JoinHandle<()>,
    tunnel: TunnelHandle,
}

fn test_tunnel() -> TunnelHandle {
    let config = TunnelConfig::new(
        Arc::new(|| Err(crate::VerifyError::VersionTimeout)),
        TeardownTimers::PRODUCTION,
    );
    tunnel::spawn(config).0
}

fn settings() -> Settings {
    Settings {
        policy: policy(),
        version: crate::helper_version().unwrap(),
        read_timeout: Duration::from_secs(5),
        peers: std::sync::Arc::default(),
    }
}

fn server(check: &XpcPeerCheck) -> Server {
    server_with(check, policy(), test_tunnel())
}

fn server_with(check: &XpcPeerCheck, peer_policy: PeerPolicy, tunnel: TunnelHandle) -> Server {
    server_seen(check, peer_policy, tunnel, Arc::default())
}

/// [`server_with`] whose connections count accepted `Hello`s in `seen` (task 029.01).
fn server_seen(
    check: &XpcPeerCheck,
    peer_policy: PeerPolicy,
    tunnel: TunnelHandle,
    seen: Arc<crate::self_check::PeerSeen>,
) -> Server {
    let (peers_tx, mut peers) = mpsc::channel(NEW_PEERS);
    let (errors_tx, _errors) = mpsc::channel(4);
    let listener = start_listener(
        &ListenOn::Anonymous,
        check,
        peer_policy,
        peers_tx,
        errors_tx,
    );
    let served = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&served);
    let mut s = settings();
    s.policy = peer_policy;
    s.peers = seen;
    let t = tunnel.clone();
    let task = tokio::spawn(async move {
        while let Some((conn, inbound)) = peers.recv().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(serve_connection(conn, inbound, s.clone(), t.clone()));
        }
    });
    Server {
        listener,
        served,
        _task: task,
        tunnel,
    }
}

/// The next reply on `client` within `wait` (blocking wait off the runtime's worker).
async fn next(client: &Arc<TestClient>, wait: Duration) -> Option<Got> {
    let c = Arc::clone(client);
    tokio::task::spawn_blocking(move || c.recv(wait))
        .await
        .unwrap()
}

async fn next_reply(client: &Arc<TestClient>) -> Reply {
    match next(client, WAIT).await {
        Some(Got::Frame(bytes)) => decode_reply(split_frame(&bytes).unwrap()).unwrap(),
        other => panic!("no reply: {other:?}"),
    }
}

/// Waits until the client sees its connection end (`Invalid` or `Interrupted`), with no reply
/// first.
async fn assert_ends_unserved(client: &Arc<TestClient>) {
    match next(client, WAIT).await {
        Some(Got::Error(XpcErrorKind::Invalid | XpcErrorKind::Interrupted)) => {}
        other => panic!("expected the link to end without a reply, got {other:?}"),
    }
}

fn client(s: &Server) -> Arc<TestClient> {
    Arc::new(s.listener.client())
}

fn requirement_check(text: &str) -> XpcPeerCheck {
    XpcPeerCheck::Requirement(CString::new(text).unwrap())
}

/// T2 (AC 1 positive control): a requirement this test binary meets serves `Hello` and `Ping`.
#[tokio::test(flavor = "multi_thread")]
async fn requirement_match_serves_ping() {
    let s = server(&requirement_check(
        "!identifier \"dev.ofsazib.openconnect-ui.test.none\"",
    ));
    let c = client(&s);
    c.send(&hello());
    assert_eq!(
        next_reply(&c).await,
        Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        }
    );
    c.send(&frame(&Request::Ping {}));
    assert!(matches!(next_reply(&c).await, Reply::Pong { .. }));
}

/// T1 (AC 1, §13 AC 1, 8b right team wrong identifier): a requirement for another identifier
/// serves nothing; the link ends.
#[tokio::test(flavor = "multi_thread")]
async fn requirement_mismatch_serves_nothing_and_cancels() {
    let s = server(&requirement_check(
        "identifier \"dev.ofsazib.openconnect-ui.test.x\"",
    ));
    let c = client(&s);
    c.send(&hello());
    c.send(&frame(&Request::Ping {}));
    assert_ends_unserved(&c).await;
}

/// T29 (8b unsigned peer, in-process stand-in): 030's release requirement for TESTTEAM01 refuses
/// this linker-signed test binary.
#[tokio::test(flavor = "multi_thread")]
async fn release_requirement_refuses_adhoc_test_binary() {
    let team = TeamId::parse("TESTTEAM01").unwrap();
    let s = server(&requirement_check(&requirement(team)));
    let c = client(&s);
    c.send(&hello());
    assert_ends_unserved(&c).await;
}

/// T9 (D3, §13 requirement rejected): a requirement libxpc refuses on accept cancels the
/// connection unserved (the accept handler is never given it).
#[tokio::test(flavor = "multi_thread")]
async fn invalid_requirement_on_accept_cancels_unserved() {
    let s = server(&requirement_check("not ((( valid"));
    let c = client(&s);
    c.send(&hello());
    assert_ends_unserved(&c).await;
    assert_eq!(s.served.load(Ordering::SeqCst), 0);
    assert_eq!(
        crate::platform::xpc::check_requirement(&CString::new("not ((( valid").unwrap()),
        Err(22)
    );
    assert_eq!(
        crate::platform::xpc::check_requirement(
            &CString::new(requirement(TeamId::parse("TESTTEAM01").unwrap())).unwrap()
        ),
        Ok(())
    );
}

/// T5b (AC 3, 8b shapes, §13 AC 3): each refused dictionary shape over a real connection gets no
/// reply and the link ends.
#[tokio::test(flavor = "multi_thread")]
async fn each_refused_shape_cancels_in_process() {
    let over = vec![b'x'; MAX_ENVELOPE_LEN + 1];
    let hello = hello();
    let shapes: [(&str, Shape<'_>); 7] = [
        ("{}", Shape::Empty),
        ("{data, x}", Shape::DataAndExtra(&hello)),
        ("{x: data}", Shape::OtherKey(&hello)),
        ("{data: string}", Shape::DataString),
        ("{data: int64}", Shape::DataInt),
        ("{data: 65 541 bytes}", Shape::Data(&over)),
        ("{data: 0 bytes}", Shape::Data(&[])),
    ];
    let s = server(&XpcPeerCheck::UidOnly);
    for (name, shape) in shapes {
        let c = client(&s);
        c.send_shape(&shape);
        match next(&c, WAIT).await {
            Some(Got::Error(XpcErrorKind::Invalid | XpcErrorKind::Interrupted)) => {}
            other => panic!("{name}: {other:?}"),
        }
    }
    // Positive control on the same server: the valid shape is served.
    let c = client(&s);
    c.send_shape(&Shape::Data(&hello));
    assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
}

/// T7 (G4, KL 9): libxpc's own type call classifies a string object as not a dictionary.
#[test]
fn view_of_non_dictionary_is_refused() {
    assert_eq!(view_of_string(), "NotDictionary");
    assert!(matches!(
        ocui_core::ipc::gate(policy(), Inbound::NotDictionary),
        ocui_core::ipc::GateAction::Refuse(ocui_core::ipc::GateRefusal::Envelope(
            EnvelopeRefusal::NotDictionary
        ))
    ));
}

/// T8 (AC 3 frame errors, 8b unknown command / wrong version): today's `Error` codes, then the
/// link ends.
#[tokio::test(flavor = "multi_thread")]
async fn frame_errors_answer_todays_codes() {
    let s = server(&XpcPeerCheck::UidOnly);
    let after_hello: [(Vec<u8>, IpcError); 3] = [
        (
            [&3u32.to_be_bytes()[..], br#"{"type":"Nope"}"#].concat(),
            IpcError::Malformed,
        ),
        (
            [&((64 * 1024 + 1) as u32).to_be_bytes()[..], b"{}"].concat(),
            IpcError::FrameTooLarge,
        ),
        (
            encode(&serde_json::json!({"type": "Nope"})).unwrap(),
            IpcError::UnknownCommand,
        ),
    ];
    let c = client(&s);
    c.send(&frame(&Request::Hello {
        protocol_version: 3,
    }));
    assert_eq!(
        next_reply(&c).await,
        Reply::Error {
            code: IpcError::UnsupportedVersion
        }
    );
    assert_ends_unserved(&c).await;
    for (bytes, code) in after_hello {
        let c = client(&s);
        c.send(&hello());
        assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
        c.send(&bytes);
        assert_eq!(next_reply(&c).await, Reply::Error { code }, "{code:?}");
        assert_ends_unserved(&c).await;
    }
}

/// T20 (§13 subscribed / second Subscribe): a second `Subscribe` on a subscribed connection is
/// `Error{Malformed}` and the link ends.
#[tokio::test(flavor = "multi_thread")]
async fn subscribe_twice_is_malformed_and_ends() {
    let s = server(&XpcPeerCheck::UidOnly);
    let c = client(&s);
    c.send(&hello());
    assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
    c.send(&frame(&Request::Subscribe {}));
    assert!(matches!(next_reply(&c).await, Reply::StateChanged { .. }));
    c.send(&frame(&Request::Subscribe {}));
    assert_eq!(
        next_reply(&c).await,
        Reply::Error {
            code: IpcError::Malformed
        }
    );
    assert_ends_unserved(&c).await;
}

/// T19 (§13 connected / invalid, Agent killed): a subscriber whose client goes away frees its
/// slot: with `MAX_SUBSCRIBERS` taken, closing one lets a new `Subscribe` through.
#[tokio::test(flavor = "multi_thread")]
async fn client_gone_frees_subscription_slot() {
    let s = server(&XpcPeerCheck::UidOnly);
    let mut clients = Vec::new();
    for _ in 0..ocui_core::ipc::MAX_SUBSCRIBERS {
        let c = client(&s);
        c.send(&hello());
        assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
        c.send(&frame(&Request::Subscribe {}));
        assert!(matches!(next_reply(&c).await, Reply::StateChanged { .. }));
        clients.push(c);
    }
    let extra = client(&s);
    extra.send(&hello());
    assert!(matches!(next_reply(&extra).await, Reply::Hello { .. }));
    extra.send(&frame(&Request::Subscribe {}));
    assert_eq!(
        next_reply(&extra).await,
        Reply::Error {
            code: IpcError::TooManySubscribers
        }
    );
    clients.pop().unwrap().close();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let c = client(&s);
        c.send(&hello());
        assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
        c.send(&frame(&Request::Subscribe {}));
        match next_reply(&c).await {
            Reply::StateChanged { .. } => break,
            Reply::Error {
                code: IpcError::TooManySubscribers,
            } if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => panic!("{other:?}"),
        }
    }
}

/// T21 (in-process part): after the Helper cancels a connection for a bad shape, nothing more is
/// served on it: the client's next message (libxpc reconnects an interrupted client) reaches a new
/// server connection in `AwaitHello`, which answers `Ping` with `OutOfOrder`, not `Pong`.
#[tokio::test(flavor = "multi_thread")]
async fn message_after_cancel_is_not_served() {
    let s = server(&XpcPeerCheck::UidOnly);
    let c = client(&s);
    c.send(&hello());
    assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
    c.send_shape(&Shape::Empty);
    assert_ends_unserved(&c).await;
    c.send(&frame(&Request::Ping {}));
    match next(&c, QUIET).await {
        Some(Got::Frame(bytes)) => assert_eq!(
            decode_reply(split_frame(&bytes).unwrap()).unwrap(),
            Reply::Error {
                code: IpcError::OutOfOrder
            }
        ),
        Some(Got::Error(_)) | None => {}
        Some(Got::Other) => panic!("unexpected object"),
    }
    assert!(s.served.load(Ordering::SeqCst) <= 2);
}

/// T4 (AC 2, in-process): a server whose allowed uid is not this process's euid serves nothing
/// and ends the link.
#[tokio::test(flavor = "multi_thread")]
async fn other_uid_is_refused_in_process() {
    let s = server_with(
        &XpcPeerCheck::UidOnly,
        PeerPolicy {
            allowed_uid: me() + 1,
        },
        test_tunnel(),
    );
    let c = client(&s);
    c.send(&hello());
    assert_ends_unserved(&c).await;
}

/// T31 (§13 concurrency, §8 two clients at once): two XPC clients on one
/// Tunnel send at once; each gets only its own replies, and both XPC subscribers get each event.
/// (Task 030.02: the socket client this test also ran is gone with the socket.)
#[tokio::test(flavor = "multi_thread")]
async fn two_clients_get_only_their_own_replies_and_both_get_events() {
    let tunnel = test_tunnel();
    let s = server_with(&XpcPeerCheck::UidOnly, policy(), tunnel.clone());
    let a = client(&s);
    let b = client(&s);
    for c in [&a, &b] {
        c.send(&hello());
        assert!(matches!(next_reply(c).await, Reply::Hello { .. }));
    }
    let barrier = Arc::new(std::sync::Barrier::new(3));
    let (ba, bb) = (Arc::clone(&barrier), Arc::clone(&barrier));
    let (ca, cb) = (Arc::clone(&a), Arc::clone(&b));
    let (p, st) = (frame(&Request::Ping {}), frame(&Request::Status {}));
    let ta = std::thread::spawn(move || {
        ba.wait();
        ca.send(&p);
    });
    let tb = std::thread::spawn(move || {
        bb.wait();
        cb.send(&st);
    });
    barrier.wait();
    ta.join().unwrap();
    tb.join().unwrap();
    assert!(matches!(next_reply(&a).await, Reply::Pong { .. }));
    assert!(matches!(next_reply(&b).await, Reply::Status { .. }));
    assert!(next(&a, Duration::from_millis(300)).await.is_none());
    assert!(next(&b, Duration::from_millis(300)).await.is_none());
    for c in [&a, &b] {
        c.send(&frame(&Request::Subscribe {}));
        assert!(matches!(next_reply(c).await, Reply::StateChanged { .. }));
    }
    // An event both subscribers get: a `Connect` that the failing verify turns into a state
    // change (sent on a third connection).
    let third = client(&s);
    third.send(&hello());
    assert!(matches!(next_reply(&third).await, Reply::Hello { .. }));
    let body = connect_body();
    let mut connect = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    connect.extend_from_slice(body.as_bytes());
    third.send(&connect);
    let _ = next_reply(&third).await;
    for c in [&a, &b] {
        assert!(
            matches!(next_reply(c).await, Reply::StateChanged { .. }),
            "each subscriber gets the event"
        );
    }
    drop(s.tunnel);
}

/// A valid `Connect` body with a password.
fn connect_body() -> String {
    let profile = serde_json::json!({
        "id": "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f",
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
    });
    format!(r#"{{"type":"Connect","profile":{profile},"secret":{{"Password":"PLANTED-pw-030"}}}}"#)
}

/// T24 (AC 6 Debug): the owning wrappers' `Debug` prints no payload.
#[test]
fn debug_prints_no_payload() {
    let (object, conn) = debug_samples();
    assert_eq!(object, "XpcObject(..)");
    assert_eq!(conn, "XpcConnection(..) Listener(..)");
    for text in [object, conn] {
        assert!(!text.contains("PLANTED"), "{text}");
    }
}

/// Records every frame `serve_xpc_subscriber` sends.
#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<Vec<u8>>>,
}

impl FrameTransport for Recorder {
    fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
        self.sent.lock().unwrap().push(frame.to_vec());
        Ok(())
    }

    fn cancel(&self) {}
}

/// T10 (task 030.02, replaces the socket's slow-subscriber test): a subscription 64 events
/// behind still gets all 64 and no error; 65 behind gets `StateChanged` (its first state), then
/// `Error{Lagged}`, and the stream ends.
#[tokio::test]
async fn subscriber_lag_boundary() {
    use crate::tunnel::{StreamEvent, Subscription};
    use ocui_core::ipc::{SUBSCRIBER_QUEUE, ServerSession, TunnelState};
    use ocui_core::killswitch::KillSwitchStatus;

    for n in [SUBSCRIBER_QUEUE, SUBSCRIBER_QUEUE + 1] {
        let (events_tx, events) = tokio::sync::broadcast::channel(SUBSCRIBER_QUEUE);
        for _ in 0..n {
            events_tx
                .send(StreamEvent::State(TunnelState::Idle {}))
                .unwrap();
        }
        drop(events_tx);
        let (_cookies_tx, cookies) = mpsc::channel(1);
        let (_inbound_tx, mut inbound) = mpsc::channel(1);
        let subscription = Subscription {
            first: TunnelState::Idle {},
            first_kill_switch: KillSwitchStatus::Inactive,
            events,
            cookies,
        };
        let link = Recorder::default();
        let session = ServerSession::new(crate::helper_version().unwrap());
        serve_xpc_subscriber(&link, &mut inbound, session, subscription, me()).await;
        let replies: Vec<Reply> = link
            .sent
            .lock()
            .unwrap()
            .iter()
            .map(|f| decode_reply(split_frame(f).unwrap()).unwrap())
            .collect();
        let state = Reply::StateChanged {
            state: TunnelState::Idle {},
        };
        if n == SUBSCRIBER_QUEUE {
            assert_eq!(replies.len(), n + 1, "n = {n}");
            assert!(replies.iter().all(|r| *r == state), "n = {n}");
        } else {
            assert_eq!(
                replies,
                [
                    state,
                    Reply::Error {
                        code: IpcError::Lagged
                    }
                ],
                "n = {n}"
            );
        }
    }
}

/// Polls `cond` for at most 10 s (the connection tasks run on other threads).
async fn wait_for(what: &str, cond: impl Fn() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(std::time::Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Task 029.01 SC `accepted_hello_resets_the_timer` (XPC part, D14): an accepted `Hello`
/// counts once and the connection counts open until it ends; a connection the uid check
/// refuses, and a first frame that is not a `Hello`, count nothing.
#[tokio::test(flavor = "multi_thread")]
async fn accepted_hello_counts_the_peer_until_it_leaves() {
    let seen = Arc::new(crate::self_check::PeerSeen::default());
    let s = server_seen(
        &XpcPeerCheck::UidOnly,
        policy(),
        test_tunnel(),
        Arc::clone(&seen),
    );
    let c = client(&s);
    c.send(&hello());
    assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
    c.send(&frame(&Request::Ping {}));
    assert!(matches!(next_reply(&c).await, Reply::Pong { .. }));
    assert_eq!(seen.hellos(), 1);
    assert_eq!(seen.open(), 1);
    drop(c);
    wait_for("the connection's task ended", || seen.open() == 0).await;
    assert_eq!(seen.hellos(), 1);

    let seen = Arc::new(crate::self_check::PeerSeen::default());
    let s = server_seen(
        &XpcPeerCheck::UidOnly,
        PeerPolicy {
            allowed_uid: me() + 1,
        },
        test_tunnel(),
        Arc::clone(&seen),
    );
    let c = client(&s);
    c.send(&hello());
    assert_ends_unserved(&c).await;
    assert_eq!((seen.hellos(), seen.open()), (0, 0));

    let seen = Arc::new(crate::self_check::PeerSeen::default());
    let s = server_seen(
        &XpcPeerCheck::UidOnly,
        policy(),
        test_tunnel(),
        Arc::clone(&seen),
    );
    let c = client(&s);
    c.send(&frame(&Request::Ping {}));
    let _ = next(&c, Duration::from_secs(5)).await;
    assert_eq!(seen.hellos(), 0);
}

/// Task 029.01 (AC4, §8b): removal-like command names are unknown commands: each gets
/// `UnknownCommand` and closes the connection; none counts as a removal request.
#[tokio::test(flavor = "multi_thread")]
async fn removal_requests_are_unknown_commands() {
    for name in [
        "SelfRemove",
        "Uninstall",
        "Remove",
        "RemoveHelper",
        "Bootout",
        "Zz02901Test",
    ] {
        let s = server(&XpcPeerCheck::UidOnly);
        let c = client(&s);
        c.send(&hello());
        assert!(matches!(next_reply(&c).await, Reply::Hello { .. }));
        c.send(&encode(&serde_json::json!({ "type": name })).unwrap());
        assert_eq!(
            next_reply(&c).await,
            Reply::Error {
                code: IpcError::UnknownCommand
            },
            "{name}"
        );
        assert_ends_unserved(&c).await;
    }
}
