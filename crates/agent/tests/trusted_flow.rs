//! Task 023 T3, T13–T21, T23–T25, T41: Trusted networks through the controller, the Reconnect
//! policy driver and a fake Helper, with a fake clock, a fake Wi-Fi port and a fake monitor.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
#[allow(dead_code, reason = "the support module is shared with menu_flow")]
mod fake_helper;
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/launcher.rs"]
#[allow(dead_code, reason = "the support module is shared with menu_flow")]
mod launcher;
#[path = "support/notifier.rs"]
#[allow(dead_code, reason = "the support module is shared with menu_flow")]
mod notifier;
#[path = "support/wifi.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with the other flows"
)]
mod wifi;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::reconnect::Clock;
use agent::runtime::settings_worker::{SettingsStoreRepo, UnavailableRepo};
use agent::runtime::system::{MonitorError, MonitorGuard, SystemEvent, SystemMonitor, SystemSink};
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop};
use fake_helper::FakeHelper;
use ocui_core::credentials::{
    CredentialError, CredentialStore, MemoryCredentialStore, Password, SessionCookie,
};
use ocui_core::ipc::{ExitKind, ExitReason, Reply, Request, TunnelState, decode_request};
use ocui_core::netwatch::PathSample;
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_core::reconnect::{Factor, RandomSource};
use ocui_core::redact::SecretString;
use ocui_core::settings::{AppSettings, SettingsStore};
use ocui_core::settings_model::{AppSnapshot, SettingsMsg, TrustedMsg};
use ocui_core::trust::{LocationAuth, Ssid, TrustedList};
use ocui_core::ui_model::QuitChoice;
use wifi::{FakeLocation, FakeWifi};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const W: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_millis(300);
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const HOME: &str = "PlantedHomeNet-7f3a";
const STATUS: &str = "On trusted network — PlantedHomeNet-7f3a";

fn id() -> ProfileId {
    ProfileId::parse(P1).unwrap()
}

fn work() -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        server_fingerprint: Some(PIN.into()),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(), fields)
}

fn store() -> Arc<MemoryCredentialStore> {
    let s = MemoryCredentialStore::default();
    let p = work();
    let pw = Password::parse(SecretString::from("PLANTED-pw-023".to_owned())).unwrap();
    s.set(p.id(), p.fields().username(), &pw).unwrap();
    s.set_cookie(p.id(), &SessionCookie::from_bytes(b"ck").unwrap())
        .unwrap();
    Arc::new(s)
}

fn trusted(names: &[&str], flag: bool, launch: bool) -> AppSettings {
    let base = if launch {
        AppSettings::new(id(), true)
    } else {
        AppSettings::default()
    };
    base.with_trusted(
        TrustedList::new(names.iter().map(|n| Ssid::parse(n).unwrap()).collect()).unwrap(),
    )
    .with_disconnect_on_trusted(flag)
}

fn connected() -> TunnelState {
    TunnelState::Connected {
        profile_id: id(),
        ip: "10.0.0.1".parse().unwrap(),
        since: W,
    }
}

fn dropped(at: u64) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at,
        was_connected: true,
    }
}

/// A clock the test moves; sleepers wake on each move.
#[derive(Clone)]
struct FakeClock {
    base: Instant,
    offset: Arc<Mutex<Duration>>,
    moved: tokio::sync::watch::Sender<()>,
}

