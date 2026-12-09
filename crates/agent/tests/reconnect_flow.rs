//! Task 010 T15–T24, T19b, T34–T36: the Reconnect policy through the controller, its driver and a fake
//! Helper, with injected time (a fake clock the test advances) and a fixed jitter factor.
//! Task 014 (end of the file): sleep, wake and network events through a fake `SystemMonitor`.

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
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/launcher.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with the other flows, which use less of it"
)]
mod launcher;
#[path = "support/notifier.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with menu_flow, which uses the rest"
)]
mod notifier;
#[path = "support/wifi.rs"]
#[allow(dead_code, reason = "the support module is shared with trusted_flow")]
mod wifi;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::marker_file;
use agent::runtime::reconnect::Clock;
use agent::runtime::system::{MonitorError, MonitorGuard, SystemEvent, SystemMonitor, SystemSink};
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop};
use fake_helper::{FakeHelper, Script};
use ocui_core::credentials::{
    CredentialError, CredentialStore, MemoryCredentialStore, Password, SessionCookie,
};
use ocui_core::ipc::{
    ExitKind, ExitReason, Reply, Request, Secret, TunnelError, TunnelState, decode_request,
};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput, Username};
use ocui_core::reconnect::marker::{self, MARKER_FILE_NAME};
use ocui_core::reconnect::{CancelledDrop, Factor, RandomSource, ReconnectView};
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::settings_model::{JobResult, Outcome};
use ocui_core::ui_model::{IconKind, MenuId, QuitChoice};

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
    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        self.inner.delete_all_items()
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
    fn get_totp(&self, i: ProfileId) -> Result<ocui_core::totp::TotpSecret, CredentialError> {
        self.inner.get_totp(i)
    }
    fn set_totp(
        &self,
        i: ProfileId,
        t: &ocui_core::totp::TotpSecret,
    ) -> Result<(), CredentialError> {
        self.inner.set_totp(i, t)
    }
    fn delete_totp(&self, i: ProfileId) -> Result<(), CredentialError> {
        self.inner.delete_totp(i)
    }
    fn has_totp(&self, i: ProfileId) -> Result<bool, CredentialError> {
        self.inner.has_totp(i)
    }
}

struct NoDesktop;

impl Desktop for NoDesktop {
    fn app_in_front(&self) -> bool {
        true
    }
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
    notifier: notifier::RecordingNotifier,
    launcher: Arc<launcher::FakeLauncher>,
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
    fn location(&self) -> ocui_core::login_item::AppLocation {
        ocui_core::login_item::AppLocation::NotBundled
    }
}

fn harness_with(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    marker_dir: Option<PathBuf>,
    wall0: u64,
) -> Harness {
    harness_full(
        fake,
        profiles,
        store,
        marker_dir,
        wall0,
        Vec::new(),
        Duration::from_secs(10),
    )
}

fn harness_full(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    marker_dir: Option<PathBuf>,
    wall0: u64,
    monitors: Vec<Box<dyn SystemMonitor>>,
    suspend_wait: Duration,
) -> Harness {
    harness_launcher(
        fake,
        profiles,
        store,
        marker_dir,
        wall0,
        monitors,
        suspend_wait,
        launcher::FakeLauncher::new(),
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "the harness's inputs, each a test knob"
)]
fn harness_launcher(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    marker_dir: Option<PathBuf>,
    wall0: u64,
    monitors: Vec<Box<dyn SystemMonitor>>,
    suspend_wait: Duration,
    launcher: Arc<launcher::FakeLauncher>,
) -> Harness {
    harness_custom(
        fake,
        profiles,
        store,
        marker_dir,
        wall0,
        monitors,
        suspend_wait,
        launcher,
        agent::runtime::history_worker::HistoryDeps::none(),
        Box::new(NoDesktop),
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "the harness's inputs, each a test knob"
)]
fn harness_custom(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    marker_dir: Option<PathBuf>,
    wall0: u64,
    monitors: Vec<Box<dyn SystemMonitor>>,
    suspend_wait: Duration,
    launcher: Arc<launcher::FakeLauncher>,
    history: agent::runtime::history_worker::HistoryDeps,
    desktop: Box<dyn Desktop>,
) -> Harness {
    let (tx, rx) = mpsc::channel();
    let clock = FakeClock::new(wall0);
    let notifier = notifier::RecordingNotifier::new(notifier::Mode::Grant);
    let helper = HelperEndpoint::socket(fake.path().to_str().unwrap().parse().unwrap());
    let ctl = Controller::new(ControllerDeps {
        helper,
        profiles,
        profiles_unreadable: false,
        store,
        profile_repo: Box::new(agent::runtime::settings_worker::UnavailableRepo),
        app_settings: ocui_core::settings_model::AppSnapshot::of(
            ocui_core::settings::AppSettings::default(),
            None,
        ),
        settings_repo: Box::new(agent::runtime::settings_worker::UnavailableSettingsRepo(
            std::io::ErrorKind::NotFound,
        )),
        desktop,
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: clock.now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: clock.clone(),
        random: Box::new(One),
        marker_dir,
        monitors,
        suspend_wait,
        login_item: Arc::new(NoLoginItem),
        notifier: notifier.boxed(),
        totp_clock: std::sync::Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher.clone(),
        sso_deadline: std::time::Duration::from_secs(300),
        wifi: wifi::none(),
        wifi_timeout: std::time::Duration::from_secs(2),
        location: wifi::no_location(),
        history,
        hotkeys: hotkeys::FakeHotkeys::new().boxed(),
        helper_setup: None,
    })
    .unwrap();
    Harness {
        ctl: Some(ctl),
        rx,
        clock,
        view: None,
        notifier,
        launcher,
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

    /// Feeds worker messages until the fake notifier holds `n` posts (task 015).
    fn pump_posts(&mut self, n: usize) {
        while self.notifier.posts().len() < n {
            let msg = self
                .rx
                .recv_timeout(WAIT)
                .expect("no worker message within 10 s");
            self.handle(msg);
        }
    }

    /// The titles posted so far (task 015).
    fn titles(&self) -> Vec<String> {
        self.notifier.titles()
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
    assert_eq!(h.status(), "Disconnected");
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
    assert_eq!(h.status(), "Disconnected");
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
// ---- Task 014: sleep, wake and network events (`014-log-plan.md`, Test Table A rows) ----

/// A monitor the test drives: it keeps the sink it was started with.
#[derive(Clone, Default)]
struct FakeMonitor(Arc<Mutex<Option<SystemSink>>>);

struct FakeGuard;

impl MonitorGuard for FakeGuard {}

impl SystemMonitor for FakeMonitor {
    fn start(&self, sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError> {
        *self.0.lock().unwrap() = Some(sink);
        Ok(Box::new(FakeGuard))
    }
    fn name(&self) -> &'static str {
        "fake"
    }
}

impl FakeMonitor {
    /// Sends `event` the way an OS callback does (returns at once).
    fn emit(&self, event: SystemEvent) {
        assert!(self.0.lock().unwrap().as_ref().unwrap().send(event));
    }
}

fn path(name: &str, router: &str) -> SystemEvent {
    SystemEvent::Path(ocui_core::netwatch::PathSample::from_globals(
        Some((name, Some(router))),
        None,
    ))
}

fn no_path() -> SystemEvent {
    SystemEvent::Path(ocui_core::netwatch::PathSample::NoPrimary)
}

fn suspended(i: &str, at: u64) -> TunnelState {
    TunnelState::Suspended {
        profile_id: id(i),
        at,
    }
}

/// A harness with a fake monitor, started with `initial` as the Helper's state.
fn sys_harness(
    initial: TunnelState,
    store: Arc<dyn CredentialStore>,
    suspend_wait: Duration,
) -> (FakeHelper, Harness, FakeMonitor) {
    sys_harness_with(initial, vec![work()], store, suspend_wait)
}

/// [`sys_harness`] over `profiles`.
fn sys_harness_with(
    initial: TunnelState,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    suspend_wait: Duration,
) -> (FakeHelper, Harness, FakeMonitor) {
    let fake = FakeHelper::start(Some(initial));
    let monitor = FakeMonitor::default();
    let mut h = harness_full(
        &fake,
        profiles,
        store,
        None,
        W,
        vec![Box::new(monitor.clone())],
        suspend_wait,
    );
    h.pump_state();
    (fake, h, monitor)
}

/// Waits until the driver has logged `what` `n` times (the driver's log lines reach the test's
/// capture: it runs with the subscriber of the thread that built the controller). This orders a
/// clock move after the driver took the sample it must time.
fn wait_logged(logs: &ocui_test_support::Captured, what: &str, n: usize) {
    let end = Instant::now() + WAIT;
    while logs.text().matches(what).count() < n {
        assert!(Instant::now() < end, "no {n} {what}: {}", logs.text());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until the driver has taken every queued message (a `Reconnect` view arrives for the
/// next view change only, so this uses a round trip through `Profiles`: none here).
fn settle(h: &mut Harness) {
    h.drain_quiet();
}

/// §13 / AC1: will-sleep with a Tunnel connected → one `Suspend`, raw `{"type":"Suspend"}`; and
/// with the Tunnel idle → nothing.
#[test]
fn will_sleep_with_connected_tunnel_sends_suspend() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    let frames = fake.wait_for("Suspend", 1);
    assert_eq!(&frames[0].raw[..], br#"{"type":"Suspend"}"#);
    h.pump_view(|v| matches!(v, Some(ReconnectView::Suspended { .. })));
    assert_eq!(h.status(), "Paused for sleep — Work");
    assert_eq!(h.icon(), IconKind::Disconnected);
    h.shutdown();

    let (fake, mut h, monitor) = sys_harness(
        TunnelState::Idle {},
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    settle(&mut h);
    assert_eq!(fake.of_kind("Suspend").len(), 0);
    h.shutdown();
}

/// Task 043 T25 (flow): the controller starts its monitors with the UI tap, so a sleep and a
/// wake reach the main thread as `UiMsg::Power` (the popover closes on them) while the driver
/// still takes the sleep (one `Suspend` with a Tunnel connected).
#[test]
fn sleep_and_wake_reach_the_ui_sink() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    h.pump_until(|m| *m == UiMsg::Power(agent::runtime::PowerEvent::WillSleep));
    fake.wait_for("Suspend", 1);
    monitor.emit(SystemEvent::DidWake);
    h.pump_until(|m| *m == UiMsg::Power(agent::runtime::PowerEvent::DidWake));
    h.shutdown();
}

/// AC2 / Guard 2: after a `Suspend` and the `Suspended` state the cookie is still stored; a user
/// Disconnect (menu) deletes it.
#[test]
fn suspend_keeps_cookie_user_disconnect_deletes_it() {
    let p = work();
    let store = Arc::new(TestStore::with(&p, Some(CK1)));
    let (fake, mut h, monitor) = sys_harness(connected(P1), store.clone(), Duration::from_secs(10));
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, suspended(P1, W));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    settle(&mut h);
    assert_eq!(store.get_cookie(id(P1)).unwrap().expose_secret(), CK1);
    // The user connects again (manually), then disconnects: the cookie is deleted.
    publish(&fake, connected(P1));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    h.handle(UiMsg::Menu(pid(P1)));
    fake.wait_for("Disconnect", 1);
    let _ = h.ctl.take().unwrap().shutdown();
    assert_eq!(store.get_cookie(id(P1)), Err(CredentialError::NotFound));
}

/// AC3 / §13: did-wake with `Suspended` → a `Connect` at once (the clock never moves) with the
/// stored cookie.
#[test]
fn did_wake_while_suspended_connects_at_once_with_the_cookie() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, Some(CK1))),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, suspended(P1, W));
    h.pump_view(|v| matches!(v, Some(ReconnectView::Suspended { .. })));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    monitor.emit(SystemEvent::DidWake);
    let (who, secret) = secret_of(&fake, 1);
    assert_eq!(who, id(P1));
    assert!(is_cookie(&secret, CK1), "{secret:?}");
    h.pump_view(|v| is_attempting(v, 1));
    h.shutdown();
}

/// T-F1e: a short sleep: wake while the Helper still suspends (`Disconnecting`) sends no
/// `Connect`; the late `Suspended` sends exactly one, with the cookie.
#[test]
fn short_sleep_wake_before_suspend_finishes_resumes() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, Some(CK1))),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Disconnecting {})));
    monitor.emit(SystemEvent::DidWake);
    h.pump_view(|v| is_attempting(v, 1));
    settle(&mut h);
    assert_eq!(fake.of_kind("Connect").len(), 0);
    publish(&fake, suspended(P1, W));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    let (_, secret) = secret_of(&fake, 1);
    assert!(is_cookie(&secret, CK1), "{secret:?}");
    settle(&mut h);
    assert_eq!(fake.of_kind("Connect").len(), 1);
    h.shutdown();
}

