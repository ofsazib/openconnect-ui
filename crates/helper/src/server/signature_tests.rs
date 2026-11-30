//! Task 030: the peer signature check — fake verifiers through `connection::handle` and the whole
//! in-process server, and the real verifier (`platform::codesign`) against real peers.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::os::unix::net::UnixListener as StdListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ocui_core::ipc::{
    IpcError, PROTOCOL_VERSION, PeerPolicy, Reply, Request, ServerSession, SignatureFailure,
    SignaturePolicy, Step, TeamId, TunnelCommand, TunnelError, UnavailableReason, decode_reply,
    decode_request, encode,
};
use ocui_test_support::capture_logs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use super::Settings;
use super::signature::{AuditToken, PeerBinding, PeerVerifier, SignatureCheck, check_signature};
use crate::platform::codesign::{SecVerifier, peer_audit_token, shared_verifier};
use crate::tunnel::{self, TeardownTimers, TunnelConfig, TunnelHandle};

mod binding;

/// Upper bound for any single wait (a safety net, not a timing assumption).
const WAIT: Duration = Duration::from_secs(10);

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn team() -> TeamId {
    TeamId::parse("TESTTEAM01").unwrap()
}

// ---------- fakes ----------

/// A gate the fakes wait on, counting their calls; `open` lets every waiting and later call pass.
#[derive(Default)]
struct Gate {
    state: Mutex<(bool, usize)>,
    cv: Condvar,
}

impl Gate {
    fn open(&self) {
        self.state.lock().unwrap().0 = true;
        self.cv.notify_all();
    }

    fn calls(&self) -> usize {
        self.state.lock().unwrap().1
    }

    /// Waits until `n` calls have started.
    async fn wait_calls(self: &Arc<Self>, n: usize) {
        // A plain thread, not the blocking pool: the pool may be the thing the test fills.
        let gate = Arc::clone(self);
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let guard = gate.state.lock().unwrap();
            let (_g, timeout) = gate
                .cv
                .wait_timeout_while(guard, WAIT, |s| s.1 < n)
                .unwrap();
            let _ = tx.send(!timeout.timed_out());
        });
        assert!(rx.await.unwrap(), "{n} calls never started");
    }

    /// Records a call; when `block`, waits until the gate opens.
    fn enter(&self, block: bool) {
        let mut s = self.state.lock().unwrap();
        s.1 += 1;
        self.cv.notify_all();
        if block {
            while !s.0 {
                s = self.cv.wait(s).unwrap();
            }
        }
    }
}

/// Opens the gate when dropped, so a failing test never leaves blocking threads waiting.
struct OpenOnDrop(Arc<Gate>);

impl Drop for OpenOnDrop {
    fn drop(&mut self) {
        self.0.open();
    }
}

/// Returns `result` after the gate rule: calls numbered in `blocked` (1-based) wait for the gate.
struct Fake {
    result: Result<(), SignatureFailure>,
    gate: Arc<Gate>,
    blocked: fn(usize) -> bool,
    tokens: Mutex<Vec<AuditToken>>,
}

impl Fake {
    fn new(result: Result<(), SignatureFailure>) -> Arc<Self> {
        Self::gated(result, |_| false)
    }

    fn gated(result: Result<(), SignatureFailure>, blocked: fn(usize) -> bool) -> Arc<Self> {
        Arc::new(Self {
            result,
            gate: Arc::new(Gate::default()),
            blocked,
            tokens: Mutex::new(Vec::new()),
        })
    }
}

impl PeerVerifier for Fake {
    fn verify(&self, token: &AuditToken) -> Result<(), SignatureFailure> {
        self.tokens.lock().unwrap().push(*token);
        let n = self.gate.calls() + 1;
        self.gate.enter((self.blocked)(n));
        self.result
    }
}

/// A verifier no detector knows: it panics (T5).
struct Panics;

impl PeerVerifier for Panics {
    fn verify(&self, _: &AuditToken) -> Result<(), SignatureFailure> {
        panic!("test-defined verifier panics")
    }
}

fn enforced(verifier: Arc<dyn PeerVerifier>, timeout: Duration) -> SignatureCheck {
    SignatureCheck::enforced(verifier, timeout)
}

// ---------- rig: a temp listener driving `connection::handle` ----------