impl FakeClock {
    fn new() -> Self {
        Self {
            base: Instant::now(),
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
        W + self.offset.lock().unwrap().as_secs()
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

struct One;

impl RandomSource for One {
    fn factor(&mut self) -> Factor {
        Factor::new(1000).unwrap()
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
        QuitChoice::KeepRunning
    }
    fn open_folder(&self, _dir: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
    }
}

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

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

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
    fn emit(&self, event: SystemEvent) {
        assert!(self.0.lock().unwrap().as_ref().unwrap().send(event));
    }
}

struct Harness {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    clock: FakeClock,
    monitor: FakeMonitor,
    location: FakeLocation,
    notifier: notifier::RecordingNotifier,
    _dir: tempfile::TempDir,
}

fn harness(
    socket: &Path,
    app: AppSettings,
    wifi: Arc<FakeWifi>,
    store: Arc<MemoryCredentialStore>,
) -> Harness {
    harness_timeout(socket, app, wifi, store, Duration::from_secs(2))
}

fn harness_timeout(
    socket: &Path,
    app: AppSettings,
    wifi: Arc<FakeWifi>,
    store: Arc<MemoryCredentialStore>,
    wifi_timeout: Duration,
) -> Harness {
    let (tx, rx) = mpsc::channel();
    let clock = FakeClock::new();
    let monitor = FakeMonitor::default();
    let location = FakeLocation::default();
    let notifier = notifier::RecordingNotifier::new(notifier::Mode::Grant);
    let dir = tempfile::tempdir().unwrap();
    let mut settings_store = SettingsStore::open(dir.path());
    settings_store.save(app.clone()).unwrap();
    let helper = HelperEndpoint::socket(socket.to_str().unwrap().parse().unwrap());
    let ctl = Controller::new(ControllerDeps {
        helper,
        profiles: vec![work()],
        profiles_unreadable: false,
        store,
        profile_repo: Box::new(UnavailableRepo),
        app_settings: AppSnapshot::of(app, None),
        settings_repo: Box::new(SettingsStoreRepo(settings_store)),
        login_item: Arc::new(NoLoginItem),
        desktop: Box::new(NoDesktop),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: clock.now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: clock.clone(),
        random: Box::new(One),
        marker_dir: None,
        monitors: vec![Box::new(monitor.clone())],
        suspend_wait: Duration::from_secs(10),
        notifier: notifier.boxed(),
        totp_clock: Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: Duration::from_secs(300),
        wifi,
        wifi_timeout,
        location: Box::new(location.clone()),
        history: agent::runtime::history_worker::HistoryDeps::none(),
        hotkeys: hotkeys::FakeHotkeys::new().boxed(),
        helper_setup: None,
    })
    .unwrap();
    Harness {
        ctl: Some(ctl),
        rx,
        clock,
        monitor,
        location,
        notifier,
        _dir: dir,
    }
}

impl Harness {
    fn handle(&mut self, msg: UiMsg) -> Control {
        let (now, wall) = (self.clock.now(), self.clock.wall());
        self.ctl.as_mut().unwrap().handle(msg, now, wall)
    }

    fn pump_until(&mut self, pred: impl Fn(&UiMsg) -> bool) {
        loop {
            let msg = self.rx.recv_timeout(WAIT).expect("no message within 10 s");
            let hit = pred(&msg);
            self.handle(msg);
            if hit {
                return;
            }
        }
    }

    fn pump_first_taken(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::FirstStateTaken { .. }));
    }

    fn pump_state(&mut self, want: &TunnelState) {
        let want = want.clone();
        self.pump_until(move |m| matches!(m, UiMsg::State(s) if *s == want));
    }

    fn pump_trust(&mut self, on: bool) {
        self.pump_until(move |m| matches!(m, UiMsg::TrustedNetwork(r) if r.on() == on));
    }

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

