//! Task 010 T15–T24, T19b, T34–T36: the Reconnect policy through the controller, its driver and a fake
//! Helper, with injected time (a fake clock the test advances) and a fixed jitter factor.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with menu_flow, which uses the rest"
)]
mod fake_helper;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::marker_file;
use agent::runtime::reconnect::Clock;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop};
use fake_helper::{FakeHelper, Script};
use ocui_core::credentials::{
    CredentialError, CredentialStore, MemoryCredentialStore, Password, SessionCookie,
};
use ocui_core::ipc::{
    ExitKind, ExitReason, Reply, Request, Secret, SocketPath, TunnelError, TunnelState,
    decode_request,
};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput, Username};
use ocui_core::reconnect::marker::{self, MARKER_FILE_NAME};
use ocui_core::reconnect::{CancelledDrop, Factor, RandomSource, ReconnectView};
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::settings_model::{JobResult, Outcome};
use ocui_core::ui_model::{IconKind, QuitChoice};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const PW: &str = "PLANTED-pw-010";
const CK1: &str = "PLANTED-ck1-010";
const CK2: &str = "PLANTED-ck2-010";
const W: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(10);
/// How long a test watches for a frame that must not come.
const QUIET: Duration = Duration::from_millis(300);

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str, user: &str, server: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: server.into(),
        username: user.into(),
        // Task 013: a stored pin, so a click connects (no fingerprint probe).
        server_fingerprint: Some(PIN.into()),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

/// The Server fingerprint the Profiles of these tests have stored (task 013).
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn work() -> Profile {
    profile(P1, "Work", "u", "vpn.example.com")
}

fn home() -> Profile {
    profile(P2, "Home", "h", "home.example.com")
}

fn cookie(s: &str) -> SessionCookie {
    SessionCookie::from_bytes(s.as_bytes()).unwrap()
}

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.1".parse().unwrap(),
        since: W,
    }
}

fn connecting(i: &str) -> TunnelState {
    TunnelState::Connecting { profile_id: id(i) }
}

fn net() -> ExitReason {
    ExitReason::Exited {
        code_or_signal: ExitKind::Code(1),
    }
}

fn exited(i: &str, reason: ExitReason, at: u64, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason,
        at,
        was_connected,
    }
}

fn pid(i: &str) -> String {
    format!("profile:{i}")
}

/// A clock the test moves: monotonic `base + offset`, wall `wall0 + offset`; sleepers wake on
/// each move.
#[derive(Clone)]
struct FakeClock {
    base: Instant,
    wall0: u64,
    offset: Arc<Mutex<Duration>>,
    moved: tokio::sync::watch::Sender<()>,
}

impl FakeClock {
    fn new(wall0: u64) -> Self {
        Self {
            base: Instant::now(),
            wall0,
            offset: Arc::default(),
            moved: tokio::sync::watch::channel(()).0,
        }
    }

    fn advance(&self, d: Duration) {
        *self.offset.lock().unwrap() += d;
        self.moved.send_replace(());
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        self.base + *self.offset.lock().unwrap()
    }

    fn wall(&self) -> u64 {
        self.wall0 + self.offset.lock().unwrap().as_secs()
    }

    fn sleep_until(&self, at: Instant) -> impl Future<Output = ()> + Send {
        let mut rx = self.moved.subscribe();
        let clock = self.clone();
        async move {
            while clock.now() < at {
                if rx.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        }
    }
}

/// Factor 1.0.
struct One;

impl RandomSource for One {
    fn factor(&mut self) -> Factor {
        Factor::new(1000).unwrap()
    }
}

/// A gate a store call waits on; `entered` counts the calls that reached it.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
    entered: Mutex<usize>,
    entered_cv: Condvar,
}

impl Gate {
    fn pass(&self) {
        *self.entered.lock().unwrap() += 1;
        self.entered_cv.notify_all();
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.cv.wait(open).unwrap();
        }
    }
    fn wait_entered(&self) {
        let mut n = self.entered.lock().unwrap();
        let end = Instant::now() + WAIT;
        while *n == 0 {
            assert!(Instant::now() < end, "nothing reached the gate");
            n = self.entered_cv.wait_timeout(n, WAIT).unwrap().0;
        }
    }
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

/// A memory store; `get_cookie` can wait on a gate; counts password reads.
#[derive(Default)]
struct TestStore {
    inner: MemoryCredentialStore,
    cookie_gate: Option<Arc<Gate>>,
    gets: AtomicUsize,
}