/// T-G1e: `Cancel reconnect` during a held suspend: the late `Suspended` sends no `Connect`.
#[test]
fn cancel_reconnect_during_held_suspend_sends_no_connect() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, Some(CK1))),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Disconnecting {})));
    monitor.emit(SystemEvent::DidWake);
    h.pump_view(|v| is_attempting(v, 1));
    assert_eq!(h.status(), "Reconnecting to Work (attempt 1)…");
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_view(|v| v.is_none());
    publish(&fake, suspended(P1, W));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    settle(&mut h);
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
}

/// §8 sleep during Connecting → `Suspend`; wake → attempt 1.
#[test]
fn sleep_during_connecting_then_wake_attempts_1() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connecting(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, suspended(P1, W));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    monitor.emit(SystemEvent::DidWake);
    let (_, secret) = secret_of(&fake, 1);
    assert!(is_password(&secret), "{secret:?}");
    h.pump_view(|v| is_attempting(v, 1));
    h.shutdown();
}

/// §13 UI thread: the will-sleep handler returns while the `Suspend` reply is held, the main
/// thread keeps handling messages, and the driver takes `DidWake` meanwhile.
#[test]
fn will_sleep_returns_while_the_suspend_reply_is_held() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, Some(CK1))),
        Duration::from_secs(10),
    );
    fake.hold_replies();
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    // The main thread goes on while the reply is held.
    assert_eq!(h.handle(UiMsg::Tick), Control::Continue);
    // The Helper restarted during sleep: `Idle`; the driver is not blocked by the held reply.
    publish(&fake, TunnelState::Idle {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Idle {})));
    monitor.emit(SystemEvent::DidWake);
    fake.wait_for("Connect", 1);
    fake.release_replies();
    h.shutdown();
}

/// §8: the `Suspend` reply doesn't come within the wait → a warning; wake still resumes.
#[test]
fn suspend_reply_timeout_logs_a_warning_and_wake_still_resumes() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, Some(CK1))),
        Duration::from_millis(200),
    );
    fake.hold_replies();
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    let end = Instant::now() + WAIT;
    while !logs.text().contains("suspend_reply_timeout") {
        assert!(Instant::now() < end, "{}", logs.text());
        std::thread::sleep(Duration::from_millis(10));
    }
    monitor.emit(SystemEvent::DidWake);
    fake.wait_for("Connect", 1);
    fake.release_replies();
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("WARN"), "{text}");
    for planted in [CK1, PW, "10.0.0.1"] {
        assert!(!text.contains(planted), "{planted} in {text}");
    }
}

/// AC4 / §8 / §13: a debounced change while `Connected` → one `Kick`; two changes within 2 s →
/// one; a third after the window → a second `Kick`.
#[test]
fn network_change_while_connected_sends_one_kick() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(path("en0", "192.168.1.1"));
    monitor.emit(path("en1", "192.168.2.1"));
    wait_logged(&logs, "network_sample", 2);
    h.clock.advance(Duration::from_millis(1999));
    monitor.emit(path("en0", "192.168.3.1"));
    wait_logged(&logs, "network_sample", 3);
    settle(&mut h);
    assert_eq!(fake.of_kind("Kick").len(), 0);
    h.clock.advance(Duration::from_millis(1));
    let frames = fake.wait_for("Kick", 1);
    assert_eq!(&frames[0].raw[..], br#"{"type":"Kick"}"#);
    settle(&mut h);
    assert_eq!(fake.of_kind("Kick").len(), 1);
    monitor.emit(path("en1", "192.168.4.1"));
    wait_logged(&logs, "network_sample", 4);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Kick", 2);
    h.shutdown();
}