    /// An SSID change event, then the 2 s debounce.
    fn wifi_changed(&mut self) {
        self.monitor.emit(SystemEvent::WifiChanged);
        self.drain_quiet();
        self.clock.advance(Duration::from_secs(2));
    }

    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

fn connects(fake: &FakeHelper) -> usize {
    fake.of_kind("Connect")
        .iter()
        .filter(|f| matches!(decode_request(&f.raw).unwrap(), Request::Connect { .. }))
        .count()
}

fn authorized_home() -> Arc<FakeWifi> {
    FakeWifi::new(LocationAuth::Authorized, Some(HOME))
}

/// T13–T15 (AC3), T17: on a listed SSID, connect on launch and the policy start no connect, the
/// status says so; a manual connect works; the SSID is in no log line and no notice.
#[test]
fn launch_and_policy_held_manual_connect_works() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], false, true),
        authorized_home(),
        store(),
    );
    h.pump_first_taken();
    h.drain_quiet();
    assert_eq!(connects(&fake), 0, "no launch connect");
    assert_eq!(h.status(), STATUS);
    assert!(
        logs.text().contains("reason=\"trusted_network\""),
        "{}",
        logs.text()
    );

    // T15: the menu Connect still connects.
    fake.script(fake_helper::Script::Reply(Reply::Connecting {
        profile_id: id(),
    }));
    h.handle(UiMsg::Menu(format!("profile:{P1}")));
    fake.wait_for("Connect", 1);
    fake.publish(&Reply::StateChanged { state: connected() });
    h.pump_state(&connected());
    // T14: a drop starts no reconnect, the status shows the trusted network.
    fake.publish(&Reply::StateChanged { state: dropped(W) });
    h.pump_state(&dropped(W));
    h.clock.advance(Duration::from_secs(5));
    h.drain_quiet();
    assert_eq!(connects(&fake), 1);
    assert_eq!(h.status(), STATUS);
    h.shutdown();
    let text = logs.text();
    assert!(!text.contains(HOME), "{text}");
    for n in h.notifier.posts() {
        assert!(!format!("{n:?}").contains(HOME));
    }
    for t in h.notifier.titles() {
        assert!(!t.contains(HOME));
    }
}

/// T13 (AC3): the wake resume of a Tunnel suspended on a trusted network starts no connect.
#[test]
fn wake_resume_held() {
    let fake = FakeHelper::start(Some(connected()));
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], false, false),
        authorized_home(),
        store(),
    );
    h.pump_state(&connected());
    h.monitor.emit(SystemEvent::WillSleep);
    let suspended = TunnelState::Suspended {
        profile_id: id(),
        at: W,
    };
    fake.publish(&Reply::StateChanged {
        state: suspended.clone(),
    });
    h.pump_state(&suspended);
    h.monitor.emit(SystemEvent::DidWake);
    h.drain_quiet();
    h.clock.advance(Duration::from_secs(10));
    h.drain_quiet();
    assert_eq!(connects(&fake), 0);
    assert_eq!(h.status(), STATUS);
    h.shutdown();
}

/// T18, T20 (AC5): Denied / Restricted / an unknown status, or no SSID → not trusted: the drop
/// reconnects; the stored list is kept.
#[test]
fn not_authorized_or_no_ssid_not_trusted() {
    for (auth, ssid) in [
        (LocationAuth::Denied, Some(HOME)),
        (LocationAuth::Restricted, Some(HOME)),
        (LocationAuth::Unknown, Some(HOME)),
        (LocationAuth::Authorized, None),
    ] {
        let fake = FakeHelper::start(Some(connected()));
        let mut h = harness(
            fake.path(),
            trusted(&[HOME], false, false),
            FakeWifi::new(auth, ssid),
            store(),
        );
        h.pump_state(&connected());
        fake.publish(&Reply::StateChanged { state: dropped(W) });
        h.pump_state(&dropped(W));
        h.drain_quiet();
        h.clock.advance(Duration::from_secs(2));
        fake.wait_for("Connect", 1);
        assert_ne!(h.status(), STATUS);
        h.handle(UiMsg::Menu("settings".into()));
        let view = h.ctl.as_ref().unwrap().settings_view().unwrap();
        assert_eq!(view.trusted.rows, [HOME], "{auth:?}");
        assert_eq!(
            view.trusted.note.is_some(),
            auth.needs_note(),
            "{auth:?} {ssid:?}"
        );
        h.shutdown();
    }
}

/// T19 (AC5): Location revoked while running → untrusted after the event's debounce; the note
/// shows; the list is kept.
#[test]
fn revoked_while_running() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = authorized_home();
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], false, false),
        wifi.clone(),
        store(),
    );
    h.pump_first_taken();
    h.drain_quiet();
    assert_eq!(h.status(), STATUS);
    h.handle(UiMsg::Menu("settings".into()));
    wifi.set(LocationAuth::Denied, Some(HOME));
    h.wifi_changed();
    h.pump_trust(false);
    assert_eq!(h.status(), "Disconnected");
    let view = h.ctl.as_ref().unwrap().settings_view().unwrap();
    assert_eq!(
        view.trusted.note,
        Some("Needs Location access to see Wi-Fi names")
    );
    assert_eq!(view.trusted.rows, [HOME]);
    h.shutdown();
}