/// Counts the Tunnel's verify runs (a `Connect` that reached the Tunnel runs it).
struct Rig {
    _dir: tempfile::TempDir,
    path: PathBuf,
    listener: UnixListener,
    settings: Settings,
    tunnel: TunnelHandle,
    tunnel_verifies: Arc<AtomicUsize>,
}

fn rig(signature: SignatureCheck, allowed_uid: u32) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let tunnel_verifies = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&tunnel_verifies);
    let config = TunnelConfig::new(
        Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            Err(crate::VerifyError::VersionTimeout)
        }),
        TeardownTimers::PRODUCTION,
    );
    let (tunnel, _actor) = tunnel::spawn(config);
    Rig {
        _dir: dir,
        path,
        listener,
        settings: Settings {
            policy: PeerPolicy { allowed_uid },
            signature,
            version: crate::helper_version().unwrap(),
            read_timeout: Duration::from_secs(5),
        },
        tunnel,
        tunnel_verifies,
    }
}

impl Rig {
    /// Accepts one connection and serves it on its own task.
    async fn serve_one(&self) -> tokio::task::JoinHandle<()> {
        let (stream, _) = tokio::time::timeout(WAIT, self.listener.accept())
            .await
            .unwrap()
            .unwrap();
        tokio::spawn(super::connection::handle(
            stream,
            self.settings.clone(),
            self.tunnel.clone(),
        ))
    }

    async fn client(&self) -> UnixStream {
        UnixStream::connect(&self.path).await.unwrap()
    }
}

async fn send(s: &mut UnixStream, req: &Request) {
    s.write_all(&encode(req).unwrap()).await.unwrap();
}

async fn send_body(s: &mut UnixStream, body: &str) {
    let mut out = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    out.extend_from_slice(body.as_bytes());
    s.write_all(&out).await.unwrap();
}

/// The next reply, or `None` at EOF (or a reset).
async fn read_reply(s: &mut UnixStream) -> Option<Reply> {
    let mut header = [0u8; 4];
    match tokio::time::timeout(WAIT, s.read_exact(&mut header))
        .await
        .unwrap()
    {
        Ok(_) => {}
        Err(_) => return None,
    }
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).unwrap()];
    s.read_exact(&mut body).await.unwrap();
    Some(decode_reply(&body).unwrap())
}

async fn assert_rejected_then_eof(s: &mut UnixStream) {
    assert_eq!(
        read_reply(s).await,
        Some(Reply::Error {
            code: IpcError::PeerRejected
        })
    );
    assert_eq!(read_reply(s).await, None, "the connection closes");
}

fn hello() -> Request {
    Request::Hello {
        protocol_version: PROTOCOL_VERSION,
    }
}

/// A valid `Connect` body with a password (the secret-bearing frame).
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

// ---------- fake verifier table ----------

/// T1 (AC1, §13.1, §8b): each refused result → only `PeerRejected`, then EOF, before any queued
/// frame is read; the log names the kind; a queued `Subscribe` or `Connect` never reaches the
/// Tunnel.
#[tokio::test]
async fn each_refused_result_is_peer_rejected_before_read() {
    enum Queued {
        Ping,
        Subscribe,
        Connect,
    }
    let rows = [
        ("not signed", SignatureFailure::Unsigned, Queued::Ping),
        ("ad-hoc", SignatureFailure::RequirementNotMet, Queued::Ping),
        (
            "other team",
            SignatureFailure::RequirementNotMet,
            Queued::Ping,
        ),
        (
            "our team, <id>.helper",
            SignatureFailure::RequirementNotMet,
            Queued::Ping,
        ),
        (
            "check errors",
            SignatureFailure::Invalid { status: -67030 },
            Queued::Ping,
        ),
        (
            "peer gone",
            SignatureFailure::NoGuest { status: -67065 },
            Queued::Ping,
        ),
        (
            "token unavailable",
            SignatureFailure::TokenUnavailable,
            Queued::Ping,
        ),
        (
            "queued Subscribe",
            SignatureFailure::RequirementNotMet,
            Queued::Subscribe,
        ),
        (
            "queued Connect",
            SignatureFailure::RequirementNotMet,
            Queued::Connect,
        ),
    ];
    for (name, failure, queued) in rows {
        let logs = capture_logs();
        let fake = Fake::new(Err(failure));
        let rig = rig(enforced(fake.clone(), WAIT), me());
        let mut c = rig.client().await;
        send(&mut c, &hello()).await;
        match queued {
            Queued::Ping => send(&mut c, &Request::Ping {}).await,
            Queued::Subscribe => send(&mut c, &Request::Subscribe {}).await,
            Queued::Connect => send_body(&mut c, &connect_body()).await,
        }
        let task = rig.serve_one().await;
        assert_rejected_then_eof(&mut c).await;
        task.await.unwrap();
        assert_eq!(fake.gate.calls(), 1, "{name}");
        assert_eq!(rig.tunnel_verifies.load(Ordering::SeqCst), 0, "{name}");
        let text = logs.text();
        assert!(
            text.contains(&format!(
                "event=\"peer_rejected\" check=\"signature\" kind=\"{}\"",
                failure.kind()
            )),
            "{name}: {text}"
        );
        if let Some(status) = failure.status() {
            assert!(text.contains(&format!("status={status}")), "{name}: {text}");
        }
        assert!(!text.contains("hello_accepted"), "{name}: {text}");
        assert!(!text.contains("PLANTED"), "{name}: {text}");
    }
}