impl TestStore {
    fn with(p: &Profile, cookie_value: Option<&str>) -> Self {
        let s = Self::default();
        let pw = Password::parse(SecretString::from(PW.to_owned())).unwrap();
        s.inner.set(p.id(), p.fields().username(), &pw).unwrap();
        if let Some(c) = cookie_value {
            s.inner.set_cookie(p.id(), &cookie(c)).unwrap();
        }
        s
    }

    fn add(&self, p: &Profile) {
        let pw = Password::parse(SecretString::from(PW.to_owned())).unwrap();
        self.inner.set(p.id(), p.fields().username(), &pw).unwrap();
    }
}

impl CredentialStore for TestStore {
    fn get(&self, i: ProfileId, u: &Username) -> Result<Password, CredentialError> {
        self.gets.fetch_add(1, Ordering::SeqCst);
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
    fn get_cookie(&self, i: ProfileId) -> Result<SessionCookie, CredentialError> {
        if let Some(g) = &self.cookie_gate {
            g.pass();
        }
        self.inner.get_cookie(i)
    }
    fn set_cookie(&self, i: ProfileId, c: &SessionCookie) -> Result<(), CredentialError> {
        self.inner.set_cookie(i, c)
    }
    fn delete_cookie(&self, i: ProfileId) -> Result<(), CredentialError> {
        self.inner.delete_cookie(i)
    }
}

struct NoDesktop;

impl Desktop for NoDesktop {
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::Cancel
    }
    fn open_folder(&self, _dir: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
    }
}

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

struct Harness {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    clock: FakeClock,
    view: Option<ReconnectView>,
}

fn harness(fake: &FakeHelper, profiles: Vec<Profile>, store: Arc<dyn CredentialStore>) -> Harness {
    harness_with(fake, profiles, store, None, W)
}

/// A harness whose driver keeps its marker in `marker_dir` and whose wall clock starts at
/// `wall0`.
/// A login item the reconnect tests never touch (no Settings window opens its worker's calls).
struct NoLoginItem;

impl ocui_core::login_item::LoginItem for NoLoginItem {
    fn status(&self) -> isize {
        0
    }
    fn register(&self) -> Result<(), ocui_core::login_item::LoginItemError> {
        Ok(())
    }
    fn unregister(&self) -> Result<(), ocui_core::login_item::LoginItemError> {
        Ok(())
    }
    fn open_login_items(&self) {}
}

fn harness_with(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    marker_dir: Option<PathBuf>,
    wall0: u64,
) -> Harness {
    let (tx, rx) = mpsc::channel();
    let clock = FakeClock::new(wall0);
    let socket: SocketPath = fake.path().to_str().unwrap().parse().unwrap();
    let ctl = Controller::new(ControllerDeps {
        socket,
        profiles,
        profiles_unreadable: false,
        store,
        profile_repo: Box::new(agent::runtime::settings_worker::UnavailableRepo),
        desktop: Box::new(NoDesktop),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: clock.now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: clock.clone(),
        random: Box::new(One),
        marker_dir,
        login_item: Arc::new(NoLoginItem),
    })
    .unwrap();
    Harness {
        ctl: Some(ctl),
        rx,
        clock,
        view: None,
    }
}

impl Harness {
    fn handle(&mut self, msg: UiMsg) -> Control {
        if let UiMsg::Reconnect(v) = &msg {
            self.view = *v;
        }
        let (now, wall) = (self.clock.now(), self.clock.wall());
        self.ctl.as_mut().unwrap().handle(msg, now, wall)
    }

    fn pump_until(&mut self, pred: impl Fn(&UiMsg) -> bool) -> Control {
        loop {
            let msg = self
                .rx
                .recv_timeout(WAIT)
                .expect("no worker message within 10 s");
            let hit = pred(&msg);
            let control = self.handle(msg);
            if hit {
                return control;
            }
        }
    }

    fn pump_state(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::State(_)));
    }

    /// Feeds messages until an `Exited` state was handled (it reached the driver).
    fn pump_exited(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Exited { .. })));
    }

    fn pump_view(&mut self, pred: impl Fn(Option<ReconnectView>) -> bool) {
        self.pump_until(|m| matches!(m, UiMsg::Reconnect(v) if pred(*v)));
    }

    /// Feeds every message that arrives within `QUIET`.
    fn drain_quiet(&mut self) {
        let end = Instant::now() + QUIET;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.rx.recv_timeout(left) {
                Ok(msg) => {
                    self.handle(msg);
                }
                Err(_) => return,
            }
        }
    }

    fn status(&self) -> String {
        self.ctl.as_ref().unwrap().view(self.clock.now()).status
    }

    fn icon(&self) -> IconKind {
        self.ctl.as_ref().unwrap().view(self.clock.now()).icon
    }

    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

fn publish(fake: &FakeHelper, state: TunnelState) {
    fake.publish(&Reply::StateChanged { state });
}

