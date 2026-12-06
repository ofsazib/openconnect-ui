//! Task 024 T11a, T14–T18, T21–T25, T32, P7–P9, P12: the global hotkey through the controller,
//! with a fake hotkey port, a fake Helper, a fake clock and a real `settings.toml` in a temp dir.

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
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::reconnect::Clock;
use agent::runtime::settings_worker::{SettingsStoreRepo, UnavailableRepo};
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop};
use fake_helper::FakeHelper;
use hotkeys::{Call, FakeHotkeys};
use ocui_core::credentials::{CredentialStore, MemoryCredentialStore, Password, SessionCookie};
use ocui_core::hotkey::{HotkeyError, Shortcut};
use ocui_core::ipc::{Reply, TunnelState};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_core::reconnect::{Factor, RandomSource};
use ocui_core::redact::SecretString;
use ocui_core::settings::{AppSettings, SettingsStore};
use ocui_core::settings_model::{AppSnapshot, HotkeyMsg, SettingsMsg};
use ocui_core::trust::{LocationAuth, Ssid, TrustedList};
use ocui_core::ui_model::{MenuId, QuitChoice};
use wifi::{FakeLocation, FakeWifi};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const W: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_millis(300);
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const HOME: &str = "PlantedHomeNet-7f3a";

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

fn hk(text: &str) -> Shortcut {
    Shortcut::parse(text).unwrap()
}

/// `Work` as the Default Profile (no connect on launch) with `hotkey`.
fn with_default(hotkey: Option<&str>) -> AppSettings {
    AppSettings::new(id(), false).with_hotkey(hotkey.map(hk))
}

fn connected() -> TunnelState {
    TunnelState::Connected {
        profile_id: id(),
        ip: "10.0.0.1".parse().unwrap(),
        since: W,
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
    fn location(&self) -> ocui_core::login_item::AppLocation {
        ocui_core::login_item::AppLocation::NotBundled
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
    hotkeys: FakeHotkeys,
    dir: tempfile::TempDir,
}

fn harness(socket: &Path, app: AppSettings, wifi: Arc<FakeWifi>) -> Harness {
    harness_with(socket, app, wifi, FakeHotkeys::new())
}

fn harness_with(
    socket: &Path,
    app: AppSettings,
    wifi: Arc<FakeWifi>,
    hotkeys: FakeHotkeys,
) -> Harness {
    let store = store();
    let wifi_timeout = Duration::from_secs(2);
    let (tx, rx) = mpsc::channel();
    let clock = FakeClock::new();
    let notifier = notifier::RecordingNotifier::new(notifier::Mode::Grant);
    let location = FakeLocation::default();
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
        monitors: Vec::new(),
        suspend_wait: Duration::from_secs(10),
        notifier: notifier.boxed(),
        totp_clock: Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: Duration::from_secs(300),
        wifi,
        wifi_timeout,
        location: Box::new(location.clone()),
        history: agent::runtime::history_worker::HistoryDeps::none(),
        hotkeys: hotkeys.boxed(),
        helper_setup: None,
    })
    .unwrap();
    Harness {
        ctl: Some(ctl),
        rx,
        clock,
        hotkeys,
        dir,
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

    fn pump_app(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::AppSettingsDone(_)));
    }

    fn press(&mut self) -> Control {
        self.handle(UiMsg::HotkeyPressed)
    }

    fn tick(&mut self) {
        self.handle(UiMsg::Tick);
    }

    fn ctl(&self) -> &Controller {
        self.ctl.as_ref().unwrap()
    }

    fn hotkey_view(&self) -> ocui_core::settings_model::HotkeyView {
        self.ctl().settings_view().unwrap().hotkey
    }

    fn settings(&mut self, m: HotkeyMsg) {
        self.handle(UiMsg::Settings(SettingsMsg::Hotkey(m)));
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.path().join(ocui_core::settings::FILE_NAME)).unwrap()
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

    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

fn frames(fake: &FakeHelper, kind: &str) -> usize {
    fake.of_kind(kind).len()
}

fn trusted_home(app: AppSettings) -> AppSettings {
    app.with_trusted(TrustedList::new(vec![Ssid::parse(HOME).unwrap()]).unwrap())
}

