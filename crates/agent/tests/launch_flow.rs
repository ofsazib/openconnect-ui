//! Task 022 T21–T26, T21b–T21d, T30, T32, T32b: connect on launch through the controller, the
//! Reconnect policy driver and a fake Helper, with an injected start time and a fake clock.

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
#[allow(dead_code, reason = "the support module is shared with trusted_flow")]
mod wifi;

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::reconnect::Clock;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop};
use fake_helper::{FakeHelper, Script};
use ocui_core::credentials::{CredentialStore, MemoryCredentialStore, Password};
use ocui_core::ipc::{
    ExitKind, ExitReason, Reply, Request, TunnelError, TunnelState, decode_request,
};
use ocui_core::launch::LAUNCH_DEADLINE;
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_core::reconnect::{Factor, RandomSource, ReconnectView};
use ocui_core::redact::SecretString;
use ocui_core::settings::AppSettings;
use ocui_core::settings_model::AppSnapshot;
use ocui_core::ui_model::{MenuId, QuitChoice};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const W: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(10);
/// How long a test watches for a frame that must not come.
const QUIET: Duration = Duration::from_millis(300);

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

/// The Server fingerprint the Profiles are pinned to (task 013: a pinned Profile's Connect
/// needs no probe).
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn profile(i: &str, name: &str, server: &str, auth: &str, pin: Option<&str>) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: server.into(),
        username: "u".into(),
        server_fingerprint: pin.map(Into::into),
        auth: Some(auth.into()),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

/// Work and Home, both signing in with `auth` and pinned to `pin`.
fn profiles_with(auth: &str, pin: Option<&str>) -> Vec<Profile> {
    vec![
        profile(P1, "Work", "vpn.example.com", auth, pin),
        profile(P2, "Home", "home.example.com", auth, pin),
    ]
}

fn profiles() -> Vec<Profile> {
    profiles_with("password", Some(PIN))
}

fn store() -> Arc<dyn CredentialStore> {
    let s = MemoryCredentialStore::default();
    for p in profiles() {
        let pw = Password::parse(SecretString::from("PLANTED-pw-022".to_owned())).unwrap();
        s.set(p.id(), p.fields().username(), &pw).unwrap();
    }
    Arc::new(s)
}

fn exited(i: &str, reason: ExitReason, at: u64) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason,
        at,
        was_connected: true,
    }
}

fn net() -> ExitReason {
    ExitReason::Exited {
        code_or_signal: ExitKind::Code(1),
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
    launcher: Arc<launcher::FakeLauncher>,
}

fn harness(socket: &Path, app: AppSettings) -> Harness {
    harness_over(socket, app, profiles())
}

/// [`harness`] over `list` (the credential store still holds a password for Work and Home).
fn harness_over(socket: &Path, app: AppSettings, list: Vec<Profile>) -> Harness {
    let fake_launcher = launcher::FakeLauncher::new();
    let (tx, rx) = mpsc::channel();
    let clock = FakeClock::new();
    let helper = HelperEndpoint::socket(socket.to_str().unwrap().parse().unwrap());
    let ctl = Controller::new(ControllerDeps {
        helper,
        profiles: list,
        profiles_unreadable: false,
        store: store(),
        profile_repo: Box::new(agent::runtime::settings_worker::UnavailableRepo),
        app_settings: AppSnapshot::of(app, None),
        settings_repo: Box::new(agent::runtime::settings_worker::UnavailableSettingsRepo(
            std::io::ErrorKind::NotFound,
        )),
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
        notifier: notifier::RecordingNotifier::new(notifier::Mode::Grant).boxed(),
        totp_clock: Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: fake_launcher.clone(),
        sso_deadline: Duration::from_secs(300),
        wifi: wifi::none(),
        wifi_timeout: std::time::Duration::from_secs(2),
        location: wifi::no_location(),
        history: agent::runtime::history_worker::HistoryDeps::none(),
        hotkeys: hotkeys::FakeHotkeys::new().boxed(),
        helper_setup: None,
    })
    .unwrap();
    Harness {
        ctl: Some(ctl),
        rx,
        clock,
        launcher: fake_launcher,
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

    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

fn on(i: &str) -> AppSettings {
    AppSettings::new(id(i), true)
}

/// The Profile ids of the `Connect` frames received so far.
fn connects(fake: &FakeHelper) -> Vec<ProfileId> {
    fake.of_kind("Connect")
        .iter()
        .map(|f| match decode_request(&f.raw).unwrap() {
            Request::Connect { profile, .. } => profile.profile().id(),
            other => panic!("not a Connect: {other:?}"),
        })
        .collect()
}

/// T21 (AC4, §13-3): `Idle` at start, Work default and on → exactly one `Connect`, for Work.
#[test]
fn connects_once_after_first_state() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), on(P1));
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    h.shutdown();
}