fn is_waiting(v: Option<ReconnectView>, n: u32) -> bool {
    matches!(v, Some(ReconnectView::Waiting { attempt, .. }) if attempt == n)
}

fn is_attempting(v: Option<ReconnectView>, n: u32) -> bool {
    matches!(v, Some(ReconnectView::Attempting { attempt, .. }) if attempt == n)
}

fn secret_of(fake: &FakeHelper, n: usize) -> (ProfileId, Secret) {
    let frames = fake.wait_for("Connect", n);
    let raw = &frames
        .iter()
        .filter(|f| f.kind == "Connect")
        .nth(n - 1)
        .unwrap()
        .raw;
    match decode_request(raw).unwrap() {
        Request::Connect { profile, secret } => (profile.profile().id(), secret),
        other => panic!("not a Connect: {other:?}"),
    }
}

fn is_cookie(s: &Secret, want: &str) -> bool {
    matches!(s, Secret::Cookie(c) if c.expose_secret() == want)
}

fn is_password(s: &Secret) -> bool {
    matches!(s, Secret::Password(p) if p.expose_secret() == PW)
}

/// Starts with `Work` connected, then drops it; returns once the policy is waiting.
fn connected_then_drop(
    store: Arc<dyn CredentialStore>,
    profiles: Vec<Profile>,
) -> (FakeHelper, Harness) {
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness(&fake, profiles, store);
    h.pump_state();
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_view(|v| is_waiting(v, 1));
    (fake, h)
}

/// T15 (AC1, AC9, §13-10): drops show the reconnecting texts, each attempt sends one Connect,
/// and the 8th failure shows the give-up text.
#[test]
fn drops_show_reconnect_texts_then_give_up() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    let delays = [2u64, 4, 8, 16, 32, 60, 60, 60];
    for (i, d) in delays.iter().enumerate() {
        let n = u32::try_from(i + 1).unwrap();
        assert_eq!(
            h.status(),
            format!("Reconnecting to Work (attempt {n}) in {d} s…")
        );
        assert_eq!(h.icon(), IconKind::Reconnecting);
        h.clock.advance(Duration::from_secs(*d - 1));
        assert_eq!(
            h.status(),
            format!("Reconnecting to Work (attempt {n}) in 1 s…")
        );
        h.clock.advance(Duration::from_secs(1));
        fake.wait_for("Connect", i + 1);
        h.pump_view(|v| is_attempting(v, n));
        assert_eq!(h.status(), format!("Reconnecting to Work (attempt {n})…"));
        publish(&fake, connecting(P1));
        let at = h.clock.wall();
        publish(&fake, exited(P1, net(), at, false));
        if n < 8 {
            h.pump_view(|v| is_waiting(v, n + 1));
        } else {
            h.pump_view(|v| matches!(v, Some(ReconnectView::GaveUp { .. })));
        }
    }
    assert_eq!(
        h.status(),
        "Error: reconnect failed — gave up after 8 attempts"
    );
    assert_eq!(h.icon(), IconKind::Error);
    h.clock.advance(Duration::from_secs(3600));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 8);
    h.shutdown();
}

/// T16 (AC2, §13-3, F2): cookie first; after `CookieRejected` the password at once; a cookie the
/// password reconnect prints is stored and tried first on the next drop.
#[test]
fn cookie_first_then_password_without_delay() {
    let p = work();
    let store = Arc::new(TestStore::with(&p, Some(CK1)));
    let (fake, mut h) = connected_then_drop(store.clone(), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    let (who, s1) = secret_of(&fake, 1);
    assert_eq!(who, id(P1));
    assert!(is_cookie(&s1, CK1), "{s1:?}");
    h.pump_view(|v| is_attempting(v, 1));
    publish(&fake, connecting(P1));
    let at = h.clock.wall();
    publish(&fake, exited(P1, ExitReason::CookieRejected, at, false));
    h.pump_exited();
    // No clock move: the password attempt follows at once, same number.
    let (_, s2) = secret_of(&fake, 2);
    assert!(is_password(&s2), "{s2:?}");
    assert_eq!(h.status(), "Reconnecting to Work (attempt 1)…");
    publish(&fake, connecting(P1));
    fake.publish(&Reply::CookieIssued {
        profile_id: id(P1),
        cookie: cookie(CK2),
    });
    publish(&fake, connected(P1));
    h.pump_view(|v| v.is_none());
    let end = Instant::now() + WAIT;
    while store
        .inner
        .get_cookie(id(P1))
        .map(|c| c.expose_secret().to_owned())
        != Ok(CK2.to_owned())
    {
        assert!(Instant::now() < end, "the new cookie was not stored");
        std::thread::yield_now();
    }
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_view(|v| is_waiting(v, 1));
    h.clock.advance(Duration::from_secs(2));
    let (_, s3) = secret_of(&fake, 3);
    assert!(is_cookie(&s3, CK2), "{s3:?}");
    h.shutdown();
}

/// T17 (AC6, §13-7): `Cancel reconnect` while waiting sends nothing; a Connect of another
/// Profile while waiting sends exactly the user's Connect.
#[test]
fn cancel_and_user_actions_send_no_attempt() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    assert_eq!(h.handle(UiMsg::Menu(pid(P1))), Control::Continue);
    h.pump_view(|v| v.is_none());
    h.clock.advance(Duration::from_secs(180));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0);
    assert_eq!(h.status(), "Error: openconnect exited");
    h.shutdown();

    let (p, q) = (work(), home());
    let store = TestStore::with(&p, None);
    store.add(&q);
    let (fake, mut h) = connected_then_drop(Arc::new(store), vec![p, q]);
    h.handle(UiMsg::Menu(pid(P2)));
    h.pump_view(|v| v.is_none());
    let (who, s) = secret_of(&fake, 1);
    assert_eq!(who, id(P2));
    assert!(is_password(&s));
    h.clock.advance(Duration::from_secs(180));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 1);
    h.shutdown();
}

