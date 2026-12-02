//! Task 010 T3b, T25, T26: one attempt against a test-local Helper, and the jitter source.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ocui_core::credentials::{
    CookieRule, MemoryCredentialStore, Password, PasswordRule, SessionCookie,
};
use ocui_core::ipc::{
    ExitReason, Reply, Request, Secret, TunnelError, TunnelState, UnavailableReason,
    decode_request, encode,
};
use ocui_core::profile::{ProfileFields, ProfileInput, Username};
use ocui_core::reconnect::Policy;
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::totp::TotpSecret;

use super::*;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const PW: &str = "PLANTED-pw-010";
const CK: &str = "PLANTED-ck-010";

fn profile() -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        server_fingerprint: Some("pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=".into()),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(ProfileId::parse(P1).unwrap(), fields)
}

/// An attempt id the way the driver gets one: from a policy's `Attempt` effect.
fn attempt_id() -> AttemptId {
    struct One;
    impl RandomSource for One {
        fn factor(&mut self) -> Factor {
            Factor::new(1000).unwrap()
        }
    }
    let mut policy = Policy::new(None);
    let id = profile().id();
    let state = TunnelState::Exited {
        profile_id: id,
        reason: ExitReason::CookieRejected,
        at: 1,
        was_connected: true,
    };
    let effects = policy.step(
        Input::State {
            state: &state,
            known: true,
            first: true,
        },
        Instant::now(),
        1,
        &mut One,
    );
    match effects.as_slice() {
        [Effect::Attempt { id, .. }] => *id,
        other => panic!("no attempt: {other:?}"),
    }
}

/// A memory store whose `get` can fail or panic, counting cookie reads.
#[derive(Default)]
struct TestStore {
    inner: MemoryCredentialStore,
    get_error: Option<CredentialError>,
    get_panics: bool,
    cookie_reads: AtomicUsize,
    password_reads: AtomicUsize,
    cookie_error: Option<CredentialError>,
}

impl TestStore {
    fn with(password: bool, cookie: bool) -> Self {
        let s = Self::default();
        let p = profile();
        if password {
            let pw = Password::parse(SecretString::from(PW.to_owned())).unwrap();
            s.inner.set(p.id(), p.fields().username(), &pw).unwrap();
        }
        if cookie {
            s.inner
                .set_cookie(p.id(), &SessionCookie::from_bytes(CK.as_bytes()).unwrap())
                .unwrap();
        }
        s
    }
}

impl CredentialStore for TestStore {
    fn get(&self, i: ProfileId, u: &Username) -> Result<Password, CredentialError> {
        self.password_reads.fetch_add(1, Ordering::SeqCst);
        assert!(!self.get_panics, "planted panic in a Keychain read");
        if let Some(e) = self.get_error {
            return Err(e);
        }
        self.inner.get(i, u)
    }
    fn set(&self, i: ProfileId, u: &Username, p: &Password) -> Result<(), CredentialError> {
        self.inner.set(i, u, p)
    }
    fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
        self.inner.has_password(i, u)
    }
    fn delete(&self, i: ProfileId, u: &Username) -> Result<(), CredentialError> {
        self.inner.delete(i, u)
    }
    fn delete_all_for_profile(&self, i: ProfileId) -> Result<usize, CredentialError> {
        self.inner.delete_all_for_profile(i)
    }
    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        self.inner.delete_all_items()
    }
    fn get_cookie(&self, i: ProfileId) -> Result<SessionCookie, CredentialError> {
        self.cookie_reads.fetch_add(1, Ordering::SeqCst);
        if let Some(e) = self.cookie_error {
            return Err(e);
        }
        self.inner.get_cookie(i)
    }
    fn set_cookie(&self, i: ProfileId, c: &SessionCookie) -> Result<(), CredentialError> {
        self.inner.set_cookie(i, c)
    }
    fn delete_cookie(&self, i: ProfileId) -> Result<(), CredentialError> {
        self.inner.delete_cookie(i)
    }
    fn get_totp(&self, i: ProfileId) -> Result<TotpSecret, CredentialError> {
        self.inner.get_totp(i)
    }
    fn set_totp(&self, i: ProfileId, t: &TotpSecret) -> Result<(), CredentialError> {
        self.inner.set_totp(i, t)
    }
    fn delete_totp(&self, i: ProfileId) -> Result<(), CredentialError> {
        self.inner.delete_totp(i)
    }
    fn has_totp(&self, i: ProfileId) -> Result<bool, CredentialError> {
        self.inner.has_totp(i)
    }
}