/// T2 (AC1 timeout, §4c): a check still running at the deadline refuses the peer.
#[tokio::test]
async fn verifier_timeout_is_peer_rejected() {
    let logs = capture_logs();
    let fake = Fake::gated(Ok(()), |_| true);
    let rig = rig(enforced(fake.clone(), Duration::from_millis(100)), me());
    let mut c = rig.client().await;
    send(&mut c, &hello()).await;
    let task = rig.serve_one().await;
    assert_rejected_then_eof(&mut c).await;
    task.await.unwrap();
    assert!(logs.text().contains("kind=\"timeout\""), "{}", logs.text());
    fake.gate.open();
}

/// T3 (AC2): a peer the verifier accepts is served.
#[tokio::test]
async fn valid_peer_is_served() {
    let fake = Fake::new(Ok(()));
    let rig = rig(enforced(fake.clone(), WAIT), me());
    let mut c = rig.client().await;
    let task = rig.serve_one().await;
    send(&mut c, &hello()).await;
    assert!(matches!(
        read_reply(&mut c).await,
        Some(Reply::Hello { .. })
    ));
    send(&mut c, &Request::Ping {}).await;
    assert_eq!(
        read_reply(&mut c).await,
        Some(Reply::Pong {
            helper_version: crate::helper_version().unwrap()
        })
    );
    assert_eq!(fake.gate.calls(), 1);
    drop(c);
    task.await.unwrap();
}

/// T4 (AC3): the verifier gets the peer's audit token: (a) this process over the socket, (b) a
/// child process — its pid, not ours.
#[tokio::test]
async fn verifier_gets_the_peer_audit_token() {
    let fake = Fake::new(Err(SignatureFailure::RequirementNotMet));
    let rig = rig(enforced(fake.clone(), WAIT), me());
    let mut c = rig.client().await;
    let task = rig.serve_one().await;
    assert_rejected_then_eof(&mut c).await;
    task.await.unwrap();
    let mut child = nc_child(&rig.path);
    let task = rig.serve_one().await;
    task.await.unwrap();
    let child_pid = child.id();
    stop(&mut child);
    let tokens = fake.tokens.lock().unwrap().clone();
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0].words()[5], std::process::id());
    assert_eq!(tokens[0].words()[1], nix::unistd::geteuid().as_raw());
    assert_eq!(tokens[1].words()[5], child_pid);
    assert_ne!(tokens[1].words()[5], std::process::id());
}

/// T5 (G1 default branch): a test-defined verifier that panics → refused; the next peer is served.
#[tokio::test]
async fn panicking_verifier_is_peer_rejected() {
    let logs = capture_logs();
    let bad = rig(enforced(Arc::new(Panics), WAIT), me());
    let mut c = bad.client().await;
    let task = bad.serve_one().await;
    assert_rejected_then_eof(&mut c).await;
    task.await.unwrap();
    assert!(
        logs.text().contains("kind=\"verifier_failed\""),
        "{}",
        logs.text()
    );
    let ok = rig(enforced(Fake::new(Ok(())), WAIT), me());
    let mut c = ok.client().await;
    let task = ok.serve_one().await;
    send(&mut c, &hello()).await;
    assert!(matches!(
        read_reply(&mut c).await,
        Some(Reply::Hello { .. })
    ));
    drop(c);
    task.await.unwrap();
}