/// T17b (AC6, concurrency, G4): Cancel while the attempt waits on the Keychain: no Connect.
#[test]
fn cancel_during_gated_attempt_sends_nothing() {
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = Arc::new(TestStore {
        cookie_gate: Some(gate.clone()),
        ..TestStore::with(&p, None)
    });
    let (fake, mut h) = connected_then_drop(store.clone(), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    gate.wait_entered();
    h.pump_view(|v| is_attempting(v, 1));
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_view(|v| v.is_none());
    gate.open();
    let end = Instant::now() + WAIT;
    while store.gets.load(Ordering::SeqCst) == 0 {
        assert!(
            Instant::now() < end,
            "the attempt did not read the password"
        );
        std::thread::yield_now();
    }
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0);
    assert_eq!(h.status(), "Error: openconnect exited");
    h.shutdown();
}

/// T18 (AC7, §13-8, race): an `Exited` after the user's Disconnect click starts nothing.
#[test]
fn exit_after_user_disconnect_does_not_reconnect() {
    let fake = FakeHelper::start(Some(connected(P1)));
    let p = work();
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    h.handle(UiMsg::Menu(pid(P1)));
    fake.wait_for("Disconnect", 1);
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_state();
    h.clock.advance(Duration::from_secs(300));
    h.drain_quiet();
    assert_eq!(h.view, None);
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
}

fn resume(initial: TunnelState, profiles: Vec<Profile>) -> (FakeHelper, Harness, Arc<TestStore>) {
    let fake = FakeHelper::start(Some(initial));
    let store = Arc::new(TestStore::with(&work(), None));
    let h = harness(&fake, profiles, store.clone());
    (fake, h, store)
}

/// T19 (AC8, §13-9, R7 kinds 1–6): the first state on start, per kind.
#[test]
fn resume_on_start_per_kind() {
    // Kind 1.
    let (fake, mut h, _) = resume(exited(P1, net(), W - 300, true), vec![work()]);
    h.pump_view(|v| is_waiting(v, 1));
    assert_eq!(h.status(), "Reconnecting to Work (attempt 1) in 2 s…");
    h.clock.advance(Duration::from_secs(2));
    let (_, s) = secret_of(&fake, 1);
    assert!(is_password(&s));
    h.shutdown();
    // Kind 2: the password at once.
    let (fake, mut h, _) = resume(
        exited(P1, ExitReason::CookieRejected, W - 300, true),
        vec![work()],
    );
    h.pump_state();
    let (_, s) = secret_of(&fake, 1);
    assert!(is_password(&s));
    h.pump_view(|v| is_attempting(v, 1));
    h.shutdown();
    // Kind 3: gives up at once.
    let (fake, mut h, _) = resume(
        exited(P1, ExitReason::AuthFailed, W - 300, true),
        vec![work()],
    );
    h.pump_view(|v| matches!(v, Some(ReconnectView::GaveUp { .. })));
    assert_eq!(
        h.status(),
        "Error: authentication failed — gave up after 0 attempts"
    );
    h.clock.advance(Duration::from_secs(300));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
    // Kinds 4, 5, 6: error only.
    for (name, initial) in [
        ("never connected", exited(P1, net(), W - 300, false)),
        ("15 min old", exited(P1, net(), W - 900, true)),
        ("unknown Profile", exited(UNKNOWN, net(), W - 300, true)),
    ] {
        let (fake, mut h, _) = resume(initial, vec![work()]);
        h.pump_state();
        h.clock.advance(Duration::from_secs(300));
        h.drain_quiet();
        assert_eq!(h.view, None, "{name}");
        assert_eq!(h.status(), "Error: openconnect exited", "{name}");
        assert_eq!(fake.of_kind("Connect").len(), 0, "{name}");
        h.shutdown();
    }
}