/// T16 (AC4): joining a listed SSID (Wi-Fi off → on) with a Tunnel up disconnects it (the
/// cookie deleted) only with `disconnect_on_trusted` on.
#[test]
fn disconnect_on_join() {
    for flag in [true, false] {
        let logs = ocui_test_support::capture_logs();
        let fake = FakeHelper::start(Some(connected()));
        let wifi = authorized_home();
        let creds = store();
        let mut h = harness(
            fake.path(),
            trusted(&[HOME], flag, false),
            wifi.clone(),
            creds.clone(),
        );
        h.pump_state(&connected());
        h.drain_quiet();
        // The first reading is not a join.
        assert!(fake.of_kind("Disconnect").is_empty());
        // Wi-Fi off, then on the trusted network again.
        wifi.set(LocationAuth::Authorized, None);
        h.wifi_changed();
        h.pump_trust(false);
        wifi.set(LocationAuth::Authorized, Some(HOME));
        h.wifi_changed();
        h.pump_trust(true);
        h.drain_quiet();
        h.shutdown();
        if flag {
            assert_eq!(fake.of_kind("Disconnect").len(), 1);
            assert_eq!(
                creds.get_cookie(id()).map(|_| ()),
                Err(CredentialError::NotFound)
            );
            assert!(logs.text().contains("event=\"trusted_disconnect\""));
        } else {
            assert!(fake.of_kind("Disconnect").is_empty());
            assert!(creds.get_cookie(id()).is_ok());
        }
        assert!(!logs.text().contains(HOME));
    }
}

/// T36 flow: a join with no Tunnel logs `no_tunnel`; with a click pending, `click_pending`.
#[test]
fn disconnect_skip_reasons() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = FakeWifi::new(LocationAuth::Authorized, None);
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], true, false),
        wifi.clone(),
        store(),
    );
    h.pump_first_taken();
    wifi.set(LocationAuth::Authorized, Some(HOME));
    h.wifi_changed();
    h.pump_trust(true);
    assert!(
        logs.text().contains("reason=\"no_tunnel\""),
        "{}",
        logs.text()
    );
    h.shutdown();

    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(connected()));
    fake.hold_replies();
    let wifi = FakeWifi::new(LocationAuth::Authorized, None);
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], true, false),
        wifi.clone(),
        store(),
    );
    h.pump_state(&connected());
    h.drain_quiet();
    // A Disconnect click in flight: the trusted Disconnect is skipped.
    h.handle(UiMsg::Menu(format!("profile:{P1}")));
    wifi.set(LocationAuth::Authorized, Some(HOME));
    h.wifi_changed();
    h.pump_trust(true);
    assert!(
        logs.text().contains("reason=\"click_pending\""),
        "{}",
        logs.text()
    );
    fake.release_replies();
    h.shutdown();
}

/// T41 (F1, r2 F2): after a wake, a "no Wi-Fi name" read within the grace keeps the verdict:
/// no untrusted report, no Disconnect; the verdict is still trusted (a drop then shows the
/// trusted status and starts no reconnect).
#[test]
fn wake_grace_keeps_verdict() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(connected()));
    let wifi = authorized_home();
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], true, false),
        wifi.clone(),
        store(),
    );
    h.pump_state(&connected());
    h.drain_quiet();
    h.monitor.emit(SystemEvent::DidWake);
    wifi.set(LocationAuth::Authorized, None);
    h.drain_quiet();
    h.clock.advance(Duration::from_secs(2));
    h.drain_quiet();
    wifi.set(LocationAuth::Authorized, Some(HOME));
    h.wifi_changed();
    h.drain_quiet();
    assert!(fake.of_kind("Disconnect").is_empty());
    assert!(wifi.calls() >= 3, "{}", wifi.calls());
    assert!(logs.text().contains("wifi_read_ignored"), "{}", logs.text());
    assert!(!logs.text().contains("trusted=false"), "{}", logs.text());
    fake.publish(&Reply::StateChanged { state: dropped(W) });
    h.pump_state(&dropped(W));
    h.clock.advance(Duration::from_secs(5));
    h.drain_quiet();
    assert_eq!(h.status(), STATUS);
    assert_eq!(connects(&fake), 0);
    h.shutdown();
}