/// T21 probe: the Helper answers after 5 s (first answer still `first`, within 60 s).
#[test]
fn connects_when_helper_comes_up_within_60s() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helper.sock");
    let mut h = harness(&path, on(P1));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    h.clock.advance(Duration::from_secs(5));
    let fake = FakeHelper::start_at(&path, Some(TunnelState::Idle {}));
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    h.shutdown();
}

/// T21b (F3, §13-3): off, the D3 file (on without a default) and a dangling id → no Connect,
/// one skip line each.
#[test]
fn no_connect_when_off_or_no_default() {
    let rows = [
        ("off", AppSettings::new(id(P1), false)),
        ("no_default", AppSettings::default()),
        ("default_unknown", AppSettings::new(id(UNKNOWN), true)),
    ];
    for (tag, app) in rows {
        let logs = ocui_test_support::capture_logs();
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        let mut h = harness(fake.path(), app);
        h.pump_first_taken();
        h.drain_quiet();
        assert_eq!(connects(&fake), Vec::<ProfileId>::new(), "{tag}");
        let text = logs.text();
        let line = format!("reason=\"{tag}\"");
        assert_eq!(
            text.lines()
                .filter(|l| l.contains("launch_connect_skipped"))
                .count(),
            1,
            "{tag}: {text}"
        );
        assert!(text.contains(&line), "{tag}: {text}");
        h.shutdown();
    }
}

/// T22 (AC4): a Tunnel running at start → no launch Connect.
#[test]
fn no_connect_when_tunnel_running() {
    let states = [
        TunnelState::Connected {
            profile_id: id(P1),
            ip: "10.0.0.1".parse().unwrap(),
            since: W,
        },
        TunnelState::Connecting { profile_id: id(P2) },
        TunnelState::AwaitingOtp { profile_id: id(P1) },
        TunnelState::Disconnecting {},
    ];
    for state in states {
        let logs = ocui_test_support::capture_logs();
        let fake = FakeHelper::start(Some(state.clone()));
        let mut h = harness(fake.path(), on(P1));
        h.pump_first_taken();
        h.drain_quiet();
        assert_eq!(connects(&fake), Vec::<ProfileId>::new(), "{state:?}");
        assert!(
            logs.text().contains("reason=\"tunnel_running\""),
            "{state:?}: {}",
            logs.text()
        );
        h.shutdown();
    }
}

/// T23 (AC4, §9b): the policy resumes a recent drop → the only Connect is the policy's.
#[test]
fn no_connect_when_policy_resumes() {
    let fake = FakeHelper::start(Some(exited(P1, net(), W - 5)));
    let mut h = harness(fake.path(), on(P2));
    h.pump_first_taken();
    h.drain_quiet();
    assert_eq!(
        connects(&fake),
        Vec::<ProfileId>::new(),
        "no launch Connect"
    );
    // The policy's attempt after its 2 s delay is for the dropped Profile.
    h.clock.advance(Duration::from_secs(2));
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    h.shutdown();
}

/// T21c (F1): a policy that gave up at start is not resuming → one launch Connect
/// (`CertMismatch`: no password prompt).
#[test]
fn connects_after_policy_gave_up_at_start() {
    let pin = ocui_core::profile::Fingerprint::try_from(
        "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=",
    )
    .unwrap();
    let fake = FakeHelper::start(Some(exited(P1, ExitReason::CertMismatch { pin }, W - 5)));
    let mut h = harness(fake.path(), on(P1));
    h.pump_until(|m| matches!(m, UiMsg::Reconnect(Some(ReconnectView::GaveUp { .. }))));
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    h.shutdown();
}