/// What the test Helper does with a request.
#[derive(Clone)]
enum Answer {
    Reply(Reply),
    Close,
}

/// A test Helper on a temp socket: counts accepted connections, records each request after
/// the `Hello` exchange, and answers it.
struct Server {
    _dir: tempfile::TempDir,
    helper: HelperEndpoint,
    accepted: Arc<AtomicUsize>,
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
    fn start(answer: Answer) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let accepted = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (a, r) = (Arc::clone(&accepted), Arc::clone(&requests));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                a.fetch_add(1, Ordering::SeqCst);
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
                match &answer {
                    Answer::Reply(reply) => {
                        let _ = s.write_all(&encode(reply).unwrap());
                    }
                    Answer::Close => drop(s),
                }
            }
        });
        Self {
            helper: HelperEndpoint::socket(path.to_str().unwrap().parse().unwrap()),
            _dir: dir,
            accepted,
            requests,
        }
    }

    fn accepted(&self) -> usize {
        self.accepted.load(Ordering::SeqCst)
    }
}

fn connecting() -> Answer {
    Answer::Reply(Reply::Connecting {
        profile_id: profile().id(),
    })
}

/// A sink that records what the attempt announced (task 013 round 2: `ConnectBuilt`).
#[derive(Default)]
struct Announced(Mutex<Vec<UiMsg>>);

impl UiSink for Announced {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().push(msg);
        true
    }
}

/// Runs one attempt to its end; returns what it sent to the driver.
async fn run(
    helper: &HelperEndpoint,
    store: Arc<dyn CredentialStore>,
    auth: Auth,
    cancelled: bool,
) -> Vec<DriverMsg> {
    run_announced(helper, store, auth, cancelled).await.0
}

/// [`run`], with what the attempt announced on the UI sink.
async fn run_announced(
    helper: &HelperEndpoint,
    store: Arc<dyn CredentialStore>,
    auth: Auth,
    cancelled: bool,
) -> (Vec<DriverMsg>, Vec<UiMsg>) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let id = attempt_id();
    let flag = Arc::new(AtomicBool::new(cancelled));
    let sink = Arc::new(Announced::default());
    attempt_task(
        helper.clone(),
        ocui_core::profile::PinnedProfile::try_from(profile()).unwrap(),
        store,
        auth,
        1,
        flag,
        sink.clone(),
        AttemptResult::new(tx, id),
    )
    .await;
    let mut got = Vec::new();
    while let Ok(m) = rx.try_recv() {
        got.push(m);
    }
    let announced = std::mem::take(&mut *sink.0.lock().unwrap());
    (got, announced)
}

fn outcome_only(msgs: &[DriverMsg]) -> AttemptOutcome {
    match msgs {
        [DriverMsg::Outcome { outcome, .. }] => *outcome,
        other => panic!("not one outcome: {other:?}"),
    }
}

/// T3b (AC2, R10): the secret follows `next_auth` for `CookieFirst`; `Password` never reads
/// the cookie.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attempt_secret_follows_next_auth() {
    let rows = [
        (
            "cookie stored, cookie first",
            true,
            Auth::CookieFirst,
            Some(CK),
            1,
        ),
        ("no cookie, cookie first", false, Auth::CookieFirst, None, 1),
        ("cookie stored, password", true, Auth::Password, None, 0),
    ];
    for (name, cookie, auth, want_cookie, cookie_reads) in rows {
        let server = Server::start(connecting());
        let store = Arc::new(TestStore::with(true, cookie));
        let (msgs, announced) = run_announced(&server.helper, store.clone(), auth, false).await;
        assert_eq!(outcome_only(&msgs), AttemptOutcome::Sent, "{name}");
        // Task 013 round 2 (F1): the frame was announced with the Profile's server.
        assert_eq!(
            announced,
            [UiMsg::ConnectBuilt {
                profile_id: profile().id(),
                server: profile().fields().server_url().clone(),
            }],
            "{name}"
        );
        let requests = std::mem::take(&mut *server.requests.lock().unwrap());
        match (requests.as_slice(), want_cookie) {
            (
                [
                    Request::Connect {
                        secret: Secret::Cookie(c),
                        ..
                    },
                ],
                Some(want),
            ) => assert_eq!(c.expose_secret(), want, "{name}"),
            (
                [
                    Request::Connect {
                        secret: Secret::Password(p),
                        profile,
                    },
                ],
                None,
            ) => {
                assert_eq!(p.expose_secret(), PW, "{name}");
                assert_eq!(profile.profile().id(), self::profile().id(), "{name}");
            }
            (other, _) => panic!("{name}: {other:?}"),
        }
        assert_eq!(
            store.cookie_reads.load(Ordering::SeqCst),
            cookie_reads,
            "{name}"
        );
    }
}