/// G3 / T-F2d: tunnel or virtual interfaces as primary send no `Kick`; nor does a change with
/// the Tunnel not connected.
#[test]
fn tunnel_interface_change_sends_no_kick() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(path("en0", "192.168.1.1"));
    monitor.emit(path("utun4", "10.0.0.1"));
    monitor.emit(path("tap0", "10.0.0.1"));
    wait_logged(&logs, "network_sample", 3);
    h.clock.advance(Duration::from_secs(3));
    settle(&mut h);
    assert_eq!(fake.of_kind("Kick").len(), 0);
    h.shutdown();

    let (fake, mut h, monitor) = sys_harness(
        connecting(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(path("en0", "192.168.1.1"));
    monitor.emit(path("en1", "192.168.1.1"));
    wait_logged(&logs, "network_sample", 5);
    h.clock.advance(Duration::from_secs(3));
    wait_logged(&logs, "kind=\"changed\"", 1);
    settle(&mut h);
    assert_eq!(fake.of_kind("Kick").len(), 0);
    h.shutdown();
}

/// AC5: a network change while `Waiting` → the attempt at once.
#[test]
fn network_change_while_waiting_attempts_now() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let fake = FakeHelper::start(Some(connected(P1)));
    let monitor = FakeMonitor::default();
    let mut h = harness_full(
        &fake,
        vec![p.clone()],
        Arc::new(TestStore::with(&p, None)),
        None,
        W,
        vec![Box::new(monitor.clone())],
        Duration::from_secs(10),
    );
    h.pump_state();
    monitor.emit(path("en0", "192.168.1.1"));
    monitor.emit(path("en1", "192.168.9.1"));
    wait_logged(&logs, "network_sample", 2);
    // The window opened at t0 and closes at t0 + 2 s; the drop at t0 + 1 s waits until t0 + 3 s.
    h.clock.advance(Duration::from_secs(1));
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_view(|v| is_waiting(v, 1));
    h.clock.advance(Duration::from_secs(1));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    assert_eq!(fake.of_kind("Kick").len(), 0);
    h.shutdown();
}

/// AC6 through the Agent: started offline (first sample: no primary), a drop waits for the
/// network: no `Connect` until a physical primary is seen for the window, 12 min later; no
/// give-up.
#[test]
fn agent_started_offline_waits_for_network() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(no_path());
    wait_logged(&logs, "network_sample", 1);
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_view(|v| matches!(v, Some(ReconnectView::Offline { attempt: 1, .. })));
    assert_eq!(h.status(), "Waiting for network — Work");
    h.clock.advance(Duration::from_mins(12));
    settle(&mut h);
    assert_eq!(fake.of_kind("Connect").len(), 0);
    monitor.emit(path("en0", "192.168.1.1"));
    wait_logged(&logs, "network_sample", 2);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    h.shutdown();
}

/// Logs of the sleep and network paths carry kinds only.
#[test]
fn sleep_and_network_logs_carry_kinds_only() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, Some(CK1))),
        Duration::from_secs(10),
    );
    monitor.emit(path("en0", "192.168.77.1"));
    monitor.emit(path("en7", "192.168.88.1"));
    wait_logged(&logs, "network_sample", 2);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Kick", 1);
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    let end = Instant::now() + WAIT;
    while !(logs.text().contains("suspend_done") && logs.text().contains("kick_done")) {
        assert!(Instant::now() < end, "{}", logs.text());
        std::thread::sleep(Duration::from_millis(10));
    }
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("network_event"), "{text}");
    for planted in ["en0", "en7", "192.168.77.1", "192.168.88.1", CK1, PW] {
        assert!(!text.contains(planted), "{planted} in {text}");
    }
}

/// Task 013 × 014 (merge with 014): the wake's resume goes through `PinnedProfile` and
/// `connect_frame`. A suspended Profile with a stored pin resumes with one `Connect` carrying
/// the pin, announced (`ConnectBuilt`) for its server before the frame; one with no stored pin
/// sends no `Connect`, reads no secret and gives up with `NoFingerprint`.
#[test]
fn wake_resume_needs_a_stored_pin() {
    for pinned in [true, false] {
        let p = if pinned { work() } else { work_pinless() };
        let store = Arc::new(TestStore::with(&p, Some(CK1)));
        let (fake, mut h, monitor) = sys_harness_with(
            connected(P1),
            vec![p.clone()],
            store.clone(),
            Duration::from_secs(10),
        );
        monitor.emit(SystemEvent::WillSleep);
        fake.wait_for("Suspend", 1);
        publish(&fake, TunnelState::Disconnecting {});
        publish(&fake, suspended(P1, W));
        h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
        monitor.emit(SystemEvent::DidWake);
        if pinned {
            h.pump_until(|m| {
                matches!(m, UiMsg::ConnectBuilt { profile_id, server }
                    if *profile_id == id(P1) && server == p.fields().server_url())
            });
            let frames = fake.wait_for("Connect", 1);
            match decode_request(&frames[0].raw).unwrap() {
                Request::Connect { profile, .. } => assert_eq!(
                    profile.profile().fields().server_fingerprint(),
                    p.fields().server_fingerprint()
                ),
                other => panic!("{other:?}"),
            }
        } else {
            h.pump_view(|v| matches!(v, Some(ReconnectView::GaveUp { .. })));
            assert_eq!(
                h.status(),
                "Error: no server fingerprint stored — gave up after 1 attempt"
            );
            h.drain_quiet();
            assert!(fake.of_kind("Connect").is_empty());
            assert_eq!(store.gets.load(Ordering::SeqCst), 0, "no Keychain read");
        }
        h.shutdown();
    }
}

// ---- Task 015: notifications through the driver (`015-log-plan.md`). ----

const LOST: &str = "Connection to Work lost — reconnecting";

fn connected_ip(i: &str, ip: &str, since: u64) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: ip.parse().unwrap(),
        since,
    }
}

/// Runs attempt `n` (its delay `d` first) to a Tunnel that ends while connecting.
fn fail_attempt(h: &mut Harness, fake: &FakeHelper, n: u32, d: u64) {
    h.clock.advance(Duration::from_secs(d));
    fake.wait_for("Connect", usize::try_from(n).unwrap());
    h.pump_view(|v| is_attempting(v, n));
    publish(fake, connecting(P1));
    let at = h.clock.wall();
    publish(fake, exited(P1, net(), at, false));
}

/// Runs attempt `n` (its delay `d` first) to `Connected` with `ip`.
fn recover(h: &mut Harness, fake: &FakeHelper, n: u32, d: u64, ip: &str) {
    h.clock.advance(Duration::from_secs(d));
    fake.wait_for("Connect", usize::try_from(n).unwrap());
    h.pump_view(|v| is_attempting(v, n));
    publish(fake, connecting(P1));
    publish(fake, connected_ip(P1, ip, h.clock.wall()));
}

/// T3 / T11 / T14 (AC2, AC6): drop, 5 failed attempts, recovery → exactly `lost` and
/// `Reconnected`, identifier P1, the new IP in the body; no stored secret in any post or
/// notice log line.
#[test]
fn episode_posts_lost_then_reconnected() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, Some(CK1))), vec![p]);
    h.pump_posts(1);
    let delays = [2u64, 4, 8, 16, 32];
    for (i, d) in delays.iter().enumerate() {
        let n = u32::try_from(i + 1).unwrap();
        fail_attempt(&mut h, &fake, n, *d);
        h.pump_view(|v| is_waiting(v, n + 1));
    }
    recover(&mut h, &fake, 6, 60, "10.0.0.9");
    h.pump_posts(2);
    h.drain_quiet();
    h.shutdown();
    let posts = h.notifier.posts();
    assert_eq!(h.titles(), [LOST, "Reconnected to Work"]);
    assert!(
        posts
            .iter()
            .all(|x| x.identifier == P1 && x.thread_id == P1)
    );
    assert_eq!(posts[1].body, "10.0.0.9");
    for x in &posts {
        for planted in [PW, CK1, "vpn.example.com"] {
            assert!(!x.title.contains(planted) && !x.body.contains(planted));
        }
    }
    let text = logs.text();
    let lines: Vec<_> = text
        .lines()
        .filter(|l| l.contains("notice_emitted") || l.contains("notice_posted"))
        .collect();
    assert_eq!(lines.len(), 4, "{text}");
    for l in lines {
        assert!(l.contains(P1), "{l}");
        for absent in ["Work", "10.0.0.9", PW, CK1] {
            assert!(!l.contains(absent), "{l}");
        }
    }
}

/// T5 (AC3): 8 failures → `lost`, then one `Couldn't connect … reconnect failed`; nothing
/// more later.
#[test]
fn give_up_posts_one_couldnt_connect() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    let delays = [2u64, 4, 8, 16, 32, 60, 60, 60];
    for (i, d) in delays.iter().enumerate() {
        let n = u32::try_from(i + 1).unwrap();
        fail_attempt(&mut h, &fake, n, *d);
        if n < 8 {
            h.pump_view(|v| is_waiting(v, n + 1));
        }
    }
    h.pump_posts(2);
    h.clock.advance(Duration::from_secs(3600));
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, false));
    h.drain_quiet();
    assert_eq!(
        h.titles(),
        [LOST, "Couldn't connect to Work: reconnect failed"]
    );
    h.shutdown();
}