/// T19b (F2): a resumed reconnect's printed cookie is stored (the fresh keeper marks nothing).
#[test]
fn resumed_reconnect_stores_new_cookie() {
    let (fake, mut h, store) = resume(exited(P1, net(), W - 300, true), vec![work()]);
    h.pump_view(|v| is_waiting(v, 1));
    h.clock.advance(Duration::from_secs(2));
    secret_of(&fake, 1);
    publish(&fake, connecting(P1));
    fake.publish(&Reply::CookieIssued {
        profile_id: id(P1),
        cookie: cookie(CK2),
    });
    publish(&fake, connected(P1));
    h.pump_view(|v| v.is_none());
    let end = Instant::now() + WAIT;
    while store.inner.get_cookie(id(P1)).is_err() {
        assert!(Instant::now() < end, "the cookie was not stored");
        std::thread::yield_now();
    }
    assert_eq!(store.inner.get_cookie(id(P1)).unwrap().expose_secret(), CK2);
    h.shutdown();
}

/// T20 (§13-12): a stalled attempt doesn't block the controller.
#[test]
fn stalled_attempt_does_not_block_controller() {
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = Arc::new(TestStore {
        cookie_gate: Some(gate.clone()),
        ..TestStore::with(&p, None)
    });
    let (_fake, mut h) = connected_then_drop(store, vec![p]);
    h.clock.advance(Duration::from_secs(2));
    gate.wait_entered();
    let started = Instant::now();
    h.handle(UiMsg::Menu("view_logs".to_owned()));
    h.handle(UiMsg::Tick);
    let _ = h.status();
    h.pump_view(|v| is_attempting(v, 1));
    assert!(started.elapsed() < Duration::from_secs(1));
    gate.open();
    h.shutdown();
}

/// A Settings job's result carrying `list` (task 011 merge).
fn settings_done(list: Vec<Profile>) -> UiMsg {
    UiMsg::SettingsDone(Box::new(JobResult {
        list,
        read_only: None,
        outcome: Outcome::Loaded,
    }))
}

/// The first `Connect` frame's Profile.
fn connect_profile(fake: &FakeHelper) -> Profile {
    let frames = fake.wait_for("Connect", 1);
    let raw = &frames.iter().find(|f| f.kind == "Connect").unwrap().raw;
    match decode_request(raw).unwrap() {
        Request::Connect { profile, .. } => profile.profile().clone(),
        other => panic!("not a Connect: {other:?}"),
    }
}

/// Advances the clock 10 minutes in steps, feeding what arrives.
fn ten_minutes(h: &mut Harness) {
    for d in [2u64, 4, 8, 16, 32, 60, 60, 60, 60, 60, 60, 60, 60] {
        h.clock.advance(Duration::from_secs(d));
        h.drain_quiet();
    }
}

/// Asserts the policy ended without a give-up: no view, no `Reconnecting` or give-up text.
fn assert_ended(h: &Harness, name: &str) {
    assert_eq!(h.view, None, "{name}");
    let status = h.status();
    assert!(!status.starts_with("Reconnecting"), "{name}: {status}");
    assert!(!status.contains("gave up"), "{name}: {status}");
}