const S1: &str = "ctrl+alt+cmd+KeyV";
const S2: &str = "ctrl+shift+KeyK";

/// T15 (AC2): a stored shortcut is registered at the first handled message, once.
#[test]
fn registers_at_launch() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    assert_eq!(h.hotkeys.calls(), []);
    h.tick();
    assert_eq!(h.hotkeys.calls(), [Call::Register(hk(S1))]);
    h.tick();
    assert_eq!(h.hotkeys.calls(), [Call::Register(hk(S1))]);
    // P11: none stored → nothing registered.
    let mut h2 = harness(fake.path(), with_default(None), wifi::none());
    h2.tick();
    assert_eq!(h2.hotkeys.calls(), []);
    h.shutdown();
    h2.shutdown();
}

/// T16 (AC2): a new snapshot re-registers; a cleared one unregisters; the same one does
/// nothing.
#[test]
fn reregisters_on_change_and_clear() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.tick();
    let snap =
        |s: Option<&str>| UiMsg::AppSettingsDone(Box::new(AppSnapshot::of(with_default(s), None)));
    h.handle(snap(Some(S2)));
    assert_eq!(
        h.hotkeys.calls(),
        [
            Call::Register(hk(S1)),
            Call::Unregister,
            Call::Register(hk(S2))
        ]
    );
    h.handle(snap(Some(S2)));
    assert_eq!(h.hotkeys.calls().len(), 3);
    h.handle(snap(None));
    assert_eq!(h.hotkeys.calls()[3..], [Call::Unregister]);
    h.tick();
    assert_eq!(h.hotkeys.calls().len(), 4);
    h.shutdown();
    // Nothing registered → shutdown unregisters nothing.
    assert_eq!(h.hotkeys.calls().len(), 4);
}

/// T17 (AC2): a failed registration is logged and shown in Settings as unavailable; a new
/// shortcut that registers clears it.
#[test]
fn failed_registration_shows_unavailable() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let hotkeys = FakeHotkeys::new();
    hotkeys.fail(hk(S1));
    let mut h = harness_with(fake.path(), with_default(Some(S1)), wifi::none(), hotkeys);
    h.tick();
    assert!(
        logs.text().contains("hotkey_register_failed"),
        "{}",
        logs.text()
    );
    h.handle(UiMsg::Menu(MenuId::Settings.to_string()));
    assert_eq!(
        h.hotkey_view().message.as_deref(),
        Some("Shortcut unavailable — choose another")
    );
    // No retry while nothing changes.
    h.tick();
    assert_eq!(h.hotkeys.calls(), [Call::Register(hk(S1))]);
    h.handle(UiMsg::AppSettingsDone(Box::new(AppSnapshot::of(
        with_default(Some(S2)),
        None,
    ))));
    assert_eq!(h.hotkey_view().message, None);
    // A failed registration is not "registered": no Unregister before the new one.
    assert_eq!(
        h.hotkeys.calls(),
        [Call::Register(hk(S1)), Call::Register(hk(S2))]
    );
    h.shutdown();
}

/// T18 (AC2): shutdown unregisters the shortcut.
#[test]
fn shutdown_unregisters() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.tick();
    let hotkeys = h.hotkeys.clone();
    h.shutdown();
    assert_eq!(hotkeys.calls().last(), Some(&Call::Unregister));
}

/// T32 (PF3): a refused unregister still lets the new shortcut register.
#[test]
fn unregister_failure_still_registers_new() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.tick();
    h.hotkeys.fail_unregister(true);
    h.handle(UiMsg::AppSettingsDone(Box::new(AppSnapshot::of(
        with_default(Some(S2)),
        None,
    ))));
    assert_eq!(h.hotkeys.calls().last(), Some(&Call::Register(hk(S2))));
    h.handle(UiMsg::Menu(MenuId::Settings.to_string()));
    assert_eq!(h.hotkey_view().message, None);
    h.hotkeys.fail_unregister(false);
    h.shutdown();
}