/// T41 (F4, KL13): a start read that fails counts as untrusted: the launch connect runs.
#[test]
fn failed_start_read_launch_connects() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = authorized_home();
    wifi.set_gate(false);
    let mut h = harness_timeout(
        fake.path(),
        trusted(&[HOME], false, true),
        wifi.clone(),
        store(),
        Duration::from_millis(100),
    );
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    wifi.set_gate(true);
    h.shutdown();
}

/// T25, T24 (UI thread): a stalled read keeps the controller responsive; the driver logs
/// `timeout`, then `in_flight` for the next trigger without a new call; reads run on the
/// runtime's blocking pool, never the test (main) thread.
#[test]
fn stalled_read_keeps_ui() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = authorized_home();
    let mut h = harness_timeout(
        fake.path(),
        trusted(&[HOME], false, false),
        wifi.clone(),
        store(),
        Duration::from_millis(200),
    );
    h.pump_first_taken();
    h.drain_quiet();
    assert_eq!(h.status(), STATUS);
    wifi.set_gate(false);
    h.wifi_changed();
    // The main thread handles a menu click and a tick at once.
    let t = Instant::now();
    h.handle(UiMsg::Menu("settings".into()));
    h.handle(UiMsg::Tick);
    assert!(t.elapsed() < Duration::from_millis(100));
    h.drain_quiet();
    let calls = wifi.calls();
    h.wifi_changed();
    h.drain_quiet();
    assert_eq!(wifi.calls(), calls, "no new call while one is stuck");
    let text = logs.text();
    assert!(text.contains("kind=\"timeout\""), "{text}");
    assert!(text.contains("kind=\"in_flight\""), "{text}");
    // The verdict is kept.
    assert_eq!(h.status(), STATUS);
    let main = std::thread::current().name().unwrap_or("").to_owned();
    for name in wifi.threads() {
        assert_ne!(name, main);
    }
    wifi.set_gate(true);
    h.shutdown();
}

/// T3 (AC2): Location is never requested at launch; the first `+` asks once, a second `+`
/// doesn't; `Add current network` asks while not determined.
#[test]
fn permission_only_on_add() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = FakeWifi::new(LocationAuth::NotDetermined, None);
    let mut h = harness(fake.path(), trusted(&[], false, true), wifi, store());
    h.pump_first_taken();
    h.clock.advance(Duration::from_secs(10));
    h.drain_quiet();
    assert_eq!(h.location.requests.load(Ordering::SeqCst), 0);
    h.handle(UiMsg::Menu("settings".into()));
    h.drain_quiet();
    for name in ["Home", "Office"] {
        h.handle(UiMsg::Settings(SettingsMsg::Trusted(TrustedMsg::Edit(
            name.to_owned(),
        ))));
        h.handle(UiMsg::Settings(SettingsMsg::Trusted(TrustedMsg::Add)));
        h.pump_until(|m| matches!(m, UiMsg::AppSettingsDone(_)));
        h.drain_quiet();
    }
    assert_eq!(h.location.requests.load(Ordering::SeqCst), 1);
    h.handle(UiMsg::Settings(SettingsMsg::Trusted(
        TrustedMsg::AddCurrent,
    )));
    h.pump_until(|m| matches!(m, UiMsg::CurrentSsid(_)));
    assert_eq!(h.location.requests.load(Ordering::SeqCst), 2);
    let view = h.ctl.as_ref().unwrap().settings_view().unwrap();
    assert_eq!(view.trusted.rows, ["Home", "Office"]);
    assert_eq!(
        view.trusted.error.as_deref(),
        Some("Allow Location access to add the current network")
    );
    h.shutdown();
}