/// T20m (merge with task 011; r3 F1): a Settings job's list reaches the driver. While waiting,
/// an edited Profile is connected as saved, a renamed one shows its new name, and deleting
/// another Profile changes nothing. Deleting the reconnecting Profile (while waiting, or while
/// its attempt runs) ends the policy: no view, no give-up text, no further `Connect` in
/// 10 minutes. Deleting it after the give-up keeps the give-up error and sends nothing.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per Settings change")]
fn settings_change_reaches_the_driver() {
    // Server edited while waiting.
    let p = work();
    let edited = profile(P1, "Work", "u", "vpn2.example.com");
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p.clone()]);
    assert_eq!(
        h.handle(settings_done(vec![edited.clone()])),
        Control::Continue
    );
    h.clock.advance(Duration::from_secs(2));
    let sent = connect_profile(&fake);
    assert_eq!(sent, edited);
    assert_ne!(sent, p);
    h.shutdown();

    // Renamed while waiting.
    let p = work();
    let (_fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p.clone()]);
    h.handle(settings_done(vec![profile(
        P1,
        "Renamed",
        "u",
        "vpn.example.com",
    )]));
    assert_eq!(h.status(), "Reconnecting to Renamed (attempt 1) in 2 s…");
    h.shutdown();

    // Another Profile deleted while waiting.
    let p = work();
    let (fake, mut h) =
        connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p.clone(), home()]);
    h.handle(settings_done(vec![p.clone()]));
    h.drain_quiet();
    assert!(is_waiting(h.view, 1), "{:?}", h.view);
    h.clock.advance(Duration::from_secs(2));
    assert_eq!(connect_profile(&fake), p);
    h.shutdown();

    // The reconnecting Profile deleted while waiting.
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    assert_eq!(h.handle(settings_done(Vec::new())), Control::Continue);
    h.pump_view(|v| v.is_none());
    assert_ended(&h, "deleted while waiting");
    ten_minutes(&mut h);
    assert_ended(&h, "deleted while waiting");
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();

    // The reconnecting Profile deleted while its attempt runs.
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    h.handle(settings_done(Vec::new()));
    h.pump_view(|v| v.is_none());
    assert_ended(&h, "deleted while attempting");
    ten_minutes(&mut h);
    assert_ended(&h, "deleted while attempting");
    assert_eq!(fake.of_kind("Connect").len(), 1);
    h.shutdown();

    // Deleted after the give-up.
    let p = work();
    let fake = FakeHelper::start(Some(exited(P1, ExitReason::AuthFailed, W - 300, true)));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_view(|v| matches!(v, Some(ReconnectView::GaveUp { .. })));
    h.handle(settings_done(Vec::new()));
    ten_minutes(&mut h);
    assert!(
        matches!(h.view, Some(ReconnectView::GaveUp { .. })),
        "{:?}",
        h.view
    );
    assert!(h.status().contains("gave up"), "{}", h.status());
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
}

/// T21 (AC6 Quit): Quit while waiting exits; nothing is sent afterwards.
#[test]
fn quit_while_waiting_sends_no_attempt() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    assert_eq!(h.handle(UiMsg::Menu("quit".to_owned())), Control::Exit(0));
    h.shutdown();
    h.clock.advance(Duration::from_secs(300));
    std::thread::sleep(QUIET);
    assert_eq!(fake.of_kind("Connect").len(), 0);
}

/// T22 (AC10, §13-11): no secret or personal data in the logs of a reconnect run; the
/// attempt lines carry the attempt number and auth kind.
#[test]
fn reconnect_logs_carry_no_secret_or_personal_data() {
    let logs = ocui_test_support::capture_logs();
    let p = profile(P1, "PlantedName", "planteduser", "planted-host.example");
    let store = Arc::new(TestStore::with(&p, Some(CK1)));
    let (fake, mut h) = connected_then_drop(store, vec![p]);
    h.clock.advance(Duration::from_secs(2));
    secret_of(&fake, 1);
    h.pump_view(|v| is_attempting(v, 1));
    publish(&fake, connecting(P1));
    let at = h.clock.wall();
    publish(&fake, exited(P1, ExitReason::CookieRejected, at, false));
    h.pump_exited();
    secret_of(&fake, 2);
    publish(&fake, connected(P1));
    h.pump_view(|v| v.is_none());
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("reconnect_transition"), "{text}");
    let auth_lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("reconnect_attempt_auth"))
        .collect();
    assert_eq!(auth_lines.len(), 2, "{text}");
    assert!(auth_lines[0].contains("auth=\"cookie\"") || auth_lines[0].contains("auth=cookie"));
    assert!(auth_lines[1].contains("auth=\"password\"") || auth_lines[1].contains("auth=password"));
    for line in &auth_lines {
        assert!(line.contains("attempt=1"), "{line}");
    }
    for planted in [PW, CK1, "planteduser", "planted-host", "PlantedName"] {
        assert!(!text.contains(planted), "{planted} in {text}");
    }
}

/// T23 (§8 Helper unreachable): a closed connection counts as a failed attempt.
#[test]
fn unreachable_helper_counts_as_failure() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    fake.script(Script::Close);
    h.clock.advance(Duration::from_secs(2));
    h.pump_view(|v| is_waiting(v, 2));
    assert_eq!(h.status(), "Reconnecting to Work (attempt 2) in 4 s…");
    h.shutdown();
}

/// T24 (§8 `AlreadyConnected`): the reply resets the policy; the stream's state shows.
#[test]
fn already_connected_resets_policy() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    fake.script(Script::Reply(Reply::Refused {
        error: TunnelError::AlreadyConnected,
    }));
    h.clock.advance(Duration::from_secs(2));
    h.pump_view(|v| is_attempting(v, 1));
    h.pump_view(|v| v.is_none());
    publish(&fake, connected(P2));
    h.pump_state();
    assert_eq!(h.status(), "Connected (unknown Profile)");
    h.shutdown();
}