/// T7 (§8, §9b 012): a give-up for `AuthFailed` posts once, and the password prompt opens.
#[test]
fn give_up_auth_failed_posts_once_and_prompts() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    publish(&fake, connecting(P1));
    let at = h.clock.wall();
    publish(&fake, exited(P1, ExitReason::AuthFailed, at, false));
    h.pump_posts(2);
    h.drain_quiet();
    assert_eq!(
        h.titles(),
        [LOST, "Couldn't connect to Work: authentication failed"]
    );
    assert!(h.ctl.as_ref().unwrap().prompt_view().is_some());
    h.shutdown();
}

/// T15 (§8): the Profile deleted during the run → nothing more is posted (`lost` stays).
#[test]
fn profile_deleted_during_run_posts_nothing_more() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    h.pump_posts(1);
    h.handle(settings_done(Vec::new()));
    h.pump_view(|v| v.is_none());
    h.clock.advance(Duration::from_secs(3600));
    h.drain_quiet();
    assert_eq!(h.titles(), [LOST]);
    assert_eq!(fake.of_kind("Connect").len(), 0);
    h.shutdown();
}

/// T17 (D3): the sleep pause posts nothing; the wake run's `Connected` posts `Reconnected`.
#[test]
fn sleep_posts_nothing_wake_posts_reconnected() {
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, suspended(P1, W));
    h.pump_view(|v| matches!(v, Some(ReconnectView::Suspended { .. })));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    h.drain_quiet();
    assert_eq!(h.titles().len(), 0);
    monitor.emit(SystemEvent::DidWake);
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    publish(&fake, connecting(P1));
    publish(&fake, connected_ip(P1, "10.0.0.4", W + 10));
    h.pump_posts(1);
    h.drain_quiet();
    assert_eq!(h.titles(), ["Reconnected to Work"]);
    h.shutdown();
}

/// T18: the first state `Connected` at start posts nothing; a later drop posts exactly `lost`
/// (positive control).
#[test]
fn start_connected_is_silent_then_drop_posts_lost() {
    let p = work();
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    h.drain_quiet();
    assert_eq!(h.titles().len(), 0);
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_posts(1);
    h.drain_quiet();
    assert_eq!(h.titles(), [LOST]);
    h.shutdown();
}

/// T19 (D9): a user connect of a Profile deleted before its `Connected` posts nothing; one
/// `notice_skipped` debug line with the kind.
#[test]
fn unknown_profile_posts_nothing() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.handle(settings_done(Vec::new()));
    publish(&fake, connecting(P1));
    publish(&fake, connected(P1));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    wait_logged(&logs, "notice_skipped", 1);
    h.drain_quiet();
    assert_eq!(h.titles().len(), 0);
    let text = logs.text();
    let line = text.lines().find(|l| l.contains("notice_skipped")).unwrap();
    assert!(
        line.contains("DEBUG") && line.contains("kind=\"connected\"") && line.contains(P1),
        "{line}"
    );
    h.shutdown();
}

/// T23 (F2): network lost while connected, the Tunnel ends (run starts offline), network back,
/// recovery → exactly `lost` and `Reconnected` with the new IP.
#[test]
fn network_loss_episode_posts_lost_then_reconnected() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(no_path());
    wait_logged(&logs, "network_sample", 1);
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_view(|v| matches!(v, Some(ReconnectView::Offline { attempt: 1, .. })));
    h.pump_posts(1);
    monitor.emit(path("en0", "192.168.1.1"));
    wait_logged(&logs, "network_sample", 2);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    publish(&fake, connecting(P1));
    publish(&fake, connected_ip(P1, "10.0.0.8", W + 5));
    h.pump_posts(2);
    h.drain_quiet();
    assert_eq!(h.titles(), [LOST, "Reconnected to Work"]);
    assert_eq!(h.notifier.posts()[1].body, "10.0.0.8");
    h.shutdown();
}

/// T24 (F2, D10): a network change with a live Tunnel (the `Kick`) and its new `Connected`
/// post nothing; a later drop posts exactly `lost` (positive control).
#[test]
fn network_change_kick_posts_nothing() {
    let logs = ocui_test_support::capture_logs();
    let p = work();
    let (fake, mut h, monitor) = sys_harness(
        connected(P1),
        Arc::new(TestStore::with(&p, None)),
        Duration::from_secs(10),
    );
    monitor.emit(path("en0", "192.168.1.1"));
    monitor.emit(path("en1", "192.168.2.1"));
    wait_logged(&logs, "network_sample", 2);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Kick", 1);
    publish(&fake, connected_ip(P1, "10.0.0.6", W + 3));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    h.drain_quiet();
    assert_eq!(h.titles().len(), 0);
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_posts(1);
    h.drain_quiet();
    assert_eq!(h.titles(), [LOST]);
    h.shutdown();
}

/// T25 (F4): a Profile added in Settings after start is notified by its name.
#[test]
fn profile_added_after_start_is_notified() {
    let (w, home) = (work(), home());
    let store = Arc::new(TestStore::with(&w, None));
    store.add(&home);
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(&fake, vec![w.clone()], store);
    h.pump_state();
    h.handle(settings_done(vec![w, home]));
    h.handle(UiMsg::Menu(pid(P2)));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    publish(&fake, connecting(P2));
    publish(&fake, connected(P2));
    h.pump_posts(1);
    h.drain_quiet();
    assert_eq!(h.titles(), ["Connected to Home"]);
    assert_eq!(h.notifier.posts()[0].identifier, P2);
    h.shutdown();
}

/// T26 (F4): a Profile renamed before a drop is notified by its new name.
#[test]
fn rename_before_drop_uses_new_name() {
    let p = work();
    let office = profile(P1, "Office", "u", "vpn.example.com");
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    h.handle(settings_done(vec![office]));
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_posts(1);
    assert_eq!(h.titles(), ["Connection to Office lost — reconnecting"]);
    h.shutdown();
}

/// T27 (F4): a Profile renamed during an episode → `lost` with the old name, `Reconnected`
/// with the new one.
#[test]
fn rename_during_episode_uses_new_name() {
    let p = work();
    let office = profile(P1, "Office", "u", "vpn.example.com");
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    h.pump_posts(1);
    h.handle(settings_done(vec![office]));
    recover(&mut h, &fake, 1, 2, "10.0.0.2");
    h.pump_posts(2);
    h.drain_quiet();
    assert_eq!(h.titles(), [LOST, "Reconnected to Office"]);
    h.shutdown();
}

// ---- Task 020: SSO through the controller (`020-log-plan.md`). ----

const SSO_CK: &str = "PLANTED-ck-020";

/// `Work` as an SSO Profile (pinned unless `pinned` is false).
fn sso_work(pinned: bool) -> Profile {
    let mut input = if pinned { work() } else { work_pinless() }
        .fields()
        .to_input();
    input.auth = Some("sso".into());
    Profile::new(id(P1), ProfileFields::parse(&input).unwrap())
}

fn is_sign_in_needed(v: Option<ReconnectView>) -> bool {
    matches!(
        v,
        Some(ReconnectView::GaveUp {
            reason: ocui_core::reconnect::GiveUpReason::SignInNeeded,
            attempts: 1
        })
    )
}

/// The checks every background SSO give-up shares (T27–T27d): the view, the status, the
/// `Sign in again` notice, no `Connect` frame, no password read, no sign-in launch.
fn assert_sign_in_needed(h: &mut Harness, fake: &FakeHelper, store: &TestStore) {
    h.pump_view(is_sign_in_needed);
    h.pump_posts(1);
    h.drain_quiet();
    assert!(
        h.titles().contains(&"Sign in again to Work".to_owned()),
        "{:?}",
        h.titles()
    );
    assert_eq!(
        h.status(),
        "Error: sign-in needed — gave up after 1 attempt"
    );
    assert!(fake.of_kind("Connect").is_empty());
    assert_eq!(store.gets.load(Ordering::SeqCst), 0, "no password read");
    assert_eq!(h.launcher.args().len(), 0, "no sign-in started");
    assert_eq!(h.launcher.launches(), 0);
}

/// T27 (AC7, §13): an SSO Profile dropped with `CookieRejected`: the policy gives up with
/// `SignInNeeded`, posts `Sign in again to Work`, sends nothing and starts no sign-in.
#[test]
fn sso_cookie_rejected_gives_up_notifies_and_starts_nothing() {
    let p = sso_work(true);
    let store = Arc::new(TestStore::with(&p, Some(SSO_CK)));
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness(&fake, vec![p], store.clone());
    h.pump_state();
    let at = h.clock.wall();
    publish(&fake, exited(P1, ExitReason::CookieRejected, at, true));
    assert_sign_in_needed(&mut h, &fake, &store);
    h.shutdown();
}