/// T21, T23: joining a trusted network while the policy waits stops it; a path change to the
/// trusted network is decided before its `NetworkChanged`.
#[test]
fn trusted_stops_waiting() {
    let fake = FakeHelper::start(Some(connected()));
    let wifi = FakeWifi::new(LocationAuth::Authorized, Some("Cafe"));
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], false, false),
        wifi.clone(),
        store(),
    );
    h.pump_state(&connected());
    h.monitor.emit(SystemEvent::Path(PathSample::from_globals(
        Some(("en0", Some("192.168.1.1"))),
        None,
    )));
    fake.publish(&Reply::StateChanged { state: dropped(W) });
    h.pump_state(&dropped(W));
    h.drain_quiet();
    assert!(h.status().starts_with("Reconnecting"), "{}", h.status());
    // The path changes to the trusted network: the read comes before `NetworkChanged`.
    wifi.set(LocationAuth::Authorized, Some(HOME));
    h.monitor.emit(SystemEvent::Path(PathSample::from_globals(
        Some(("en0", Some("10.0.0.1"))),
        None,
    )));
    h.drain_quiet();
    h.clock.advance(Duration::from_millis(1999));
    h.drain_quiet();
    h.clock.advance(Duration::from_millis(1));
    h.pump_trust(true);
    h.drain_quiet();
    h.clock.advance(Duration::from_secs(60));
    h.drain_quiet();
    assert_eq!(connects(&fake), 0);
    assert_eq!(h.status(), STATUS);
    h.shutdown();
}

/// T22 (§8): rapid SSID events debounce into one read 2 s after the first.
#[test]
fn trust_debounce() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = authorized_home();
    let mut h = harness(
        fake.path(),
        trusted(&[HOME], false, false),
        wifi.clone(),
        store(),
    );
    h.pump_first_taken();
    h.drain_quiet();
    let start = wifi.calls();
    for step in [0, 500, 1400] {
        h.clock.advance(Duration::from_millis(step));
        h.monitor.emit(SystemEvent::WifiChanged);
        h.drain_quiet();
    }
    h.clock.advance(Duration::from_millis(99));
    h.drain_quiet();
    assert_eq!(wifi.calls(), start, "no read before 2 s");
    h.clock.advance(Duration::from_millis(1));
    h.drain_quiet();
    assert_eq!(wifi.calls(), start + 1);
    h.shutdown();
}

/// The path sample of a network up on `en0`.
fn path_up() -> PathSample {
    PathSample::from_globals(Some(("en0", Some("192.168.1.1"))), None)
}

/// T16 (r2 F2): with a Tunnel up on the trusted network, `NetEvent::Lost` (no OS read) then
/// `Back` on the same network is a join: with `disconnect_on_trusted` on the fake Helper gets
/// one `Disconnect`; off, no `Disconnect` and no `Connect`. Only the network monitor moves.
#[test]
fn lost_back_join() {
    for flag in [true, false] {
        let fake = FakeHelper::start(Some(connected()));
        let wifi = authorized_home();
        let mut h = harness(
            fake.path(),
            trusted(&[HOME], flag, false),
            wifi.clone(),
            store(),
        );
        h.pump_state(&connected());
        h.monitor.emit(SystemEvent::Path(path_up()));
        h.drain_quiet();
        h.clock.advance(Duration::from_secs(3));
        h.drain_quiet();
        // Lost: no read; the verdict goes to "no Wi-Fi name".
        let reads = wifi.calls();
        wifi.set(LocationAuth::Authorized, None);
        h.monitor
            .emit(SystemEvent::Path(PathSample::from_globals(None, None)));
        h.drain_quiet();
        h.clock.advance(Duration::from_secs(3));
        h.pump_trust(false);
        h.drain_quiet();
        assert_eq!(wifi.calls(), reads, "Lost reads nothing");
        // Back on the trusted network: a read first, then the join.
        wifi.set(LocationAuth::Authorized, Some(HOME));
        h.monitor.emit(SystemEvent::Path(path_up()));
        h.drain_quiet();
        h.clock.advance(Duration::from_secs(3));
        h.pump_trust(true);
        h.drain_quiet();
        assert_eq!(wifi.calls(), reads + 1, "Back reads once");
        let want = usize::from(flag);
        assert_eq!(fake.of_kind("Disconnect").len(), want, "flag {flag}");
        assert_eq!(connects(&fake), 0, "flag {flag}");
        h.shutdown();
    }
}