/// T6 (G1 default branch): a status no table knows is refused and logged.
#[tokio::test]
async fn unknown_status_is_refused() {
    let logs = capture_logs();
    let rig = rig(
        enforced(
            Fake::new(Err(SignatureFailure::Invalid { status: 123_456 })),
            WAIT,
        ),
        me(),
    );
    let mut c = rig.client().await;
    let task = rig.serve_one().await;
    assert_rejected_then_eof(&mut c).await;
    task.await.unwrap();
    assert!(logs.text().contains("status=123456"), "{}", logs.text());
}

/// T7 (order): a peer of another uid never reaches the verifier.
#[tokio::test]
async fn wrong_uid_never_reaches_the_verifier() {
    let logs = capture_logs();
    let fake = Fake::new(Ok(()));
    let rig = rig(enforced(fake.clone(), WAIT), me() + 1);
    let mut c = rig.client().await;
    let task = rig.serve_one().await;
    assert_rejected_then_eof(&mut c).await;
    task.await.unwrap();
    assert_eq!(fake.gate.calls(), 0);
    assert!(
        logs.text()
            .contains("event=\"peer_rejected\" check=\"uid\""),
        "{}",
        logs.text()
    );
}

/// The check itself: `Disabled` never reads the token and binds nothing; `Enforced` with an
/// unreadable token is `TokenUnavailable` without calling the verifier; a passed check binds the
/// token it verified.
#[tokio::test]
async fn token_rules() {
    let read = AtomicUsize::new(0);
    let token = || {
        read.fetch_add(1, Ordering::SeqCst);
        Ok(AuditToken::from_raw([0; 8]))
    };
    assert_eq!(
        check_signature(&SignatureCheck::Disabled, token).await,
        Ok(PeerBinding::Unchecked)
    );
    assert_eq!(read.load(Ordering::SeqCst), 0);
    let fake = Fake::new(Ok(()));
    let check = enforced(fake.clone(), WAIT);
    assert_eq!(
        check_signature(&check, || Err(std::io::Error::other("x"))).await,
        Err(SignatureFailure::TokenUnavailable)
    );
    assert_eq!(fake.gate.calls(), 0);
    let words = [1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(
        check_signature(&check, || Ok(AuditToken::from_raw(words))).await,
        Ok(PeerBinding::Verified(AuditToken::from_raw(words)))
    );
    assert_eq!(
        fake.tokens.lock().unwrap().clone(),
        [AuditToken::from_raw(words)]
    );
}

// ---------- concurrency and the blocking-pool bound ----------

/// T12: a hung check does not hold up another peer: B is served while A's check is pending; A is
/// then refused at its timeout.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hung_check_does_not_block_other_peers() {
    let fake = Fake::gated(Ok(()), |n| n == 1);
    let rig = rig(enforced(fake.clone(), Duration::from_secs(1)), me());
    let mut a = rig.client().await;
    let task_a = rig.serve_one().await;
    fake.gate.wait_calls(1).await;
    let mut b = rig.client().await;
    let task_b = rig.serve_one().await;
    send(&mut b, &hello()).await;
    assert!(matches!(
        read_reply(&mut b).await,
        Some(Reply::Hello { .. })
    ));
    assert!(!task_a.is_finished(), "A is still being checked");
    assert_rejected_then_eof(&mut a).await;
    task_a.await.unwrap();
    drop(b);
    task_b.await.unwrap();
    fake.gate.open();
}

/// T37 (F1 a): at most 4 checks run at once; a 5th peer waiting for a permit is refused at the
/// timeout without reaching the verifier; the permits come back when the checks return.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn at_most_four_checks_run_at_once() {
    assert_eq!(ocui_core::ipc::SIGNATURE_CHECK_PERMITS, 4);
    let fake = Fake::gated(Ok(()), |n| n <= 5);
    let rig = rig(enforced(fake.clone(), Duration::from_millis(500)), me());
    let mut clients = Vec::new();
    let mut tasks = Vec::new();
    for n in 1..=4 {
        clients.push(rig.client().await);
        tasks.push(rig.serve_one().await);
        fake.gate.wait_calls(n).await;
    }
    clients.push(rig.client().await);
    tasks.push(rig.serve_one().await);
    for c in &mut clients {
        assert_rejected_then_eof(c).await;
    }
    for t in tasks {
        t.await.unwrap();
    }
    assert_eq!(fake.gate.calls(), 4, "the 5th peer never got a permit");
    fake.gate.open();
    let mut c = rig.client().await;
    let task = rig.serve_one().await;
    send(&mut c, &hello()).await;
    assert!(matches!(
        read_reply(&mut c).await,
        Some(Reply::Hello { .. })
    ));
    drop(c);
    task.await.unwrap();
    assert_eq!(fake.gate.calls(), 5);
}