/// T27b (AC7): no stored cookie: the first attempt gives up with `SignInNeeded`.
#[test]
fn sso_no_cookie_gives_up_and_starts_nothing() {
    let p = sso_work(true);
    let store = Arc::new(TestStore::with(&p, None));
    let (fake, mut h) = connected_then_drop(store.clone(), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    assert_sign_in_needed(&mut h, &fake, &store);
    h.shutdown();
}

/// T27c (§13, 014 wake): a wake with no stored cookie gives up; no sign-in.
#[test]
fn sso_wake_with_no_cookie_starts_nothing() {
    let p = sso_work(true);
    let store = Arc::new(TestStore::with(&p, None));
    let (fake, mut h, monitor) = sys_harness_with(
        connected(P1),
        vec![p],
        store.clone(),
        Duration::from_secs(10),
    );
    monitor.emit(SystemEvent::WillSleep);
    fake.wait_for("Suspend", 1);
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, suspended(P1, W));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    monitor.emit(SystemEvent::DidWake);
    assert_sign_in_needed(&mut h, &fake, &store);
    h.shutdown();
}

/// T27d (§13, 014 network change): a network change while waiting attempts at once and gives
/// up; no sign-in.
#[test]
fn sso_network_change_with_no_cookie_starts_nothing() {
    let logs = ocui_test_support::capture_logs();
    let p = sso_work(true);
    let store = Arc::new(TestStore::with(&p, None));
    let fake = FakeHelper::start(Some(connected(P1)));
    let monitor = FakeMonitor::default();
    let mut h = harness_full(
        &fake,
        vec![p],
        store.clone(),
        None,
        W,
        vec![Box::new(monitor.clone())],
        Duration::from_secs(10),
    );
    h.pump_state();
    monitor.emit(path("en0", "192.168.1.1"));
    monitor.emit(path("en1", "192.168.9.1"));
    wait_logged(&logs, "network_sample", 2);
    h.clock.advance(Duration::from_secs(1));
    let at = h.clock.wall();
    publish(&fake, exited(P1, net(), at, true));
    h.pump_view(|v| is_waiting(v, 1));
    h.clock.advance(Duration::from_secs(1));
    assert_sign_in_needed(&mut h, &fake, &store);
    h.shutdown();
}

/// An idle SSO harness with `launcher`.
fn sso_idle(
    p: Profile,
    launcher: Arc<launcher::FakeLauncher>,
) -> (FakeHelper, Harness, Arc<TestStore>) {
    let store = Arc::new(TestStore::with(&p, None));
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness_launcher(
        &fake,
        vec![p],
        store.clone(),
        None,
        W,
        Vec::new(),
        Duration::from_secs(10),
        launcher,
    );
    h.pump_state();
    (fake, h, store)
}

/// T35 (AC3, AC4, D9) and T37b (UI thread): a menu click on a pinned SSO Profile starts one
/// sign-in off the main thread (no password read), shows the sign-in status, and its cookie line
/// sends one `Connect { Cookie }` and stores the cookie.
#[test]
fn sso_click_signs_in_off_the_main_thread_then_connects_with_the_cookie() {
    let l = launcher::FakeLauncher::held();
    let (fake, mut h, store) = sso_idle(sso_work(true), l.clone());
    fake.script(Script::Reply(Reply::Connecting { profile_id: id(P1) }));
    // `handle` returns while the launch is held on its gate.
    h.handle(UiMsg::Menu(pid(P1)));
    l.wait_entered(1);
    let main = std::thread::current().name().unwrap_or("").to_owned();
    assert_eq!(l.threads(), ["agent-runtime".to_owned()]);
    assert_ne!(l.threads()[0], main);
    // T31b: a second click while it runs starts nothing.
    h.handle(UiMsg::Menu(pid(P1)));
    l.open();
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    assert_eq!(h.status(), "Signing in to Work in your browser…");
    assert_eq!(l.launches(), 1);
    assert_eq!(store.gets.load(Ordering::SeqCst), 0, "no password read");
    l.write(
        0,
        format!("HOST='x'\nCOOKIE='{SSO_CK}'\n").as_bytes(),
        false,
    );
    let (who, secret) = secret_of(&fake, 1);
    assert_eq!(who, id(P1));
    assert!(is_cookie(&secret, SSO_CK), "{secret:?}");
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert!(
        l.kills(0).count() >= 1,
        "the child is killed after the cookie"
    );
    let end = Instant::now() + WAIT;
    while store.inner.get_cookie(id(P1)).is_err() {
        assert!(Instant::now() < end, "the cookie was not stored");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        store.inner.get_cookie(id(P1)).unwrap().expose_secret(),
        SSO_CK
    );
    assert_eq!(l.entered_count(), 1);
    h.shutdown();
}

/// T35 (§8 no pin first): an SSO Profile without a pin runs the fingerprint probe, not the
/// sign-in.
#[test]
fn sso_without_pin_probes_first() {
    let l = launcher::FakeLauncher::new();
    let (fake, mut h, store) = sso_idle(sso_work(false), l.clone());
    h.handle(UiMsg::Menu(pid(P1)));
    fake.wait_for("ProbeFingerprint", 1);
    h.drain_quiet();
    assert_eq!(l.entered_count(), 0);
    assert!(fake.of_kind("Connect").is_empty());
    assert_eq!(store.gets.load(Ordering::SeqCst), 0);
    h.shutdown();
}

/// T35 (G4 routing default, plan fix F5): an `sso` Profile with a non-AnyConnect protocol
/// (built past 001's parse) is refused: no sign-in, no password read, no frame.
#[test]
fn sso_profile_failing_try_from_is_refused() {
    let logs = ocui_test_support::capture_logs();
    let mut input = work().fields().to_input();
    input.protocol = Some("gp".into());
    let gp = ProfileFields::parse(&input)
        .unwrap()
        .with_auth_unchecked(ocui_core::profile::Auth::Sso);
    let p = Profile::new(id(P1), gp);
    let l = launcher::FakeLauncher::new();
    let (fake, mut h, store) = sso_idle(p, l.clone());
    h.handle(UiMsg::Menu(pid(P1)));
    h.drain_quiet();
    assert!(logs.text().contains("sso_refused"), "{}", logs.text());
    assert_eq!(l.entered_count(), 0);
    assert_eq!(store.gets.load(Ordering::SeqCst), 0);
    assert!(fake.of_kind("Connect").is_empty());
    assert!(fake.of_kind("ProbeFingerprint").is_empty());
    h.shutdown();
}

/// T36 (AC5 via the menu): `Cancel sign-in` kills the child; nothing is sent; no notice.
#[test]
fn cancel_sign_in_item_kills_the_child() {
    let l = launcher::FakeLauncher::new();
    let (fake, mut h, _store) = sso_idle(sso_work(true), l.clone());
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    h.handle(UiMsg::Menu("cancel_sign_in".into()));
    h.pump_until(|m| {
        matches!(
            m,
            UiMsg::ConnectOutcome(_, ocui_core::ui_model::ConnectOutcome::SignInCancelled)
        )
    });
    assert!(l.kills(0).count() >= 1);
    h.drain_quiet();
    assert!(fake.of_kind("Connect").is_empty());
    assert_eq!(h.status(), "Disconnected");
    assert!(h.notifier.posts().is_empty(), "no Couldn't connect notice");
    h.shutdown();
}

/// Task 043 T17 (AC 6, round 2 F2): while a sign-in runs, the popover's `Cancel sign-in` row
/// and its switch (row 4: target `CancelSignIn`) each send the click that cancels it.
#[test]
fn popover_cancel_sign_in_row_and_switch_cancel() {
    for via_switch in [false, true] {
        let l = launcher::FakeLauncher::new();
        let (fake, mut h, _store) = sso_idle(sso_work(true), l.clone());
        h.handle(UiMsg::Menu(pid(P1)));
        h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
        let view = h.ctl.as_ref().unwrap().view(h.clock.now());
        let popover = ocui_core::popover::PopoverModel::of(&view);
        let row = popover
            .actions
            .iter()
            .find(|r| r.label == "Cancel sign-in")
            .expect("Cancel sign-in row");
        assert!(row.enabled);
        assert!(popover.switch.on && popover.switch.enabled);
        assert_eq!(popover.switch.target, Some(row.id));
        let id = if via_switch {
            popover.switch.target.unwrap()
        } else {
            row.id
        };
        h.handle(UiMsg::Menu(id.to_string()));
        h.pump_until(|m| {
            matches!(
                m,
                UiMsg::ConnectOutcome(_, ocui_core::ui_model::ConnectOutcome::SignInCancelled)
            )
        });
        assert!(l.kills(0).count() >= 1, "via_switch {via_switch}");
        h.drain_quiet();
        assert!(fake.of_kind("Connect").is_empty());
        assert_eq!(h.status(), "Disconnected");
        h.shutdown();
    }
}