/// How run 1 of a restart row ends (the review's sibling table).
#[derive(Clone, Copy, Debug)]
enum End {
    CancelWaiting,
    CancelAttemptingUnsent,
    QuitWaiting,
    DisconnectRace,
}

/// Run 1: `Work` connected, then its drop at `W` (after a Disconnect click for the race row),
/// then the row's ending; the Agent quits. No `Connect` is sent in run 1.
fn run_one(end: End, dir: &Path) {
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = Arc::new(TestStore {
        cookie_gate: matches!(end, End::CancelAttemptingUnsent).then(|| gate.clone()),
        ..TestStore::with(&p, None)
    });
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness_with(&fake, vec![p], store.clone(), Some(dir.to_owned()), W);
    h.pump_state();
    if matches!(end, End::DisconnectRace) {
        h.handle(UiMsg::Menu(pid(P1)));
        fake.wait_for("Disconnect", 1);
        publish(&fake, exited(P1, net(), W, true));
        h.pump_exited();
    } else {
        publish(&fake, exited(P1, net(), W, true));
        h.pump_view(|v| is_waiting(v, 1));
    }
    match end {
        End::CancelWaiting => {
            h.handle(UiMsg::Menu(pid(P1)));
            h.pump_view(|v| v.is_none());
        }
        End::CancelAttemptingUnsent => {
            h.clock.advance(Duration::from_secs(2));
            gate.wait_entered();
            h.pump_view(|v| is_attempting(v, 1));
            h.handle(UiMsg::Menu(pid(P1)));
            h.pump_view(|v| v.is_none());
            gate.open();
            let end = Instant::now() + WAIT;
            while store.gets.load(Ordering::SeqCst) == 0 {
                assert!(
                    Instant::now() < end,
                    "the attempt did not read the password"
                );
                std::thread::yield_now();
            }
        }
        End::QuitWaiting => {
            assert_eq!(h.handle(UiMsg::Menu("quit".to_owned())), Control::Exit(0));
        }
        End::DisconnectRace => {}
    }
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0, "{end:?}");
    h.shutdown();
}

/// Run 2: a fresh controller with the marker in `dir` (or none), the Helper's state the drop
/// `initial`, the wall clock at `wall0`. Returns whether the policy resumed (one `Connect`
/// after 2 s) or showed the error only (no `Connect` after 5 min).
fn run_two(dir: Option<PathBuf>, initial: TunnelState, wall0: u64) -> bool {
    let p = work();
    let fake = FakeHelper::start(Some(initial));
    let mut h = harness_with(
        &fake,
        vec![p.clone()],
        Arc::new(TestStore::with(&p, None)),
        dir,
        wall0,
    );
    h.pump_state();
    h.drain_quiet();
    let resumed = if is_waiting(h.view, 1) {
        assert_eq!(h.status(), "Reconnecting to Work (attempt 1) in 2 s…");
        h.clock.advance(Duration::from_secs(2));
        let (who, _) = secret_of(&fake, 1);
        assert_eq!(who, id(P1));
        true
    } else {
        h.clock.advance(Duration::from_secs(300));
        h.drain_quiet();
        assert_eq!(h.view, None);
        assert_eq!(h.status(), "Error: openconnect exited");
        assert_eq!(fake.of_kind("Connect").len(), 0);
        false
    };
    h.shutdown();
    resumed
}