/// T14 (AC4): three presses in one second → one action per 500 ms.
#[test]
fn three_presses_in_one_second() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), AppSettings::default(), wifi::none());
    for _ in 0..3 {
        h.press();
        h.clock.advance(Duration::from_millis(200));
    }
    let text = logs.text();
    assert_eq!(text.matches("hotkey_pressed").count(), 1, "{text}");
    assert_eq!(text.matches("hotkey_debounced").count(), 2, "{text}");
    // 600 ms after the first accepted press: accepted.
    h.press();
    assert_eq!(logs.text().matches("hotkey_pressed").count(), 2);
    assert!(logs.text().contains("action=\"no_default\""));
    h.shutdown();
}

/// T23 (AC3): a press connects the Default Profile; a later press disconnects it.
#[test]
fn press_connects_then_disconnects() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.pump_first_taken();
    h.press();
    fake.wait_for("Connect", 1);
    fake.publish(&Reply::StateChanged { state: connected() });
    h.pump_state(&connected());
    h.drain_quiet();
    h.clock.advance(Duration::from_millis(600));
    h.press();
    fake.wait_for("Disconnect", 1);
    assert_eq!(frames(&fake, "Connect"), 1);
    h.shutdown();
}

/// T11a (PF1): a press while the Helper waits for a code (the code dialog open) disconnects.
#[test]
fn press_during_code_dialog_disconnects() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(None), wifi::none());
    h.pump_first_taken();
    let waiting = TunnelState::AwaitingOtp { profile_id: id() };
    fake.publish(&Reply::StateChanged {
        state: waiting.clone(),
    });
    h.pump_state(&waiting);
    h.handle(UiMsg::OtpRequested {
        profile_id: id(),
        label: ocui_core::ipc::OtpLabel::from_line(b"Code: ").unwrap(),
    });
    // No TOTP secret stored: the automatic answer gives up and the dialog opens.
    if h.ctl().otp_view(h.clock.now()).is_none() {
        h.pump_until(|m| matches!(m, UiMsg::TotpDone { .. }));
    }
    assert!(
        h.ctl().otp_view(h.clock.now()).is_some(),
        "the dialog is open"
    );
    h.press();
    fake.wait_for("Disconnect", 1);
    h.shutdown();
}

/// T24 (§2): on a Trusted network the hotkey connects like a manual connect.
#[test]
fn press_on_trusted_network_connects() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let wifi = FakeWifi::new(LocationAuth::Authorized, Some(HOME));
    let mut h = harness(fake.path(), trusted_home(with_default(None)), wifi);
    h.pump_first_taken();
    h.drain_quiet();
    assert!(
        h.ctl()
            .view(h.clock.now())
            .status
            .starts_with("On trusted network"),
        "{}",
        h.ctl().view(h.clock.now()).status
    );
    assert_eq!(frames(&fake, "Connect"), 0);
    h.press();
    fake.wait_for("Connect", 1);
    h.shutdown();
}

/// T25: a second press while the first press's connect is in flight starts nothing.
#[test]
fn press_while_connect_in_flight() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(None), wifi::none());
    h.pump_first_taken();
    h.press();
    fake.wait_for("Connect", 1);
    h.clock.advance(Duration::from_millis(600));
    h.press();
    h.drain_quiet();
    assert_eq!(frames(&fake, "Connect"), 1);
    assert!(
        logs.text().contains("reason=\"click_pending\""),
        "{}",
        logs.text()
    );
    h.shutdown();
}

/// T21 (§8-2): a press while the recorder records is recorded, not executed.
#[test]
fn press_while_recording_is_recorded() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.pump_first_taken();
    h.handle(UiMsg::Menu(MenuId::Settings.to_string()));
    h.settings(HotkeyMsg::Record);
    assert!(h.ctl().hotkey_recording());
    assert_eq!(
        h.hotkeys.calls(),
        [Call::Register(hk(S1)), Call::Unregister]
    );
    h.press();
    assert_eq!(h.hotkeys.calls()[2], Call::Probe(hk(S1)));
    h.pump_app();
    assert!(!h.ctl().hotkey_recording());
    // Re-registered after recording.
    assert_eq!(h.hotkeys.calls().last(), Some(&Call::Register(hk(S1))));
    h.drain_quiet();
    assert_eq!(frames(&fake, "Connect"), 0);
    h.shutdown();
}