/// T21c with task 012 merged: a policy that gave up at start on `AuthFailed` opens the password
/// prompt (012's third source); the launch connect is then refused (`not_idle`) and the
/// prompt's own `Connect` is the user's way on. No Connect is sent before the user answers.
#[test]
fn gave_up_auth_failed_at_start_opens_the_prompt() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(exited(P1, ExitReason::AuthFailed, W - 5)));
    let mut h = harness(fake.path(), on(P1));
    h.pump_first_taken();
    h.drain_quiet();
    assert!(h.ctl.as_ref().unwrap().prompt_view().is_some());
    assert_eq!(connects(&fake), Vec::<ProfileId>::new());
    assert!(
        logs.text().contains("reason=\"not_idle\""),
        "{}",
        logs.text()
    );
    h.shutdown();
}

/// T21d (N1): a user click between the first state and the verdict → only that click's
/// Connect; the launch logs `not_idle`.
#[test]
fn launch_refused_logs_not_idle() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), on(P1));
    // Handle the first state, hold back the verdict, click Home.
    let mut held = Vec::new();
    loop {
        let msg = h.rx.recv_timeout(WAIT).unwrap();
        let state = matches!(msg, UiMsg::State(_));
        if matches!(msg, UiMsg::FirstStateTaken { .. }) {
            held.push(msg);
        } else {
            h.handle(msg);
        }
        if state {
            break;
        }
    }
    h.handle(UiMsg::Menu(MenuId::Profile(id(P2)).to_string()));
    for msg in held {
        h.handle(msg);
    }
    h.pump_first_taken_if_pending();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P2)]);
    assert!(
        logs.text().contains("reason=\"not_idle\""),
        "{}",
        logs.text()
    );
    h.shutdown();
}

impl Harness {
    /// Handles messages until a `FirstStateTaken` was handled, unless one already was.
    fn pump_first_taken_if_pending(&mut self) {
        let end = Instant::now() + WAIT;
        while Instant::now() < end {
            match self.rx.recv_timeout(Duration::from_millis(50)) {
                Ok(msg) => {
                    let hit = matches!(msg, UiMsg::FirstStateTaken { .. });
                    self.handle(msg);
                    if hit {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    }
}

/// T24 (AC6, §13-5): no Helper for 60 s → status `Helper not running`; a Helper that answers
/// later gets no launch Connect.
#[test]
fn helper_silent_60s_no_connect() {
    let logs = ocui_test_support::capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helper.sock");
    let mut h = harness(&path, on(P1));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    assert_eq!(h.status(), "Helper not running");
    let deadline = h.ctl.as_ref().unwrap().next_deadline(h.clock.now());
    assert!(deadline.is_some_and(|d| d <= h.clock.now() + LAUNCH_DEADLINE));
    h.clock.advance(LAUNCH_DEADLINE + Duration::from_secs(1));
    h.handle(UiMsg::Tick);
    assert!(
        logs.text().contains("reason=\"helper_late\""),
        "{}",
        logs.text()
    );
    let fake = FakeHelper::start_at(&path, Some(TunnelState::Idle {}));
    h.pump_first_taken();
    h.drain_quiet();
    assert_eq!(connects(&fake), Vec::<ProfileId>::new());
    h.shutdown();
}

/// T25 (§8 two instances): `AlreadyConnected` to the launch Connect → no error, no second
/// Connect, no pending click.
#[test]
fn already_connected_reply_is_quiet() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    fake.script(Script::Reply(Reply::Refused {
        error: TunnelError::AlreadyConnected,
    }));
    let mut h = harness(fake.path(), on(P1));
    h.pump_first_taken();
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    assert!(!h.status().starts_with("Error"), "{}", h.status());
    let view = h.ctl.as_ref().unwrap().view(h.clock.now());
    assert_eq!(
        view.item(MenuId::Profile(id(P2))).map(|(e, _, _)| e),
        Some(true),
        "no click pending"
    );
    h.shutdown();
}

/// T26: settings changed before the verdict (no Default Profile) → no Connect.
#[test]
fn default_changed_before_verdict_skips() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), on(P1));
    let mut held = Vec::new();
    loop {
        let msg = h.rx.recv_timeout(WAIT).unwrap();
        if matches!(msg, UiMsg::FirstStateTaken { .. }) {
            held.push(msg);
            break;
        }
        h.handle(msg);
    }
    h.handle(UiMsg::AppSettingsDone(Box::new(AppSnapshot::of(
        AppSettings::default(),
        None,
    ))));
    for msg in held {
        h.handle(msg);
    }
    h.drain_quiet();
    assert_eq!(connects(&fake), Vec::<ProfileId>::new());
    assert!(
        logs.text().contains("reason=\"settings_changed\""),
        "{}",
        logs.text()
    );
    h.shutdown();
}