/// T16 (r2 F2): A → a read that times out → A is no join: the failed read keeps the verdict
/// and the baseline, so `disconnect_on_trusted` sends no `Disconnect`.
#[test]
fn read_timeout_is_no_join() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(connected()));
    let wifi = authorized_home();
    let mut h = harness_timeout(
        fake.path(),
        trusted(&[HOME], true, false),
        wifi.clone(),
        store(),
        Duration::from_millis(200),
    );
    h.pump_state(&connected());
    h.drain_quiet();
    wifi.set_gate(false);
    h.wifi_changed();
    h.drain_quiet();
    assert!(logs.text().contains("kind=\"timeout\""), "{}", logs.text());
    // The stuck read ends; the next event reads A again.
    wifi.set_gate(true);
    h.drain_quiet();
    let reads = wifi.calls();
    h.wifi_changed();
    h.drain_quiet();
    assert_eq!(wifi.calls(), reads + 1);
    assert!(fake.of_kind("Disconnect").is_empty());
    assert!(
        !logs.text().contains("trusted_disconnect"),
        "{}",
        logs.text()
    );
    h.shutdown();
}

/// The Tunnel states a reconnect attempt's `Connect` can lead to before the join.
fn attempt_states() -> [TunnelState; 3] {
    [
        TunnelState::Connecting { profile_id: id() },
        TunnelState::AwaitingOtp { profile_id: id() },
        connected(),
    ]
}

/// T36 flow (r2 F1, the review's probe): a reconnect attempt sent its `Connect`; the Tunnel is
/// `Connecting` / `AwaitingOtp` / `Connected`; joining a trusted network with
/// `disconnect_on_trusted` on ends it (one `Disconnect`, `trusted_disconnect` logged, no skip
/// line); with the flag off no `Disconnect` is sent (Known limit 4). No second `Connect`.
#[test]
fn join_during_reconnect_attempt() {
    for flag in [true, false] {
        for state in attempt_states() {
            let logs = ocui_test_support::capture_logs();
            let fake = FakeHelper::start(Some(connected()));
            let wifi = FakeWifi::new(LocationAuth::Authorized, Some("Cafe"));
            let mut h = harness(
                fake.path(),
                trusted(&[HOME], flag, false),
                wifi.clone(),
                store(),
            );
            h.pump_state(&connected());
            h.drain_quiet();
            fake.script(fake_helper::Script::Reply(Reply::Connecting {
                profile_id: id(),
            }));
            fake.publish(&Reply::StateChanged { state: dropped(W) });
            h.pump_state(&dropped(W));
            h.drain_quiet();
            for _ in 0..30 {
                if connects(&fake) > 0 {
                    break;
                }
                h.clock.advance(Duration::from_secs(2));
                h.drain_quiet();
            }
            assert_eq!(connects(&fake), 1, "the attempt's Connect");
            fake.publish(&Reply::StateChanged {
                state: state.clone(),
            });
            h.pump_state(&state);
            h.drain_quiet();
            wifi.set(LocationAuth::Authorized, Some(HOME));
            h.wifi_changed();
            h.pump_trust(true);
            h.drain_quiet();
            let text = logs.text();
            if flag {
                assert_eq!(fake.of_kind("Disconnect").len(), 1, "{state:?}");
                assert!(
                    text.contains("event=\"trusted_disconnect\""),
                    "{state:?} {text}"
                );
                assert!(
                    !text.contains("trusted_disconnect_skipped"),
                    "{state:?} {text}"
                );
            } else {
                assert!(fake.of_kind("Disconnect").is_empty(), "{state:?}");
            }
            assert_eq!(connects(&fake), 1, "no second Connect {state:?}");
            assert!(!text.contains(HOME), "{text}");
            h.shutdown();
        }
    }
}