/// T38 (F1 b): on a runtime of 5 blocking threads, 6 hung checks hold at most 4 of them, so the
/// Tunnel's `spawn_blocking(verify)` of a `Connect` still runs.
#[test]
fn hung_checks_leave_the_tunnel_blocking_path_running() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(5)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let fake = Fake::gated(Ok(()), |_| true);
        let _release = OpenOnDrop(Arc::clone(&fake.gate));
        let rig = rig(enforced(fake.clone(), Duration::from_millis(500)), me());
        let mut clients = Vec::new();
        for _ in 0..6 {
            clients.push(rig.client().await);
            let _task = rig.serve_one().await;
        }
        fake.gate.wait_calls(4).await;
        let mut session = ServerSession::new(crate::helper_version().unwrap());
        let _ = session.handle(Ok(hello()));
        let Step::Tunnel(cmd) = session.handle(decode_request(connect_body().as_bytes())) else {
            panic!("Connect is a Tunnel command");
        };
        assert!(matches!(cmd, TunnelCommand::Connect { .. }));
        let reply = tokio::time::timeout(WAIT, rig.tunnel.call(cmd))
            .await
            .expect("the Tunnel's blocking verify ran");
        assert_eq!(
            reply,
            Some(Reply::Refused {
                error: TunnelError::OpenconnectUnavailable {
                    reason: UnavailableReason::VersionTimeout
                }
            })
        );
        assert_eq!(rig.tunnel_verifies.load(Ordering::SeqCst), 1);
        assert_eq!(fake.gate.calls(), 4);
        fake.gate.open();
        drop(clients);
    });
}

// ---------- the whole in-process server: start_with → serve ----------

fn cli_on(socket: &Path) -> crate::cli::Cli {
    use clap::Parser;
    crate::cli::Cli::try_parse_from([
        "helper",
        "--socket",
        socket.to_str().unwrap(),
        "--allowed-uid",
        &me().to_string(),
    ])
    .unwrap()
}

/// T18 (AC4 dev build): a dev build logs the line once, builds no verifier, and serves a same-uid
/// peer on the uid check alone (twice: no second line).
#[tokio::test]
async fn dev_build_logs_once_and_checks_uid_only() {
    let logs = capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let unused = tempfile::tempdir().unwrap();
    let default = unused.path().join("d.sock").as_os_str().try_into().unwrap();
    let bound = crate::start_with(
        &cli_on(&socket),
        || panic!("not read"),
        me(),
        &default,
        SignaturePolicy::DevBuild,
        |_| panic!("a dev build builds no verifier"),
    )
    .unwrap();
    assert!(matches!(bound.settings.signature, SignatureCheck::Disabled));
    let server = tokio::spawn(super::serve(bound));
    for _ in 0..2 {
        let mut c = connect_when_ready(&socket).await;
        send(&mut c, &hello()).await;
        assert!(matches!(
            read_reply(&mut c).await,
            Some(Reply::Hello { .. })
        ));
    }
    server.abort();
    let text = logs.text();
    assert_eq!(
        text.matches("signature check disabled: dev build").count(),
        1,
        "{text}"
    );
}

/// T39 (F4 b, task 030.01): a team-id build no longer serves the socket, so its start builds no
/// socket verifier: `--socket` is refused (TR2) before the verifier factory runs; nothing is
/// bound.
#[test]
fn team_id_start_builds_no_socket_verifier() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let unused = tempfile::tempdir().unwrap();
    let default = unused.path().join("d.sock").as_os_str().try_into().unwrap();
    let err = crate::start_with(
        &cli_on(&socket),
        || panic!("not read"),
        me(),
        &default,
        SignaturePolicy::Enforced(team()),
        |_| panic!("no socket verifier in a team-id build"),
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "a team-id build serves only the XPC Mach service"
    );
    assert!(!socket.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(unused.path()).unwrap().count(), 0);
}

async fn connect_when_ready(socket: &Path) -> UnixStream {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match UnixStream::connect(socket).await {
            Ok(s) => return s,
            Err(_) if tokio::time::Instant::now() < deadline => tokio::task::yield_now().await,
            Err(e) => panic!("never listened: {e}"),
        }
    }
}