/// T22 (D4): a shortcut the probe refuses is not saved; the message shows; recording goes on.
#[test]
fn taken_shortcut_is_not_saved() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let hotkeys = FakeHotkeys::new();
    hotkeys.fail(hk(S2));
    let mut h = harness_with(fake.path(), with_default(Some(S1)), wifi::none(), hotkeys);
    h.tick();
    let before = h.file();
    h.handle(UiMsg::Menu(MenuId::Settings.to_string()));
    h.settings(HotkeyMsg::Record);
    let s2 = hk(S2);
    h.settings(HotkeyMsg::Key(ocui_core::hotkey::RecordInput::Combo {
        mods: s2.mods(),
        key: s2.key(),
    }));
    assert_eq!(h.hotkeys.calls().last(), Some(&Call::Probe(s2)));
    assert_eq!(
        h.hotkey_view().message.as_deref(),
        Some("Shortcut unavailable — choose another")
    );
    assert!(h.ctl().hotkey_recording());
    h.drain_quiet();
    assert_eq!(h.file(), before);
    // A shortcut the probe accepts is saved and registered.
    let s3 = hk("alt+cmd+KeyJ");
    h.settings(HotkeyMsg::Key(ocui_core::hotkey::RecordInput::Combo {
        mods: s3.mods(),
        key: s3.key(),
    }));
    h.pump_app();
    assert!(
        h.file().contains("toggle_hotkey = \"alt+cmd+KeyJ\""),
        "{}",
        h.file()
    );
    assert_eq!(h.hotkeys.calls().last(), Some(&Call::Register(s3)));
    let _ = HotkeyError::Unavailable;
    h.shutdown();
}

/// P7 / P8: a snapshot during recording keeps registration off; closing the window
/// re-registers the stored shortcut.
#[test]
fn close_while_recording_reregisters() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.tick();
    h.handle(UiMsg::Menu(MenuId::Settings.to_string()));
    h.settings(HotkeyMsg::Record);
    h.handle(UiMsg::AppSettingsDone(Box::new(AppSnapshot::of(
        with_default(Some(S2)),
        None,
    ))));
    assert!(h.ctl().hotkey_recording());
    assert_eq!(h.hotkeys.calls().last(), Some(&Call::Unregister));
    h.handle(UiMsg::Settings(SettingsMsg::CloseRequested));
    assert!(!h.ctl().hotkey_recording());
    assert_eq!(h.hotkeys.calls().last(), Some(&Call::Register(hk(S2))));
    h.shutdown();
}

/// P9: a failed registration at launch is tried again when recording ends.
#[test]
fn retry_after_recording() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let hotkeys = FakeHotkeys::new();
    hotkeys.fail(hk(S1));
    let mut h = harness_with(fake.path(), with_default(Some(S1)), wifi::none(), hotkeys);
    h.tick();
    h.handle(UiMsg::Menu(MenuId::Settings.to_string()));
    h.settings(HotkeyMsg::Record);
    h.settings(HotkeyMsg::Key(ocui_core::hotkey::RecordInput::Escape));
    assert_eq!(
        h.hotkeys.calls(),
        [Call::Register(hk(S1)), Call::Register(hk(S1))]
    );
    h.shutdown();
}

/// P12 (§8-1): deleting the Default Profile keeps the registration; a press shows the note.
#[test]
fn default_deleted_keeps_registration() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), with_default(Some(S1)), wifi::none());
    h.pump_first_taken();
    h.handle(UiMsg::AppSettingsDone(Box::new(AppSnapshot::of(
        AppSettings::default().with_hotkey(Some(hk(S1))),
        None,
    ))));
    assert_eq!(h.hotkeys.calls(), [Call::Register(hk(S1))]);
    h.press();
    let view = h.ctl().view(h.clock.now());
    assert_eq!(
        view.item(MenuId::HotkeyNote),
        Some((false, false, "No default Profile"))
    );
    h.drain_quiet();
    assert_eq!(frames(&fake, "Connect"), 0);
    h.shutdown();
}