/// T25 (R4, Outbound order): every read error and reply maps to its outcome; a read error, a
/// panicked read or a set cancel flag opens no connection; an unsent result reports
/// `Failed(TaskEnded)`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines, reason = "one flat table per step")]
async fn attempt_outcome_table() {
    let reads = [
        (CredentialError::NotFound, AttemptOutcome::NoPassword),
        (CredentialError::Locked, AttemptOutcome::KeychainLocked),
        (
            CredentialError::AccessDenied,
            AttemptOutcome::KeychainDenied,
        ),
        (
            CredentialError::InvalidInput(PasswordRule::Empty),
            AttemptOutcome::Failed(FailKind::KeychainError),
        ),
        (
            CredentialError::InvalidCookie(CookieRule::Empty),
            AttemptOutcome::Failed(FailKind::KeychainError),
        ),
        (
            CredentialError::Other(-25300),
            AttemptOutcome::Failed(FailKind::KeychainError),
        ),
    ];
    for (error, want) in reads {
        assert_eq!(outcome_of_read(error), want);
        let server = Server::start(connecting());
        let store = TestStore {
            get_error: Some(error),
            ..TestStore::with(true, false)
        };
        let msgs = run(&server.helper, Arc::new(store), Auth::CookieFirst, false).await;
        assert_eq!(outcome_only(&msgs), want, "{error:?}");
        assert_eq!(server.accepted(), 0, "{error:?}");
    }
    // A panicked blocking read.
    let server = Server::start(connecting());
    let store = TestStore {
        get_panics: true,
        ..TestStore::with(true, false)
    };
    let msgs = run(&server.helper, Arc::new(store), Auth::Password, false).await;
    assert_eq!(
        outcome_only(&msgs),
        AttemptOutcome::Failed(FailKind::KeychainError)
    );
    assert_eq!(server.accepted(), 0);
    // The cancel flag set before the task runs: no outcome, no connection.
    let server = Server::start(connecting());
    let msgs = run(
        &server.helper,
        Arc::new(TestStore::with(true, true)),
        Auth::CookieFirst,
        true,
    )
    .await;
    assert_eq!(msgs, vec![]);
    assert_eq!(server.accepted(), 0);

    // Replies.
    let replies = [
        (connecting(), AttemptOutcome::Sent),
        (
            Answer::Reply(Reply::Refused {
                error: TunnelError::AlreadyConnected,
            }),
            AttemptOutcome::AlreadyConnected,
        ),
        (
            Answer::Reply(Reply::Refused {
                error: TunnelError::OpenconnectUnavailable {
                    reason: UnavailableReason::CopyInvalid,
                },
            }),
            AttemptOutcome::Failed(FailKind::OpenconnectUnavailable),
        ),
        (
            Answer::Reply(Reply::Refused {
                error: TunnelError::SpawnFailed,
            }),
            AttemptOutcome::Failed(FailKind::SpawnFailed),
        ),
        (
            Answer::Reply(Reply::Refused {
                error: TunnelError::NotConnected,
            }),
            AttemptOutcome::Failed(FailKind::Unreachable),
        ),
        (
            Answer::Reply(Reply::Disconnected {
                how: ocui_core::ipc::Teardown::Clean,
            }),
            AttemptOutcome::Failed(FailKind::Unreachable),
        ),
        (Answer::Close, AttemptOutcome::Failed(FailKind::Unreachable)),
    ];
    for (answer, want) in replies {
        let server = Server::start(answer);
        let msgs = run(
            &server.helper,
            Arc::new(TestStore::with(true, false)),
            Auth::CookieFirst,
            false,
        )
        .await;
        assert_eq!(outcome_only(&msgs), want);
        assert_eq!(server.accepted(), 1);
    }
    // No Helper at all.
    let dir = tempfile::tempdir().unwrap();
    let none = HelperEndpoint::socket(
        dir.path()
            .join("none.sock")
            .to_str()
            .unwrap()
            .parse()
            .unwrap(),
    );
    let msgs = run(
        &none,
        Arc::new(TestStore::with(true, false)),
        Auth::CookieFirst,
        false,
    )
    .await;
    assert_eq!(
        outcome_only(&msgs),
        AttemptOutcome::Failed(FailKind::Unreachable)
    );

    // An unsent result, dropped or held by a panicking thread, reports `Failed(TaskEnded)`.
    let (tx, mut rx) = mpsc::unbounded_channel();
    drop(AttemptResult::new(tx.clone(), attempt_id()));
    let held = AttemptResult::new(tx, attempt_id());
    let joined = std::thread::spawn(move || {
        let _held = held;
        panic!("planted panic in an attempt task");
    })
    .join();
    assert!(joined.is_err());
    for _ in 0..2 {
        assert!(matches!(
            rx.try_recv(),
            Ok(DriverMsg::Outcome {
                outcome: AttemptOutcome::Failed(FailKind::TaskEnded),
                ..
            })
        ));
    }
    assert!(rx.try_recv().is_err());
}