/// T37 (AC8): an `AuthFailed` exit after an SSO Connect opens no password prompt.
#[test]
fn password_prompt_never_opens_for_sso() {
    let l = launcher::FakeLauncher::new();
    let (fake, mut h, _store) = sso_idle(sso_work(true), l.clone());
    fake.script(Script::Reply(Reply::Connecting { profile_id: id(P1) }));
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    l.write(0, format!("COOKIE='{SSO_CK}'\n").as_bytes(), false);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    publish(&fake, connecting(P1));
    h.pump_state();
    publish(&fake, exited(P1, ExitReason::AuthFailed, W, false));
    h.pump_exited();
    h.drain_quiet();
    assert!(h.ctl.as_ref().unwrap().prompt_view().is_none());
    h.shutdown();
}

/// T44 (§4c, plan fix F1): Quit during a sign-in kills its child before the exit returns —
/// `Menu(quit)` (the click path and `--self-test-quit`'s message) and `shutdown()` — and a
/// launch still held when Quit comes spawns nothing.
#[test]
fn quit_during_sign_in_kills_the_child() {
    // (a, b) `Menu(quit)` with no Tunnel: `Exit(0)`, the child killed at once.
    let l = launcher::FakeLauncher::new();
    let (fake, mut h, _store) = sso_idle(sso_work(true), l.clone());
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    assert_eq!(l.kills(0).count(), 0);
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Exit(0));
    assert_eq!(
        l.kills(0).count(),
        1,
        "killed before the runtime shuts down"
    );
    h.shutdown();
    assert!(fake.of_kind("Connect").is_empty());

    // (c) `shutdown()` directly (the tray's `finish` on a render error, the end of `run_app`).
    let l = launcher::FakeLauncher::new();
    let (fake, mut h, _store) = sso_idle(sso_work(true), l.clone());
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    h.shutdown();
    assert!(l.kills(0).count() >= 1);
    assert!(fake.of_kind("Connect").is_empty());

    // The launch held on its gate when Quit comes: the closed cell spawns nothing.
    let l = launcher::FakeLauncher::held();
    let (fake, mut h, _store) = sso_idle(sso_work(true), l.clone());
    h.handle(UiMsg::Menu(pid(P1)));
    l.wait_entered(1);
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Exit(0));
    l.open();
    h.shutdown();
    assert_eq!(l.launches(), 0, "no child after Quit");
    assert!(fake.of_kind("Connect").is_empty());
}

// ---- Task 027: the connection history and the traffic counters through the controller ----

/// An interface table the test sets; counts its calls; can hold each call on a gate.
struct FakeTable {
    entries: Mutex<Vec<ocui_core::traffic::IfEntry>>,
    calls: AtomicUsize,
    gate: Option<Arc<Gate>>,
}

impl FakeTable {
    fn utun(rx: u32, tx: u32) -> Arc<Self> {
        let t = Arc::new(Self {
            entries: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
            gate: None,
        });
        t.set_utun(rx, tx);
        t
    }

    fn gated(gate: Arc<Gate>) -> Arc<Self> {
        let t = Self {
            entries: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
            gate: Some(gate),
        };
        t.set_utun(1000, 2000);
        Arc::new(t)
    }

    fn set_utun(&self, rx: u32, tx: u32) {
        *self.entries.lock().unwrap() = vec![
            ocui_core::traffic::IfEntry {
                name: "en0".into(),
                addrs: vec!["192.168.1.2".parse().unwrap()],
                counters: Some(ocui_core::traffic::RawCounters { rx: 1, tx: 1 }),
            },
            ocui_core::traffic::IfEntry {
                name: "utun3".into(),
                addrs: vec!["10.0.0.1".parse().unwrap()],
                counters: Some(ocui_core::traffic::RawCounters { rx, tx }),
            },
        ];
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl ocui_core::traffic::InterfaceTable for FakeTable {
    fn entries(&self) -> Result<Vec<ocui_core::traffic::IfEntry>, ocui_core::traffic::IfError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(g) = &self.gate {
            g.pass();
        }
        Ok(self.entries.lock().unwrap().clone())
    }
}

/// A desktop whose Quit question answers `choice`.
struct QuitDesktop(QuitChoice);

impl Desktop for QuitDesktop {
    fn app_in_front(&self) -> bool {
        true
    }
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
    fn ask_quit(&self) -> QuitChoice {
        self.0
    }
    fn open_folder(&self, _dir: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// A harness keeping its history in `dir`, reading `table`, answering the Quit question
/// `quit`.
fn history_harness(
    fake: &FakeHelper,
    profiles: Vec<Profile>,
    dir: &Path,
    table: Arc<FakeTable>,
    quit: QuitChoice,
) -> Harness {
    let store = TestStore::with(&profiles[0], None);
    for p in &profiles[1..] {
        store.add(p);
    }
    harness_custom(
        fake,
        profiles,
        Arc::new(store),
        None,
        W,
        Vec::new(),
        Duration::from_secs(10),
        launcher::FakeLauncher::new(),
        agent::runtime::history_worker::HistoryDeps {
            table,
            zone: Arc::new(ocui_core::history::Utc),
            dir: Some(dir.to_owned()),
        },
        Box::new(QuitDesktop(quit)),
    )
}

/// The records in `dir`'s history file.
fn records(dir: &Path) -> Vec<ocui_core::history::SessionRecord> {
    let bytes = std::fs::read(dir.join(ocui_core::history::HISTORY_FILE_NAME)).unwrap();
    ocui_core::history::decode(&bytes).unwrap().records
}

fn ends(dir: &Path) -> Vec<(ProfileId, ocui_core::history::EndKind)> {
    records(dir).iter().map(|r| (r.profile_id, r.end)).collect()
}

impl Harness {
    fn pump_decision(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::DropDecision { .. }));
    }

    fn traffic(&self) -> Option<String> {
        self.ctl
            .as_ref()
            .unwrap()
            .view(self.clock.now())
            .item(ocui_core::ui_model::MenuId::Traffic)
            .map(|(_, _, l)| l.to_owned())
    }
}

/// Work connected (the first state), its first reading taken.
fn history_connected(
    dir: &Path,
    table: Arc<FakeTable>,
    quit: QuitChoice,
    profiles: Vec<Profile>,
) -> (FakeHelper, Harness) {
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = history_harness(&fake, profiles, dir, table, quit);
    h.pump_state();
    h.pump_until(|m| matches!(m, UiMsg::Counters { .. }));
    (fake, h)
}

/// T60 (AC3 through the app): each end kind writes exactly one record of that kind.
#[test]
fn each_end_kind_through_the_controller() {
    use ocui_core::history::{EndKind, GiveUpKind};
    // Disconnected: the user's Disconnect.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    h.handle(UiMsg::Menu(pid(P1)));
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, TunnelState::Idle {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Idle {})));
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::Disconnected)]);

    // Dropped: `Cancel reconnect` while waiting.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    publish(&fake, exited(P1, net(), W, true));
    h.pump_decision();
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_view(|v| v.is_none());
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::Dropped)]);

    // Reconnected: the policy's attempt connects the same Profile.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    publish(&fake, exited(P1, net(), W, true));
    h.pump_decision();
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    publish(&fake, connecting(P1));
    publish(&fake, connected(P1));
    h.pump_view(|v| v.is_none());
    h.shutdown();
    assert_eq!(
        ends(dir.path()),
        [(id(P1), EndKind::Reconnected), (id(P1), EndKind::AgentQuit)]
    );

    // GaveUp: a drop the policy gives up on at once.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    publish(&fake, exited(P1, ExitReason::AuthFailed, W, true));
    h.pump_decision();
    h.shutdown();
    assert_eq!(
        ends(dir.path()),
        [(
            id(P1),
            EndKind::GaveUp {
                reason: GiveUpKind::AuthFailed
            }
        )]
    );

    // Suspended: a sleep's teardown.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    publish(&fake, TunnelState::Disconnecting {});
    publish(
        &fake,
        TunnelState::Suspended {
            profile_id: id(P1),
            at: W,
        },
    );
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Suspended { .. })));
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::Suspended)]);

    // AgentQuit: `Quit and Keep VPN Running` (`Effect::Exit`), then `shutdown`.
    let dir = tempfile::tempdir().unwrap();
    let (_fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::KeepRunning,
        vec![work()],
    );
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Exit(0));
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::AgentQuit)]);
}