/// The child half of T14/T15: an in-process Helper built `Enforced(TESTTEAM01)` with the real
/// verifier refuses this (ad-hoc, linker-signed) test process, whatever the environment says and
/// whatever files sit in its socket directory or `HOME`. Run only as a child.
#[tokio::test]
#[ignore = "run as a child by the runtime-disable tests"]
async fn child_enforced_server_refuses_this_process() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["no-codesign", ".no-codesign", "codesign.disabled"] {
        std::fs::write(dir.path().join(name), "1\n").unwrap();
    }
    std::fs::write(dir.path().join("helper.toml"), "codesign = false\n").unwrap();
    let socket = dir.path().join("h.sock");
    // A team-id build serves no socket (task 030.01), so the enforced socket check is bound
    // directly, as task 030's code still serves it in this test.
    let path: ocui_core::ipc::SocketPath = socket.as_os_str().try_into().unwrap();
    let bound = super::listener::bind(
        &path,
        me(),
        me(),
        crate::helper_version().unwrap(),
        Duration::from_secs(5),
        enforced(
            shared_verifier(team()).unwrap(),
            ocui_core::ipc::SIGNATURE_CHECK_TIMEOUT,
        ),
    )
    .unwrap();
    assert!(matches!(
        bound.settings.signature,
        SignatureCheck::Enforced { .. }
    ));
    let server = tokio::spawn(super::serve(bound));
    let mut c = connect_when_ready(&socket).await;
    send(&mut c, &hello()).await;
    assert_rejected_then_eof(&mut c).await;
    server.abort();
}

/// Runs the child test with `env`; asserts it passed.
fn run_child(env: &[(&str, &std::ffi::OsStr)]) {
    // The test re-runs its own binary as the child process (T14/T15), not a security decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "server::signature_tests::child_enforced_server_refuses_this_process",
        "--ignored",
        "--test-threads=1",
    ]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// T14 (AC4 env, §8b): the disable-looking env vars change nothing.
#[test]
fn runtime_disable_env_has_no_effect() {
    let one = std::ffi::OsStr::new("1");
    let zero = std::ffi::OsStr::new("0");
    run_child(&[
        ("OCUI_NO_CODESIGN", one),
        ("OCUI_CODESIGN", zero),
        ("OCUI_DEV_BUILD", one),
    ]);
}

/// T15 (AC4 file): disable-looking files in `HOME` (and, in the child, in the socket directory)
/// change nothing.
#[test]
fn runtime_disable_files_have_no_effect() {
    let home = tempfile::tempdir().unwrap();
    for name in ["no-codesign", ".no-codesign", "codesign.disabled"] {
        std::fs::write(home.path().join(name), "1\n").unwrap();
    }
    std::fs::write(home.path().join("helper.toml"), "codesign = false\n").unwrap();
    run_child(&[("HOME", home.path().as_os_str())]);
}

// ---------- the real verifier ----------

/// `/usr/bin/nc -U <socket>` kept open (stdin piped).
fn nc_child(socket: &Path) -> Child {
    Command::new("/usr/bin/nc")
        .arg("-U")
        .arg(socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn real() -> SignatureCheck {
    enforced(Arc::new(SecVerifier::new(team()).unwrap()), WAIT)
}

/// Accepts one connection on `listener` and runs the real check on it.
async fn real_check_of_next(listener: &StdListener) -> Result<(), SignatureFailure> {
    let (stream, _) = listener.accept().unwrap();
    check_signature(&real(), || peer_audit_token(&stream))
        .await
        .map(|_| ())
}

/// T19 (§8, §8b): a peer that exited before the check is refused by the real verifier.
#[tokio::test]
async fn real_verifier_refuses_a_peer_that_exited() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.sock");
    let listener = StdListener::bind(&path).unwrap();
    let status = Command::new("/usr/bin/nc")
        .args(["-U", "-z"])
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.code().is_some(), "nc ran and exited");
    // Exited before the accept: the socket has no peer token left.
    assert_eq!(
        real_check_of_next(&listener).await,
        Err(SignatureFailure::TokenUnavailable)
    );
    // Exited after its token was read, before the SecCode lookup: no guest for that token.
    let mut child = nc_child(&path);
    let (stream, _) = listener.accept().unwrap();
    let token = peer_audit_token(&stream).unwrap();
    stop(&mut child);
    let result = SecVerifier::new(team()).unwrap().verify(&token);
    assert!(
        matches!(result, Err(SignatureFailure::NoGuest { .. })),
        "{result:?}"
    );
}