/// Quit before the verdict: the controller ends; no Connect.
#[test]
fn quit_before_verdict_no_connect() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), on(P1));
    loop {
        let msg = h.rx.recv_timeout(WAIT).unwrap();
        let state = matches!(msg, UiMsg::State(_));
        if !matches!(msg, UiMsg::FirstStateTaken { .. }) {
            h.handle(msg);
        }
        if state {
            break;
        }
    }
    assert_eq!(
        h.handle(UiMsg::Menu(MenuId::Quit.to_string())),
        Control::Exit(0)
    );
    h.shutdown();
    std::thread::sleep(QUIET);
    assert_eq!(connects(&fake), Vec::<ProfileId>::new());
}

/// T30: the launch lines carry the Profile id, never its name or server.
#[test]
fn launch_logs_ids_and_tags() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), on(P1));
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    let text = logs.text();
    let line = text
        .lines()
        .find(|l| l.contains("event=\"launch_connect\""))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains(P1), "{line}");
    for planted in ["Work", "vpn.example.com", "PLANTED-pw-022"] {
        assert!(!text.contains(planted), "{planted} in {text}");
    }
    h.shutdown();
}

/// Task 014 merge: a `Suspended` first state of a known Profile → the policy's wake run
/// resumes it; no launch Connect (the only Connect is the policy's, for that Profile).
#[test]
fn suspended_at_start_resumed_by_policy() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Suspended {
        profile_id: id(P1),
        at: W - 5,
    }));
    let mut h = harness(fake.path(), on(P2));
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    assert!(
        logs.text().contains("reason=\"policy_resuming\""),
        "{}",
        logs.text()
    );
    h.shutdown();
}

/// Task 014 merge: a `Suspended` first state of an unknown Profile → the policy stays idle;
/// the launch connects the Default Profile.
#[test]
fn suspended_unknown_profile_launch_connects() {
    let fake = FakeHelper::start(Some(TunnelState::Suspended {
        profile_id: id(UNKNOWN),
        at: W - 5,
    }));
    let mut h = harness(fake.path(), on(P1));
    h.pump_first_taken();
    fake.wait_for("Connect", 1);
    h.drain_quiet();
    assert_eq!(connects(&fake), [id(P1)]);
    h.shutdown();
}

/// T32 (§8 SSO at launch, task 020): a pinned SSO Default Profile at launch starts the browser
/// sign-in through the click path: the launcher is entered once, no `Connect` frame is sent
/// before a cookie, and the menu shows the sign-in status.
#[test]
fn sso_default_at_launch_starts_sign_in() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness_over(fake.path(), on(P1), profiles_with("sso", Some(PIN)));
    h.pump_first_taken();
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    h.drain_quiet();
    assert_eq!(h.launcher.entered_count(), 1);
    assert_eq!(h.status(), "Signing in to Work in your browser…");
    assert!(
        fake.of_kind("Connect").is_empty(),
        "no Connect before a cookie"
    );
    let text = logs.text();
    assert!(
        text.lines()
            .any(|l| l.contains("event=\"launch_connect\"") && l.contains(P1)),
        "{text}"
    );
    h.shutdown();
}

/// T32b (task 013): an unpinned Default Profile at launch probes first and opens the trust
/// dialog, as its click does; no `Connect` and no sign-in before the user trusts the pin
/// (rows: password, SSO).
#[test]
fn unpinned_default_at_launch_probes_first() {
    for auth in ["password", "sso"] {
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        fake.script(Script::Reply(Reply::Fingerprint {
            pin: ocui_core::profile::Fingerprint::try_from(PIN).unwrap(),
        }));
        let mut h = harness_over(fake.path(), on(P1), profiles_with(auth, None));
        h.pump_first_taken();
        h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
        h.drain_quiet();
        assert_eq!(fake.of_kind("ProbeFingerprint").len(), 1, "{auth}");
        assert!(fake.of_kind("Connect").is_empty(), "{auth}");
        assert_eq!(h.launcher.entered_count(), 0, "{auth}");
        assert!(
            matches!(
                h.ctl.as_ref().unwrap().trust_view(),
                Some(ocui_core::trust_model::TrustView::FirstUse { .. })
            ),
            "{auth}"
        );
        h.shutdown();
    }
}