/// T60b (D1 domain ruling through the app, F2): a user step while a drop is pending ends the
/// dropped session `Dropped`, whatever order the driver's `Reconnect(None)` and the Helper's
/// `Connected` arrive in.
#[test]
fn user_step_after_drop_ends_dropped() {
    use ocui_core::history::EndKind;
    // A Connect of another Profile while waiting; its `Connected` is handled before the
    // driver's `Reconnect(None)`.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work(), home()],
    );
    publish(&fake, exited(P1, net(), W, true));
    h.pump_decision();
    h.handle(UiMsg::Menu(pid(P2)));
    fake.wait_for("Connect", 1);
    publish(&fake, connecting(P2));
    publish(&fake, connected(P2));
    let mut held = Vec::new();
    loop {
        let msg = h.rx.recv_timeout(WAIT).unwrap();
        if matches!(msg, UiMsg::Reconnect(_)) {
            held.push(msg);
            continue;
        }
        let hit = matches!(msg, UiMsg::State(TunnelState::Connected { .. }));
        h.handle(msg);
        if hit {
            break;
        }
    }
    for msg in held {
        h.handle(msg);
    }
    h.shutdown();
    assert_eq!(
        ends(dir.path()),
        [(id(P1), EndKind::Dropped), (id(P2), EndKind::AgentQuit)]
    );

    // `Cancel reconnect`, then a Connect of the same Profile.
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    publish(&fake, exited(P1, net(), W, true));
    h.pump_decision();
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_view(|v| v.is_none());
    h.handle(UiMsg::Menu(pid(P1)));
    fake.wait_for("Connect", 1);
    publish(&fake, connecting(P1));
    publish(&fake, connected(P1));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    h.shutdown();
    assert_eq!(
        ends(dir.path()),
        [(id(P1), EndKind::Dropped), (id(P1), EndKind::AgentQuit)]
    );

    // Quit while waiting (no Tunnel: no Quit question).
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::DisconnectAndQuit,
        vec![work()],
    );
    publish(&fake, exited(P1, net(), W, true));
    h.pump_decision();
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Exit(0));
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::Dropped)]);
}

/// T60c (F3 exit paths): `shutdown` alone writes the open session once; `Disconnect and Quit`
/// whose teardown outlasts the quit is `Disconnected`; no session, no record.
#[test]
fn shutdown_without_exit_writes_agent_quit() {
    use ocui_core::history::EndKind;
    let dir = tempfile::tempdir().unwrap();
    let (_fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::AgentQuit)]);

    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::DisconnectAndQuit,
        vec![work()],
    );
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Continue);
    publish(&fake, TunnelState::Disconnecting {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Disconnecting {})));
    h.shutdown();
    assert_eq!(ends(dir.path()), [(id(P1), EndKind::Disconnected)]);

    let dir = tempfile::tempdir().unwrap();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = history_harness(
        &fake,
        vec![work()],
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
    );
    h.pump_state();
    h.shutdown();
    assert_eq!(records(dir.path()), Vec::new());
    assert_eq!(
        std::fs::read_to_string(dir.path().join(ocui_core::history::HISTORY_FILE_NAME)).unwrap(),
        "{\"version\":1}\n",
        "the start's prune created the file"
    );
}

/// T61 (AC1 through the app): the counter line follows the readings; no match shows `—`.
#[test]
fn counter_line_through_the_controller() {
    let dir = tempfile::tempdir().unwrap();
    let table = FakeTable::utun(1000, 2000);
    let (_fake, mut h) =
        history_connected(dir.path(), table.clone(), QuitChoice::Cancel, vec![work()]);
    // The first state since start: counted from the interface's start (reattach).
    assert_eq!(h.traffic().as_deref(), Some("↓ 1.0 KB  ↑ 2.0 KB"));
    table.set_utun(6000, 2000);
    h.clock.advance(Duration::from_secs(4));
    h.handle(UiMsg::Tick);
    h.drain_quiet();
    assert_eq!(table.calls(), 1, "not due before 5 s");
    h.clock.advance(Duration::from_secs(1));
    h.handle(UiMsg::Tick);
    h.pump_until(|m| matches!(m, UiMsg::Counters { .. }));
    assert_eq!(h.traffic().as_deref(), Some("↓ 6.0 KB  ↑ 2.0 KB"));
    table.entries.lock().unwrap().truncate(1);
    h.clock.advance(Duration::from_secs(5));
    h.handle(UiMsg::Tick);
    h.pump_until(|m| matches!(m, UiMsg::Counters { .. }));
    assert_eq!(h.traffic().as_deref(), Some("—"));
    h.shutdown();
    let r = records(dir.path());
    assert_eq!(
        (r[0].bytes_in, r[0].bytes_out),
        (6000, 2000),
        "last totals kept"
    );
}

/// T62 (AC1, §13 l.2 through the app): no counter read while not connected; one per 5 s while
/// connected.
#[test]
fn no_reads_when_not_connected() {
    let dir = tempfile::tempdir().unwrap();
    let table = FakeTable::utun(1, 1);
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = history_harness(
        &fake,
        vec![work()],
        dir.path(),
        table.clone(),
        QuitChoice::Cancel,
    );
    h.pump_state();
    for state in [
        connecting(P1),
        TunnelState::AwaitingOtp { profile_id: id(P1) },
        exited(P1, net(), W, false),
        TunnelState::Suspended {
            profile_id: id(P1),
            at: W,
        },
        TunnelState::Idle {},
    ] {
        publish(&fake, state);
        h.pump_state();
        for _ in 0..12 {
            h.clock.advance(Duration::from_secs(5));
            h.handle(UiMsg::Tick);
        }
    }
    h.drain_quiet();
    assert_eq!(table.calls(), 0);
    publish(&fake, connected(P1));
    h.pump_state();
    h.pump_until(|m| matches!(m, UiMsg::Counters { .. }));
    for _ in 0..12 {
        h.clock.advance(Duration::from_secs(5));
        h.handle(UiMsg::Tick);
        h.pump_until(|m| matches!(m, UiMsg::Counters { .. }));
    }
    assert_eq!(table.calls(), 13);
    h.shutdown();
}

/// T63 (UI thread, §13 l.7): a stalled interface read never holds the main thread, and no
/// second read is queued behind it.
#[test]
fn stalled_reader_keeps_the_ui_responsive() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(Gate::default());
    let table = FakeTable::gated(gate.clone());
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = history_harness(
        &fake,
        vec![work()],
        dir.path(),
        table.clone(),
        QuitChoice::Cancel,
    );
    h.pump_state();
    gate.wait_entered();
    for _ in 0..5 {
        let start = Instant::now();
        h.clock.advance(Duration::from_secs(5));
        h.handle(UiMsg::Tick);
        h.handle(UiMsg::State(connected(P1)));
        let _ = h.ctl.as_ref().unwrap().view(h.clock.now());
        assert!(start.elapsed() < Duration::from_secs(1));
    }
    assert_eq!(h.traffic().as_deref(), Some("—"));
    gate.open();
    h.pump_until(|m| matches!(m, UiMsg::Counters { .. }));
    assert_eq!(table.calls(), 1);
    assert_eq!(h.traffic().as_deref(), Some("↓ 1.0 KB  ↑ 2.0 KB"));
    h.shutdown();
}

/// T64 (driver): a drop of a connected Tunnel gets one `DropDecision` after the turn's view; an
/// `Exited` while connecting gets none; a drop of an unknown Profile gets `None`.
#[test]
fn driver_sends_drop_decision() {
    let p = work();
    let fake = FakeHelper::start(Some(connected(P1)));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    publish(&fake, exited(P1, net(), W + 7, true));
    let mut seen = Vec::new();
    loop {
        let msg = h.rx.recv_timeout(WAIT).unwrap();
        let done = matches!(msg, UiMsg::DropDecision { .. });
        seen.push(msg.clone());
        h.handle(msg);
        if done {
            break;
        }
    }
    let n = seen.len();
    assert!(
        matches!(
            seen[n - 2],
            UiMsg::Reconnect(Some(ReconnectView::Waiting { .. }))
        ),
        "{seen:?}"
    );
    assert!(matches!(
        seen[n - 1],
        UiMsg::DropDecision { profile_id, at, view: Some(ReconnectView::Waiting { .. }) }
            if profile_id == id(P1) && at == W + 7
    ));
    // An `Exited` of a run that never connected: no decision.
    h.handle(UiMsg::Menu(pid(P1)));
    h.pump_view(|v| v.is_none());
    publish(&fake, connecting(P1));
    publish(&fake, exited(P1, net(), W + 9, false));
    h.pump_exited();
    let end = Instant::now() + QUIET;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(msg) = h.rx.recv_timeout(left) {
            assert!(!matches!(msg, UiMsg::DropDecision { .. }), "{msg:?}");
            h.handle(msg);
        }
    }
    h.shutdown();

    let fake = FakeHelper::start(Some(connected(UNKNOWN)));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    publish(&fake, exited(UNKNOWN, net(), W, true));
    h.pump_until(|m| {
        matches!(m, UiMsg::DropDecision { profile_id, view: None, .. } if *profile_id == id(UNKNOWN))
    });
    h.shutdown();
}