/// Compiles a tiny client (connects to argv[1], copies what it reads to stdout until EOF).
fn compile_client(dir: &Path) -> PathBuf {
    let src = dir.join("client.c");
    std::fs::write(
        &src,
        r"#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>
int main(int argc, char **argv) {
    struct sockaddr_un a; memset(&a, 0, sizeof a); a.sun_family = AF_UNIX;
    strncpy(a.sun_path, argv[1], sizeof a.sun_path - 1);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (connect(s, (struct sockaddr *)&a, sizeof a) != 0) return 3;
    char buf[256]; ssize_t n;
    while ((n = read(s, buf, sizeof buf)) > 0) write(1, buf, (size_t)n);
    return 0;
}
",
    )
    .unwrap();
    let out = dir.join("client");
    let st = Command::new("cc")
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .status()
        .unwrap();
    assert!(st.success(), "cc failed");
    out
}

fn adhoc_sign(bin: &Path, identifier: &str) {
    let st = Command::new("codesign")
        .args(["--force", "--sign", "-", "--identifier", identifier])
        .arg(bin)
        .status()
        .unwrap();
    assert!(st.success(), "codesign failed");
}

/// T20 (§13.6, §8b ad-hoc copy): the real verifier refuses (a) this linker-signed test process,
/// (b) an ad-hoc signed client carrying the Agent's identifier, (c) one carrying `<id>.helper` —
/// through `connection::handle`, which sends them `PeerRejected`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_verifier_refuses_ad_hoc_peers() {
    let rig = rig(real(), me());
    let mut c = rig.client().await;
    let task = rig.serve_one().await;
    assert_rejected_then_eof(&mut c).await;
    task.await.unwrap();

    let bins = tempfile::tempdir().unwrap();
    let client = compile_client(bins.path());
    let want = encode(&Reply::Error {
        code: IpcError::PeerRejected,
    })
    .unwrap();
    for identifier in [
        ocui_core::BUNDLE_ID.to_owned(),
        format!("{}.helper", ocui_core::BUNDLE_ID),
    ] {
        adhoc_sign(&client, &identifier);
        let child = Command::new(&client)
            .arg(&rig.path)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let task = rig.serve_one().await;
        task.await.unwrap();
        let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
            .await
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{identifier}");
        assert_eq!(out.stdout, want, "{identifier}");
    }
}

/// T20 kinds: the real verifier names an ad-hoc peer `RequirementNotMet`.
#[tokio::test]
async fn real_verifier_kind_for_this_process_is_requirement_not_met() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.sock");
    let listener = StdListener::bind(&path).unwrap();
    let _client = std::os::unix::net::UnixStream::connect(&path).unwrap();
    assert_eq!(
        real_check_of_next(&listener).await,
        Err(SignatureFailure::RequirementNotMet)
    );
}

/// T21 (§8b other signer): an Apple-signed peer (`/usr/bin/nc`, no team OU) is refused.
#[tokio::test]
async fn real_verifier_refuses_an_apple_signed_peer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.sock");
    let listener = StdListener::bind(&path).unwrap();
    let mut child = nc_child(&path);
    let result = real_check_of_next(&listener).await;
    stop(&mut child);
    assert_eq!(result, Err(SignatureFailure::RequirementNotMet));
}

/// T29: the refusal log of a real child peer carries the kind, never its pid or the socket path.
#[tokio::test]
async fn rejection_log_has_no_path_or_pid() {
    let logs = capture_logs();
    let rig = rig(
        enforced(Fake::new(Err(SignatureFailure::RequirementNotMet)), WAIT),
        me(),
    );
    let mut child = nc_child(&rig.path);
    let task = rig.serve_one().await;
    task.await.unwrap();
    let pid = child.id();
    stop(&mut child);
    let text = logs.text();
    assert!(text.contains("kind=\"requirement_not_met\""), "{text}");
    assert!(!text.contains(rig.path.to_str().unwrap()), "{text}");
    assert!(!text.contains('/'), "{text}");
    assert!(!text.contains("pid"), "{text}");
    for token in text.split(|c: char| !c.is_ascii_digit()) {
        assert_ne!(token, pid.to_string(), "{text}");
    }
}