/// T26 (R5): `StdRandom` gives factors in [0.8, 1.2] that vary.
#[test]
fn std_random_in_bounds_and_varies() {
    let mut r = StdRandom::new();
    let values: Vec<u16> = (0..1000).map(|_| r.factor().permille()).collect();
    assert!(values.iter().all(|v| (800..=1200).contains(v)));
    let distinct: std::collections::HashSet<u16> = values.into_iter().collect();
    assert!(distinct.len() > 100, "{}", distinct.len());
}

/// A Wi-Fi port with Location not asked yet: nothing is read (task 023).
struct NoWifi;

impl ocui_core::trust::WifiInfo for NoWifi {
    fn read(&self, _want_ssid: bool) -> ocui_core::trust::WifiReading {
        ocui_core::trust::WifiReading {
            auth: ocui_core::trust::LocationAuth::NotDetermined,
            ssid: ocui_core::trust::SsidRead::NotRead,
        }
    }
}

/// A clock fixed at its start whose timer never fires.
struct StillClock {
    at: Instant,
    wall: u64,
}

impl Clock for StillClock {
    fn now(&self) -> Instant {
        self.at
    }
    fn wall(&self) -> u64 {
        self.wall
    }
    fn sleep_until(&self, _at: Instant) -> impl Future<Output = ()> + Send {
        std::future::pending()
    }
}