/// T65 (§9b 011): the History tab through the controller: load, then clear after the confirm.
#[test]
fn history_tab_through_the_controller() {
    use ocui_core::settings_model::{HistoryMsg, SettingsMsg, SettingsTab};
    let dir = tempfile::tempdir().unwrap();
    let (fake, mut h) = history_connected(
        dir.path(),
        FakeTable::utun(1, 1),
        QuitChoice::Cancel,
        vec![work()],
    );
    publish(&fake, TunnelState::Idle {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Idle {})));
    h.handle(UiMsg::Menu("settings".into()));
    h.handle(UiMsg::Settings(SettingsMsg::Tab(SettingsTab::History)));
    h.pump_until(|m| matches!(m, UiMsg::HistoryDone(_)));
    let rows = h
        .ctl
        .as_ref()
        .unwrap()
        .settings_view()
        .unwrap()
        .history
        .rows;
    assert_eq!(rows.len(), 1);
    // This harness's Profile store is unavailable, so the window lists no Profile (names: T52).
    assert_eq!(rows[0].profile, "deleted Profile");
    assert_eq!(rows[0].end, "Disconnected");
    h.handle(UiMsg::Settings(SettingsMsg::History(
        HistoryMsg::ClearClicked,
    )));
    h.handle(UiMsg::Settings(SettingsMsg::History(
        HistoryMsg::ConfirmClear,
    )));
    h.pump_until(|m| matches!(m, UiMsg::HistoryDone(_)));
    let v = h.ctl.as_ref().unwrap().settings_view().unwrap().history;
    assert_eq!(v.rows, Vec::new());
    assert_eq!(v.empty_row, Some("No connections yet."));
    assert_eq!(v.note, None);
    h.shutdown();
    assert_eq!(
        std::fs::read_to_string(dir.path().join(ocui_core::history::HISTORY_FILE_NAME)).unwrap(),
        "{\"version\":1}\n"
    );
}

/// Task 045.02: the popover of the harness's current view.
fn popover(h: &Harness) -> ocui_core::popover::PopoverModel {
    ocui_core::popover::PopoverModel::of(&h.ctl.as_ref().unwrap().view(h.clock.now()))
}

/// Task 045.02 T13 (AC 2, §13 transitions, ruling Q3b): the card's `Cancel` stops the
/// Reconnect policy; no attempt follows; the card is Disconnected with no action.
#[test]
fn popover_cancel_stops_reconnect() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    let pop = popover(&h);
    assert_eq!(pop.switch_text, "Cancel");
    let target = pop.switch.target.expect("switch target");
    assert_eq!(target, MenuId::Profile(id(P1)));
    h.handle(UiMsg::Menu(target.to_string()));
    h.pump_view(|v| v.is_none());
    h.clock.advance(Duration::from_secs(180));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0);
    assert_eq!(h.status(), "Disconnected");
    let pop = popover(&h);
    assert_eq!(pop.title, "Disconnected");
    assert_eq!(pop.action, None);
    h.shutdown();
}

/// Task 045.02 T14 (§8 Cancel twice): two clicks while waiting start nothing and disconnect
/// nothing.
#[test]
fn popover_cancel_twice_single_stop() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, None)), vec![p]);
    let target = popover(&h).switch.target.unwrap().to_string();
    h.handle(UiMsg::Menu(target.clone()));
    h.handle(UiMsg::Menu(target));
    h.pump_view(|v| v.is_none());
    h.clock.advance(Duration::from_secs(180));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Connect").len(), 0);
    assert_eq!(fake.of_kind("Disconnect").len(), 0);
    assert_eq!(h.status(), "Disconnected");
    h.shutdown();
}

/// Task 045.02 T15 (§13 races): Cancel and the reconnect deadline in the same tick, by order:
/// A Cancel queued before the tick (the driver takes messages first) → no Connect; B the
/// attempt's Tunnel already connecting → one Connect, then one Disconnect (a second click sends
/// none); C the attempt held on the Keychain → no Connect.
#[test]
fn cancel_and_deadline_same_tick() {
    for order in ['A', 'B', 'C'] {
        let p = work();
        let gate = Arc::new(Gate::default());
        let store = Arc::new(TestStore {
            cookie_gate: (order == 'C').then(|| gate.clone()),
            ..TestStore::with(&p, None)
        });
        let (fake, mut h) = connected_then_drop(store.clone(), vec![p]);
        let target = popover(&h).switch.target.unwrap().to_string();
        match order {
            'A' => {
                h.handle(UiMsg::Menu(target));
                h.clock.advance(Duration::from_secs(2));
                h.pump_view(|v| v.is_none());
            }
            'B' => {
                h.clock.advance(Duration::from_secs(2));
                fake.wait_for("Connect", 1);
                h.pump_view(|v| is_attempting(v, 1));
                publish(&fake, connecting(P1));
                h.pump_state();
                h.handle(UiMsg::Menu(target.clone()));
                h.handle(UiMsg::Menu(target));
                fake.wait_for("Disconnect", 1);
                h.pump_view(|v| v.is_none());
                publish(&fake, TunnelState::Idle {});
                h.pump_state();
            }
            _ => {
                h.clock.advance(Duration::from_secs(2));
                gate.wait_entered();
                h.pump_view(|v| is_attempting(v, 1));
                h.handle(UiMsg::Menu(target));
                h.pump_view(|v| v.is_none());
                gate.open();
            }
        }
        h.clock.advance(Duration::from_secs(300));
        h.drain_quiet();
        let (connects, disconnects) = if order == 'B' { (1, 1) } else { (0, 0) };
        assert_eq!(fake.of_kind("Connect").len(), connects, "{order}");
        assert_eq!(fake.of_kind("Disconnect").len(), disconnects, "{order}");
        assert_eq!(h.view, None, "{order}");
        assert_eq!(h.status(), "Disconnected", "{order}");
        h.shutdown();
    }
}

/// Task 045.02 T18 (§13 transitions 3): `Try again` connects the same Profile.
#[test]
fn popover_try_again_connects_same_profile() {
    let p = work();
    let fake = FakeHelper::start(Some(exited(P1, net(), W - 5, false)));
    let mut h = harness(&fake, vec![p.clone()], Arc::new(TestStore::with(&p, None)));
    h.pump_state();
    h.drain_quiet();
    let pop = popover(&h);
    let action = pop.action.expect("Failed card action");
    assert_eq!(action.label, "Try again");
    assert!(action.enabled && !action.closes);
    h.handle(UiMsg::Menu(action.target.unwrap().to_string()));
    let (who, _) = secret_of(&fake, 1);
    assert_eq!(who, id(P1));
    publish(&fake, connecting(P1));
    h.pump_state();
    assert_eq!(popover(&h).title, "Connecting");
    h.shutdown();
}

/// Task 045.02 T20 (§13 secrets): an auth-rejected give-up card holds neither the password
/// nor the Session cookie; its reason is the fixed text.
#[test]
fn auth_failure_card_has_no_secret() {
    let p = work();
    let (fake, mut h) = connected_then_drop(Arc::new(TestStore::with(&p, Some(CK1))), vec![p]);
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.pump_view(|v| is_attempting(v, 1));
    publish(&fake, connecting(P1));
    let at = h.clock.wall();
    publish(&fake, exited(P1, ExitReason::AuthFailed, at, false));
    h.pump_view(|v| matches!(v, Some(ReconnectView::GaveUp { .. })));
    h.drain_quiet();
    let pop = popover(&h);
    assert_eq!(
        pop.subtitle.as_deref(),
        Some("Error: authentication failed — gave up after 1 attempt")
    );
    assert_eq!(
        pop.action.as_ref().map(|a| a.label.as_str()),
        Some("Edit Profile…")
    );
    let all = format!("{pop:?}");
    assert!(!all.contains(PW) && !all.contains(CK1), "{all}");
    h.shutdown();
}