/// T34 (F1, AC6, G1): the review's sibling table through the controller, the driver and the
/// marker file. A `Cancel reconnect` while waiting, or while the attempt is still reading the
/// Keychain, holds across an Agent restart within 10 minutes; Quit while waiting (§4c) and a
/// Disconnect that raced the drop (Known limit 9) leave no marker and resume.
#[test]
fn restart_after_user_stop_table() {
    for (end, after, resumes) in [
        (End::CancelWaiting, 60, false),
        (End::CancelAttemptingUnsent, 120, false),
        (End::QuitWaiting, 60, true),
        (End::DisconnectRace, 60, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        run_one(end, dir.path());
        let written = marker_file::load(dir.path()).unwrap();
        if resumes {
            assert_eq!(written, None, "{end:?}");
        } else {
            assert_eq!(written, Some(CancelledDrop::new(id(P1), W)), "{end:?}");
        }
        let got = run_two(
            Some(dir.path().to_owned()),
            exited(P1, net(), W, true),
            W + after,
        );
        assert_eq!(got, resumes, "{end:?}");
    }
}

/// T35 (F1, marker read cases): the marker file as run 2 finds it. A marker for this drop
/// blocks the resume; no directory, no file, a marker of another drop, a malformed, oversize or
/// other-version file, a symlink, a directory and a FIFO (r2 F1: the open doesn't block) at
/// the path are read as no marker and the policy resumes (the driver keeps running).
#[test]
fn marker_read_cases_on_start() {
    #[derive(Debug)]
    enum Plant<'a> {
        NoDir,
        Missing,
        File(&'a str),
        Symlink,
        Directory,
        Fifo,
    }
    let this = marker::encode(CancelledDrop::new(id(P1), W));
    let other = marker::encode(CancelledDrop::new(id(P1), W - 1));
    let other_profile = marker::encode(CancelledDrop::new(id(P2), W));
    let big = "x".repeat(2048);
    let v2 = format!("schema_version = 2\nprofile_id = \"{P1}\"\nat = {W}\n");
    for (name, plant, resumes) in [
        ("this drop", Plant::File(&this), false),
        ("no dir", Plant::NoDir, true),
        ("no file", Plant::Missing, true),
        ("other drop", Plant::File(&other), true),
        ("other Profile", Plant::File(&other_profile), true),
        ("malformed", Plant::File("profile_id = 1 = 2"), true),
        ("oversize", Plant::File(&big), true),
        ("version 2", Plant::File(&v2), true),
        ("symlink", Plant::Symlink, true),
        ("directory", Plant::Directory, true),
        ("fifo", Plant::Fifo, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MARKER_FILE_NAME);
        match &plant {
            Plant::NoDir | Plant::Missing => {}
            Plant::File(text) => std::fs::write(&path, text).unwrap(),
            Plant::Symlink => {
                let real = dir.path().join("real.toml");
                std::fs::write(&real, &this).unwrap();
                std::os::unix::fs::symlink(&real, &path).unwrap();
            }
            Plant::Directory => std::fs::create_dir(&path).unwrap(),
            Plant::Fifo => {
                nix::unistd::mkfifo(&path, nix::sys::stat::Mode::from_bits_truncate(0o600))
                    .unwrap();
            }
        }
        let marker_dir = (!matches!(plant, Plant::NoDir)).then(|| dir.path().to_owned());
        let got = run_two(marker_dir, exited(P1, net(), W, true), W + 60);
        assert_eq!(got, resumes, "{name}");
    }
}

/// T36 (F1, write failure): a marker that can't be written (its directory is missing) is
/// logged; the Cancel still holds for this run.
#[test]
fn marker_write_failure_keeps_cancel_for_this_run() {
    let logs = ocui_test_support::capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing");
    let p = work();
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness_with(
        &fake,
        vec![p.clone()],
        Arc::new(TestStore::with(&p, None)),
        Some(missing.clone()),
        W,
    );
    h.pump_state();
    publish(&fake, exited(P1, net(), W, true));
    h.pump_view(|v| is_waiting(v, 1));
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_view(|v| v.is_none());
    h.clock.advance(Duration::from_secs(180));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
    assert!(!missing.exists());
    let text = logs.text();
    let line = text
        .lines()
        .find(|l| l.contains("reconnect_marker_save_failed"))
        .unwrap_or_else(|| panic!("no save_failed line in {text}"));
    assert!(line.contains("NotFound"), "{line}");
    assert!(!line.contains(P1), "{line}");
}

/// `Work` without a stored Server fingerprint (task 013).
fn work_pinless() -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(P1), fields)
}

/// Task 013 T50 (R6, §6): a reconnect of a Profile with no stored pin sends no `Connect`, reads
/// no secret and gives up with `NoFingerprint`.
#[test]
fn reconnect_without_pin_gives_up() {
    let p = work_pinless();
    let store = Arc::new(TestStore::with(&p, None));
    let (fake, mut h) = connected_then_drop(store.clone(), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    h.pump_view(|v| matches!(v, Some(ReconnectView::GaveUp { .. })));
    assert_eq!(
        h.status(),
        "Error: no server fingerprint stored — gave up after 1 attempt"
    );
    h.clock.advance(Duration::from_secs(600));
    h.drain_quiet();
    assert!(fake.of_kind("Connect").is_empty());
    assert_eq!(store.gets.load(Ordering::SeqCst), 0, "no Keychain read");
    h.shutdown();
}

/// Task 013 T64 (F3): an attempt refused with `Busy` (a probe holds the slot) is a counted
/// failure: the policy waits for attempt 2.
#[test]
fn attempt_refused_busy_counts_and_retries() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    fake.script(Script::Reply(Reply::Refused {
        error: ocui_core::ipc::TunnelError::Busy,
    }));
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_waiting(v, 2));
    h.shutdown();
}