struct ChanSink(Mutex<std::sync::mpsc::Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

/// Feeds the driver `first` as the first state (and once more as a later state); returns every
/// `FirstStateTaken` it sent.
async fn first_taken(first: TunnelState, marker: Option<CancelledDrop>) -> Vec<bool> {
    const WALL: u64 = 1_800_000_000;
    struct Half;
    impl RandomSource for Half {
        fn factor(&mut self) -> Factor {
            Factor::new(1000).unwrap()
        }
    }
    let dir = tempfile::tempdir().unwrap();
    if let Some(m) = marker {
        super::super::marker_file::save(dir.path(), m).unwrap();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let (dtx, drx) = mpsc::unbounded_channel();
    let missing = HelperEndpoint::socket(
        dir.path()
            .join("none.sock")
            .to_str()
            .unwrap()
            .parse()
            .unwrap(),
    );
    let driver = tokio::spawn(reconnect_driver(
        DriverDeps {
            helper: missing,
            profiles: vec![profile()],
            store: Arc::new(TestStore::with(true, false)),
            sink: Arc::new(ChanSink(Mutex::new(tx))),
            clock: StillClock {
                at: Instant::now(),
                wall: WALL,
            },
            random: Box::new(Half),
            marker_dir: Some(dir.path().to_path_buf()),
            suspend_wait: std::time::Duration::from_secs(1),
            wifi: Arc::new(NoWifi),
            wifi_timeout: std::time::Duration::from_secs(2),
            trust_settings: ocui_core::settings::AppSettings::default(),
        },
        drx,
        dtx.clone(),
    ));
    dtx.send(DriverMsg::State {
        state: first,
        first: true,
    })
    .unwrap();
    dtx.send(DriverMsg::State {
        state: TunnelState::Idle {},
        first: false,
    })
    .unwrap();
    // Wait for the first report, then give the driver time to step the second state.
    let mut got = Vec::new();
    let take = |got: &mut Vec<bool>| {
        while let Ok(m) = rx.try_recv() {
            if let UiMsg::FirstStateTaken { policy_active } = m {
                got.push(policy_active);
            }
        }
    };
    let end = Instant::now() + std::time::Duration::from_secs(10);
    while got.is_empty() && Instant::now() < end {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        take(&mut got);
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    take(&mut got);
    driver.abort();
    got
}

/// T31 (task 022, D1): the driver reports `policy_active` once, `true` only for `Waiting` and
/// `Attempting`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_state_taken_reports_policy() {
    const WALL: u64 = 1_800_000_000;
    let p = profile().id();
    let exited = |reason| TunnelState::Exited {
        profile_id: p,
        reason,
        at: WALL - 5,
        was_connected: true,
    };
    let net = ExitReason::Exited {
        code_or_signal: ocui_core::ipc::ExitKind::Code(1),
    };
    let rows: [(&str, TunnelState, Option<CancelledDrop>, bool); 7] = [
        ("idle", TunnelState::Idle {}, None, false),
        (
            "awaiting otp (task 018: a Tunnel mid-connect, no drop)",
            TunnelState::AwaitingOtp { profile_id: p },
            None,
            false,
        ),
        ("waiting", exited(net.clone()), None, true),
        ("attempting", exited(ExitReason::CookieRejected), None, true),
        ("gave up", exited(ExitReason::AuthFailed), None, false),
        (
            "suspended (task 014: the wake run resumes it)",
            TunnelState::Suspended {
                profile_id: p,
                at: WALL - 5,
            },
            None,
            true,
        ),
        (
            "cancelled drop",
            exited(net),
            Some(CancelledDrop::new(p, WALL - 5)),
            false,
        ),
    ];
    for (name, first, marker, active) in rows {
        assert_eq!(first_taken(first, marker).await, [active], "{name}");
    }
}

/// T38 (task 032): `Refused { KillSwitchFailed }` is a counted failure retried like `SpawnFailed`.
#[test]
fn refused_kill_switch_failed_is_counted() {
    assert_eq!(
        outcome_of_reply(&Ok(Reply::Refused {
            error: TunnelError::KillSwitchFailed
        })),
        AttemptOutcome::Failed(FailKind::KillSwitchFailed)
    );
}

/// Task 014 sibling: a `Refused { Busy }` reply to a `Connect` (never sent by the Helper) maps
/// to `Failed(Unreachable)` like any unlisted reply.
#[test]
fn refused_busy_is_unreachable() {
    assert_eq!(
        outcome_of_reply(&Ok(Reply::Refused {
            error: TunnelError::Busy
        })),
        AttemptOutcome::Failed(FailKind::Unreachable)
    );
    assert_eq!(
        outcome_of_reply(&Ok(Reply::Kicked {})),
        AttemptOutcome::Failed(FailKind::Unreachable)
    );
}

/// Task 014 external failure: `Suspend` and `Kick` to a Helper that isn't running log a warning
/// with the error kind and return (no retry).
#[test]
fn suspend_and_kick_failures_are_logged_and_change_nothing() {
    let logs = ocui_test_support::capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let helper = HelperEndpoint::socket(
        dir.path()
            .join("none.sock")
            .to_str()
            .unwrap()
            .parse()
            .unwrap(),
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        suspend_task(helper.clone(), std::time::Duration::from_secs(10)).await;
        kick_task(helper).await;
    });
    let text = logs.text();
    assert!(
        text.contains("suspend_failed") && text.contains("kind=\"not_running\""),
        "{text}"
    );
    assert!(text.contains("kick_failed"), "{text}");
}

/// An SSO Profile (task 020): `profile()` with `auth = sso`.
fn sso_profile() -> Profile {
    let mut input = profile().fields().to_input();
    input.auth = Some("sso".into());
    Profile::new(profile().id(), ProfileFields::parse(&input).unwrap())
}

/// T26 (AC7, AC8, Guard 4): an SSO Profile's attempt by the closed table: the stored cookie, or
/// `SignInNeeded` / the Keychain outcomes with no socket; the password is never read.
#[tokio::test]
async fn sso_attempt_closed_table() {
    let rows: [(Auth, bool, Option<CredentialError>, Option<AttemptOutcome>); 7] = [
        (Auth::CookieFirst, true, None, None),
        (
            Auth::CookieFirst,
            false,
            None,
            Some(AttemptOutcome::SignInNeeded),
        ),
        (
            Auth::CookieFirst,
            true,
            Some(CredentialError::InvalidCookie(CookieRule::Empty)),
            Some(AttemptOutcome::SignInNeeded),
        ),
        (
            Auth::CookieFirst,
            true,
            Some(CredentialError::Locked),
            Some(AttemptOutcome::KeychainLocked),
        ),
        (
            Auth::CookieFirst,
            true,
            Some(CredentialError::AccessDenied),
            Some(AttemptOutcome::KeychainDenied),
        ),
        (
            Auth::CookieFirst,
            true,
            Some(CredentialError::Other(-1)),
            Some(AttemptOutcome::Failed(FailKind::KeychainError)),
        ),
        (
            Auth::Password,
            true,
            None,
            Some(AttemptOutcome::SignInNeeded),
        ),
    ];
    for (auth, cookie, cookie_error, want) in rows {
        let server = Server::start(connecting());
        let store = Arc::new(TestStore {
            cookie_error,
            ..TestStore::with(true, cookie)
        });
        let (tx, mut rx) = mpsc::unbounded_channel();
        attempt_task(
            server.helper.clone(),
            PinnedProfile::try_from(sso_profile()).unwrap(),
            store.clone(),
            auth,
            1,
            Arc::new(AtomicBool::new(false)),
            Arc::new(Announced::default()),
            AttemptResult::new(tx, attempt_id()),
        )
        .await;
        let mut msgs = Vec::new();
        while let Ok(m) = rx.try_recv() {
            msgs.push(m);
        }
        let row = format!("{auth:?} cookie={cookie} {cookie_error:?}");
        assert_eq!(store.password_reads.load(Ordering::SeqCst), 0, "{row}");
        if let Some(o) = want {
            assert_eq!(outcome_only(&msgs), o, "{row}");
            assert_eq!(server.accepted(), 0, "{row}");
        } else {
            {
                assert_eq!(outcome_only(&msgs), AttemptOutcome::Sent, "{row}");
                let reqs = server.requests.lock().unwrap();
                assert!(
                    matches!(
                        reqs.as_slice(),
                        [Request::Connect {
                            secret: Secret::Cookie(c),
                            ..
                        }] if c.expose_secret() == CK
                    ),
                    "{row}"
                );
            }
        }
        if auth == Auth::Password {
            assert_eq!(store.cookie_reads.load(Ordering::SeqCst), 0, "{row}");
        }
    }
    for (e, want) in [
        (CredentialError::NotFound, AttemptOutcome::SignInNeeded),
        (
            CredentialError::InvalidInput(PasswordRule::Empty),
            AttemptOutcome::Failed(FailKind::KeychainError),
        ),
        (
            CredentialError::InvalidTotp,
            AttemptOutcome::Failed(FailKind::KeychainError),
        ),
    ] {
        assert_eq!(sso_outcome_of_read(e), want);
    }
}

/// Task 023 T44 (PF4): the launch rule waits for the start report longer than one read may take
/// (also a `const` assertion in the module).
#[test]
fn launch_wait_exceeds_read_timeout() {
    assert_eq!(super::WIFI_READ_TIMEOUT, std::time::Duration::from_secs(2));
    assert_eq!(
        ocui_core::launch::LAUNCH_TRUST_WAIT,
        std::time::Duration::from_secs(5)
    );
    assert!(ocui_core::launch::LAUNCH_TRUST_WAIT > super::WIFI_READ_TIMEOUT);
}

/// Task 023 T24: `WifiChanged` from a monitor queues `DriverMsg::WifiChanged` (no name).
#[test]
fn wifi_changed_is_forwarded() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sink = super::super::system::SystemSink::new(tx);
    assert!(sink.send(super::super::system::SystemEvent::WifiChanged));
    assert_eq!(rx.try_recv().unwrap(), DriverMsg::WifiChanged);
    assert_eq!(
        super::super::system::SystemEvent::WifiChanged.kind(),
        "wifi_changed"
    );
}
