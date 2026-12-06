//! Task 009 T28–T41 and T46 (controller part): the menu's controller against a fake Helper, a
//! fake credential store and a fake `Desktop`, driven message by message on the test thread.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
mod fake_helper;
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/launcher.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with reconnect_flow, which uses the rest"
)]
mod launcher;
#[path = "support/notifier.rs"]
mod notifier;
#[path = "support/wifi.rs"]
#[allow(dead_code, reason = "the support module is shared with trusted_flow")]
mod wifi;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, wall_now};
use fake_helper::{FakeHelper, Script};
use notifier::{Mode, RecordingNotifier};
use ocui_core::control::ActivateTarget;
use ocui_core::credentials::{
    CredentialError, CredentialStore, MemoryCredentialStore, Password, PasswordRule, SessionCookie,
};
use ocui_core::instance::NoAnswer;
use ocui_core::ipc::{
    ExitReason, IpcError, Reply, Request, Secret, TunnelError, TunnelState, UnavailableReason,
    decode_request,
};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput, Username};
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::ui_model::QuitChoice;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const PW: &str = "PLANTED-pw-009";
const WAIT: Duration = Duration::from_secs(10);
/// How long a test watches for a message that must not come.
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

fn pw(s: &str) -> Password {
    Password::parse(SecretString::from(s.to_owned())).unwrap()
}

fn cookie(s: &str) -> SessionCookie {
    SessionCookie::from_bytes(s.as_bytes()).unwrap()
}

fn connected(i: &str, ip: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: ip.parse().unwrap(),
        since: wall_now(),
    }
}

fn menu(item: &str) -> UiMsg {
    UiMsg::Menu(item.to_owned())
}

fn pid(i: &str) -> String {
    format!("profile:{i}")
}

/// A gate a store call waits on; `entered` tells the test the call is waiting.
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
        while *n == 0 {
            n = self.entered_cv.wait_timeout(n, WAIT).unwrap().0;
        }
    }
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

/// A memory store whose `get` can fail with an error or wait on a gate.
#[derive(Default)]
struct TestStore {
    inner: MemoryCredentialStore,
    get_error: Option<CredentialError>,
    gate: Option<Arc<Gate>>,
}

impl CredentialStore for TestStore {
    fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
        ocui_core::credentials::has_password_by_get(self, i, u)
    }
    fn get(&self, i: ProfileId, u: &Username) -> Result<Password, CredentialError> {
        if let Some(g) = &self.gate {
            g.pass();
        }
        if let Some(e) = self.get_error {
            return Err(e);
        }
        self.inner.get(i, u)
    }
    fn set(&self, i: ProfileId, u: &Username, p: &Password) -> Result<(), CredentialError> {
        self.inner.set(i, u, p)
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

impl TestStore {
    fn with_password(p: &Profile, password: &str) -> Self {
        let s = Self::default();
        s.inner
            .set(p.id(), p.fields().username(), &pw(password))
            .unwrap();
        s
    }
}

#[derive(Clone, Default)]
struct FakeDesktop {
    answers: Arc<Mutex<VecDeque<QuitChoice>>>,
    asked: Arc<Mutex<usize>>,
    opened: Arc<Mutex<Vec<PathBuf>>>,
}

impl Desktop for FakeDesktop {
    fn app_in_front(&self) -> bool {
        true
    }
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
    fn ask_quit(&self) -> QuitChoice {
        *self.asked.lock().unwrap() += 1;
        self.answers.lock().unwrap().pop_front().unwrap()
    }
    fn open_folder(&self, dir: &Path) -> bool {
        self.opened.lock().unwrap().push(dir.to_owned());
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// A login item the menu tests never touch (no Settings window opens its worker's calls).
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
    t0: Instant,
    desktop: FakeDesktop,
    notifier: RecordingNotifier,
}

fn socket_of(path: &Path) -> HelperEndpoint {
    HelperEndpoint::socket(path.to_str().unwrap().parse().unwrap())
}

fn harness(
    socket: &Path,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    log_dir: Option<PathBuf>,
) -> Harness {
    harness_notified(socket, profiles, store, log_dir, Mode::Grant)
}

fn harness_notified(
    socket: &Path,
    profiles: Vec<Profile>,
    store: Arc<dyn CredentialStore>,
    log_dir: Option<PathBuf>,
    mode: Mode,
) -> Harness {
    let notifier = RecordingNotifier::new(mode);
    let (tx, rx) = mpsc::channel();
    let desktop = FakeDesktop::default();
    let t0 = Instant::now();
    let ctl = Controller::new(ControllerDeps {
        helper: socket_of(socket),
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
        login_item: Arc::new(NoLoginItem),
        desktop: Box::new(desktop.clone()),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir,
        now: t0,
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: agent::runtime::reconnect::SystemClock,
        random: Box::new(agent::runtime::reconnect::StdRandom::new()),
        marker_dir: None,
        monitors: Vec::new(),
        suspend_wait: Duration::from_secs(10),
        notifier: notifier.boxed(),
        totp_clock: std::sync::Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: std::time::Duration::from_secs(300),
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
        t0,
        desktop,
        notifier,
    }
}

impl Harness {
    fn ctl(&mut self) -> &mut Controller {
        self.ctl.as_mut().unwrap()
    }

    fn handle(&mut self, msg: UiMsg) -> Control {
        self.ctl().handle(msg, Instant::now(), wall_now())
    }

    /// Feeds worker messages to the controller until one matches `pred`; returns its control.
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

    fn pump_state(&mut self) -> Control {
        self.pump_until(|m| matches!(m, UiMsg::State(_)))
    }

    /// Feeds worker messages until the fake notifier holds `n` posts.
    fn pump_posts(&mut self, n: usize) {
        while self.notifier.posts().len() < n {
            let msg = self
                .rx
                .recv_timeout(WAIT)
                .expect("no worker message within 10 s");
            self.handle(msg);
        }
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

    fn pump_outcome(&mut self) -> Control {
        self.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)))
    }

    fn status(&self) -> String {
        self.ctl.as_ref().unwrap().view(Instant::now()).status
    }

    fn item(&self, item: &str) -> Option<(bool, bool, String)> {
        let id = ocui_core::ui_model::MenuId::parse(item).unwrap();
        self.ctl
            .as_ref()
            .unwrap()
            .view(Instant::now())
            .item(id)
            .map(|(e, c, l)| (e, c, l.to_owned()))
    }

    /// Stops the workers; every queued keeper message is applied when it returns.
    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

/// T28: an idle click sends exactly one `Connect` with that Profile and its password.
#[test]
fn idle_click_sends_one_connect_with_password() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    assert_eq!(h.handle(menu(&pid(P1))), Control::Continue);
    let frames = fake.wait_for("Connect", 1);
    h.pump_outcome();
    h.shutdown();
    assert_eq!(fake.of_kind("Connect").len(), 1);
    match decode_request(&frames[0].raw).unwrap() {
        Request::Connect {
            profile,
            secret: Secret::Password(got),
        } => {
            assert_eq!(profile.profile().id(), id(P1));
            assert_eq!(got.expose_secret(), PW);
        }
        other => panic!("not a password Connect: {other:?}"),
    }
}

/// T34 (task 025, sibling) and T29 (task 026): the `Connect` frame carries the stored Profile's
/// routing and DNS, raw on the wire and decoded.
#[test]
fn connect_frame_carries_routing_and_dns() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        server_fingerprint: Some(PIN.into()),
        routing: ocui_core::profile::RoutingInput {
            mode: Some("only".into()),
            include: vec!["10.0.0.0/8".into(), "2001:db8::/32".into()],
            extra: vec!["172.16.0.0/12".into()],
        },
        dns: ocui_core::profile::DnsInput {
            mode: Some("custom".into()),
            servers: vec!["9.9.9.9".into(), "2620:FE::FE".into()],
            search_domains: vec!["Corp.Example".into()],
        },
        ..ProfileInput::default()
    })
    .unwrap();
    let p = Profile::new(id(P1), fields);
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    assert_eq!(h.handle(menu(&pid(P1))), Control::Continue);
    let frames = fake.wait_for("Connect", 1);
    h.pump_outcome();
    h.shutdown();
    let raw: serde_json::Value = serde_json::from_slice(&frames[0].raw).unwrap();
    assert_eq!(
        raw["profile"]["routing"],
        serde_json::json!({
            "mode": "only",
            "include": ["10.0.0.0/8", "2001:db8::/32"],
            "extra": ["172.16.0.0/12"]
        })
    );
    let Request::Connect { profile, .. } = decode_request(&frames[0].raw).unwrap() else {
        panic!("not a Connect")
    };
    assert_eq!(profile.profile().fields().routing(), p.fields().routing());
    assert_eq!(
        raw["profile"]["dns"],
        serde_json::json!({
            "mode": "custom",
            "servers": ["9.9.9.9", "2620:fe::fe"],
            "search_domains": ["corp.example"]
        })
    );
    assert_eq!(profile.profile().fields().dns(), p.fields().dns());
}

/// T29 (changed by task 012 T56): no saved password → no frame; the password prompt opens and
/// the status line keeps its text.
#[test]
fn no_saved_password_sends_nothing() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    assert_eq!(h.status(), "Disconnected");
    assert!(h.ctl().prompt_view().is_some());
    h.shutdown();
    assert!(fake.of_kind("Connect").is_empty());
}

/// T30: Keychain errors → their notices, no frame.
#[test]
fn keychain_errors_show_notices() {
    let rows = [
        (CredentialError::Locked, "Keychain locked"),
        (CredentialError::AccessDenied, "Keychain access denied"),
        (CredentialError::Other(-1), "Keychain error"),
        (
            CredentialError::InvalidInput(PasswordRule::Empty),
            "Keychain error",
        ),
    ];
    for (err, text) in rows {
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        let store = TestStore {
            get_error: Some(err),
            ..TestStore::default()
        };
        let mut h = harness(fake.path(), vec![work()], Arc::new(store), None);
        h.pump_state();
        h.handle(menu(&pid(P1)));
        h.pump_outcome();
        assert_eq!(h.status(), text, "{err:?}");
        h.shutdown();
        assert!(fake.of_kind("Connect").is_empty(), "{err:?}");
    }
}

/// T31 (Guard 3): a second click while the first one's Keychain read is in progress sends
/// nothing more.
#[test]
fn double_click_sends_one_connect() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = TestStore {
        gate: Some(Arc::clone(&gate)),
        ..TestStore::with_password(&p, PW)
    };
    let mut h = harness(fake.path(), vec![p], Arc::new(store), None);
    h.pump_state();
    h.handle(menu(&pid(P1)));
    gate.wait_entered();
    h.handle(menu(&pid(P1)));
    assert_eq!(h.item(&pid(P1)), Some((false, false, "Work".into())));
    gate.open();
    fake.wait_for("Connect", 1);
    h.pump_outcome();
    h.shutdown();
    assert_eq!(fake.of_kind("Connect").len(), 1);
}

/// T32: clicking the active Profile sends `Disconnect` and deletes its cookie.
#[test]
fn active_click_sends_disconnect_and_deletes_cookie() {
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let store = Arc::new(TestStore::default());
    store.inner.set_cookie(id(P1), &cookie("ck")).unwrap();
    let mut h = harness(fake.path(), vec![work()], store.clone(), None);
    h.pump_state();
    assert_eq!(
        h.item(&pid(P1)),
        Some((true, true, "Disconnect Work".into()))
    );
    h.handle(menu(&pid(P1)));
    fake.wait_for("Disconnect", 1);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    h.shutdown();
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
    assert_eq!(
        store.inner.get_cookie(id(P1)),
        Err(CredentialError::NotFound)
    );
}

/// T33: the Helper is `Connected` before the Agent starts → the first rendered state is active
/// with the IP.
#[test]
fn reattach_first_render_is_active_with_ip() {
    let fake = FakeHelper::start(Some(connected(P1, "10.1.2.3")));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    let t0 = h.t0;
    assert!(!h.ctl().tray_due(t0));
    h.pump_state();
    assert!(h.ctl().tray_due(Instant::now()));
    assert_eq!(h.status(), "Work · 10.1.2.3 · up 0m");
    assert_eq!(
        h.item(&pid(P1)),
        Some((true, true, "Disconnect Work".into()))
    );
    h.shutdown();
}

/// T34: no Helper → `Helper not running`, items disabled; it starts → recovers.
#[test]
fn helper_down_then_up_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helper.sock");
    let mut h = harness(&path, vec![work()], Arc::new(TestStore::default()), None);
    h.pump_until(|m| *m == UiMsg::HelperDown);
    assert_eq!(h.status(), "Helper not running");
    assert_eq!(h.item(&pid(P1)), Some((false, false, "Work".into())));
    let _fake = FakeHelper::start_at(&path, Some(TunnelState::Idle {}));
    h.pump_state();
    assert_eq!(h.status(), "Disconnected");
    assert_eq!(h.item(&pid(P1)), Some((true, false, "Work".into())));
    h.shutdown();
}

/// T35 (AC7, F6): each Quit case: exit code, frames, and the cookie after shutdown.
#[test]
fn quit_cases_exit_codes_and_frames() {
    let setup = |initial: TunnelState, answers: &[QuitChoice]| {
        let fake = FakeHelper::start(Some(initial));
        let store = Arc::new(TestStore::default());
        store.inner.set_cookie(id(P1), &cookie("ck")).unwrap();
        let mut h = harness(fake.path(), vec![work()], store.clone(), None);
        h.desktop.answers.lock().unwrap().extend(answers);
        h.pump_state();
        (fake, store, h)
    };
    let cookie_left = |s: &TestStore| s.inner.get_cookie(id(P1)).is_ok();

    // No Tunnel: exit 0, no question, no frame, the cookie stays.
    let (fake, store, mut h) = setup(TunnelState::Idle {}, &[]);
    assert_eq!(h.handle(menu("quit")), Control::Exit(0));
    assert_eq!(*h.desktop.asked.lock().unwrap(), 0);
    h.shutdown();
    assert!(fake.of_kind("Disconnect").is_empty());
    assert!(cookie_left(&store));

    // Disconnect and Quit, then `Idle` (and, in a second run, `Exited`).
    for end in [
        TunnelState::Idle {},
        TunnelState::Exited {
            profile_id: id(P1),
            reason: ExitReason::AuthFailed,
            at: 0,
            was_connected: false,
        },
    ] {
        let (fake, store, mut h) =
            setup(connected(P1, "10.0.0.1"), &[QuitChoice::DisconnectAndQuit]);
        assert_eq!(h.handle(menu("quit")), Control::Continue);
        fake.wait_for("Disconnect", 1);
        fake.publish(&Reply::StateChanged { state: end.clone() });
        assert_eq!(h.pump_state(), Control::Exit(0), "{end:?}");
        h.shutdown();
        assert_eq!(fake.of_kind("Disconnect").len(), 1);
        assert!(!cookie_left(&store), "{end:?}");
    }

    // Disconnect and Quit, `Idle` never comes: exit 0 at +20 s with a warning.
    let logs = ocui_test_support::capture_logs();
    let (fake, store, mut h) = setup(connected(P1, "10.0.0.1"), &[QuitChoice::DisconnectAndQuit]);
    let t = Instant::now();
    assert_eq!(
        h.ctl().handle(menu("quit"), t, wall_now()),
        Control::Continue
    );
    fake.wait_for("Disconnect", 1);
    let tick = |h: &mut Harness, ms| {
        h.ctl()
            .handle(UiMsg::Tick, t + Duration::from_millis(ms), wall_now())
    };
    assert_eq!(tick(&mut h, 19_999), Control::Continue);
    assert_eq!(tick(&mut h, 20_000), Control::Exit(0));
    assert!(logs.text().contains("quit_wait_timeout"), "{}", logs.text());
    h.shutdown();
    assert!(!cookie_left(&store));
    drop(logs);

    // Quit and Keep VPN Running: exit 0, no Disconnect, the cookie stays.
    let (fake, store, mut h) = setup(connected(P1, "10.0.0.1"), &[QuitChoice::KeepRunning]);
    assert_eq!(h.handle(menu("quit")), Control::Exit(0));
    h.shutdown();
    assert!(fake.of_kind("Disconnect").is_empty());
    assert!(cookie_left(&store));

    // Cancel: keeps running, no frame.
    let (fake, store, mut h) = setup(connected(P1, "10.0.0.1"), &[QuitChoice::Cancel]);
    assert_eq!(h.handle(menu("quit")), Control::Continue);
    assert_eq!(*h.desktop.asked.lock().unwrap(), 1);
    h.shutdown();
    assert!(fake.of_kind("Disconnect").is_empty());
    assert!(cookie_left(&store));
}

/// A frame of `body` (4-byte big-endian length, then the body).
fn control_frame(body: &[u8]) -> Vec<u8> {
    let mut f = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    f.extend_from_slice(body);
    f
}

/// One reply body from `s`, or `None` at end of file.
fn control_reply(s: &mut std::os::unix::net::UnixStream) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut hdr = [0u8; 4];
    s.read_exact(&mut hdr).ok()?;
    let mut body = vec![0u8; u32::from_be_bytes(hdr) as usize];
    s.read_exact(&mut body).ok()?;
    Some(body)
}

/// A control connection that already said `Hello` (and read its answer).
fn hello_client(path: &Path) -> std::os::unix::net::UnixStream {
    use std::io::Write;
    let mut s = std::os::unix::net::UnixStream::connect(path).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    s.write_all(&control_frame(br#"{"type":"Hello","version":1}"#))
        .unwrap();
    assert_eq!(
        control_reply(&mut s).as_deref(),
        Some(&br#"{"type":"Hello","version":1}"#[..])
    );
    s
}

/// The second launch's real hand-over client against `data`'s socket.
fn hand_over(data: &Path, what: ActivateTarget) -> Result<(), NoAnswer> {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(agent::runtime::handover::exchange(
        &data.join("agent.sock"),
        nix::unistd::geteuid().as_raw(),
        what,
    ))
}

/// A short data directory (the socket path stays under 104 bytes).
fn short_data_dir() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix("oc")
        .tempdir_in("/tmp")
        .unwrap();
    let data = tmp.path().join("data");
    (tmp, data)
}

/// No `UiMsg::Activate` arrives within `QUIET`; every other message is handled.
fn no_activate(h: &mut Harness) {
    let end = Instant::now() + QUIET;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match h.rx.recv_timeout(left) {
            Ok(UiMsg::Activate(what)) => panic!("Activate({what:?}) was forwarded"),
            Ok(msg) => {
                h.handle(msg);
            }
            Err(_) => return,
        }
    }
}

/// Review r1 F1 (permanent form of the reviewer's probe): a second launch's hand-over while the
/// first Agent waits on "Disconnect and Quit" is not acked: the connection closes with no
/// reply (`Closed`), nothing reaches the main thread, so the second launch retries (and takes
/// the lock once the first exits, or shows the alert after 2 s). For both targets.
#[test]
fn hand_over_during_the_quit_wait_is_not_acked() {
    for what in [ActivateTarget::Menu, ActivateTarget::Settings] {
        let logs = ocui_test_support::capture_logs();
        let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
        let mut h = harness(
            fake.path(),
            vec![work()],
            Arc::new(TestStore::default()),
            None,
        );
        h.desktop
            .answers
            .lock()
            .unwrap()
            .extend(&[QuitChoice::DisconnectAndQuit]);
        h.pump_state();
        let (_tmp, data) = short_data_dir();
        h.ctl().start_control_socket(Some(&data));
        assert_eq!(
            hand_over(&data, what),
            Ok(()),
            "{what:?}: acked before the quit"
        );
        assert_eq!(
            h.pump_until(|m| matches!(m, UiMsg::Activate(_))),
            Control::Continue
        );
        assert_eq!(h.ctl().take_menu_wish(), what == ActivateTarget::Menu);
        assert_eq!(h.handle(menu("quit")), Control::Continue);
        fake.wait_for("Disconnect", 1);
        assert_eq!(
            hand_over(&data, what),
            Err(NoAnswer::Closed),
            "{what:?}: a quitting Agent must not ack the hand-over"
        );
        no_activate(&mut h);
        assert!(!h.ctl().take_menu_wish(), "{what:?}");
        fake.publish(&Reply::StateChanged {
            state: TunnelState::Idle {},
        });
        assert_eq!(h.pump_state(), Control::Exit(0));
        assert_eq!(
            hand_over(&data, what),
            Err(NoAnswer::Absent),
            "{what:?}: the socket is gone at exit"
        );
        h.shutdown();
        let text = logs.text();
        assert!(
            text.contains("event=\"control_activate_dropped\" reason=\"quitting\""),
            "{text}"
        );
    }
}

/// Review r1 F1 sibling table: every way a Quit is chosen closes the hand-over before the exit,
/// including a connection that said `Hello` before the Quit (the immediate-Quit window the
/// reviewer measured: socket still served, `Activate` after the decision). Cancel keeps it
/// open (control row).
#[test]
fn hand_over_closes_with_every_quit_choice() {
    use std::io::Write;
    // (tunnel at the start, the Quit answer, what the menu's Quit returns)
    let rows: [(TunnelState, Option<QuitChoice>, Control); 4] = [
        (TunnelState::Idle {}, None, Control::Exit(0)),
        (
            connected(P1, "10.0.0.1"),
            Some(QuitChoice::KeepRunning),
            Control::Exit(0),
        ),
        (
            connected(P1, "10.0.0.1"),
            Some(QuitChoice::DisconnectAndQuit),
            Control::Continue,
        ),
        (
            connected(P1, "10.0.0.1"),
            Some(QuitChoice::Cancel),
            Control::Continue,
        ),
    ];
    for (initial, answer, control) in rows {
        let fake = FakeHelper::start(Some(initial.clone()));
        let mut h = harness(
            fake.path(),
            vec![work()],
            Arc::new(TestStore::default()),
            None,
        );
        h.desktop.answers.lock().unwrap().extend(answer);
        h.pump_state();
        let (_tmp, data) = short_data_dir();
        h.ctl().start_control_socket(Some(&data));
        let mut early = hello_client(&data.join("agent.sock"));
        assert_eq!(h.handle(menu("quit")), control, "{answer:?}");
        early
            .write_all(&control_frame(br#"{"type":"Activate","what":"Menu"}"#))
            .unwrap();
        let got = control_reply(&mut early);
        if answer == Some(QuitChoice::Cancel) {
            assert_eq!(got.as_deref(), Some(&br#"{"type":"Activated"}"#[..]));
            assert_eq!(
                h.pump_until(|m| matches!(m, UiMsg::Activate(_))),
                Control::Continue
            );
            assert!(h.ctl().take_menu_wish(), "Cancel: the menu opens");
        } else {
            assert_eq!(
                got, None,
                "{initial:?} {answer:?}: no reply once a Quit is chosen"
            );
            no_activate(&mut h);
            assert!(!h.ctl().take_menu_wish());
        }
        h.shutdown();
    }
}

/// T36: `View logs` opens the log directory; without one, nothing is opened.
#[test]
fn view_logs_opens_agent_log_dir() {
    let dir = tempfile::tempdir().unwrap();
    let none = dir.path().join("none.sock");
    let log_dir = ocui_core::logging::agent_log_dir(Path::new("/Users/x"));
    let mut h = harness(
        &none,
        vec![],
        Arc::new(TestStore::default()),
        Some(log_dir.clone()),
    );
    h.handle(menu("view_logs"));
    assert_eq!(*h.desktop.opened.lock().unwrap(), [log_dir]);
    h.shutdown();

    let logs = ocui_test_support::capture_logs();
    let mut h = harness(&none, vec![], Arc::new(TestStore::default()), None);
    h.handle(menu("view_logs"));
    assert!(h.desktop.opened.lock().unwrap().is_empty());
    assert!(
        logs.text().contains("view_logs_unavailable"),
        "{}",
        logs.text()
    );
    h.shutdown();
}

/// T37 (Guard 2): no password, username, server or name in the logs; the password only in the
/// `Connect` frame.
#[test]
fn no_secret_or_personal_data_in_logs_or_other_frames() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = profile(P1, "PlantedName", "planteduser", "planted-host.example");
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    h.handle(menu(&pid(P1)));
    fake.wait_for("Connect", 1);
    h.pump_outcome();
    fake.publish(&Reply::StateChanged {
        state: connected(P1, "10.9.9.9"),
    });
    h.pump_state();
    h.handle(menu(&pid(P1)));
    fake.wait_for("Disconnect", 1);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("connect_sent"), "{text}");
    assert!(text.contains("disconnect_outcome"), "{text}");
    for planted in [PW, "planteduser", "planted-host", "PlantedName", "10.9.9.9"] {
        assert!(!text.contains(planted), "{planted} in {text}");
    }
    for f in fake.frames() {
        let has_pw = f.raw.windows(PW.len()).any(|w| w == PW.as_bytes());
        assert_eq!(has_pw, f.kind == "Connect", "{} frame", f.kind);
    }
    assert!(fake.of_kind("Hello").len() >= 3);
}

/// T38 (AC10): a stalled Keychain read and a stalled Helper never hold the controller.
#[test]
fn stalled_keychain_and_socket_do_not_block_controller() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = TestStore {
        gate: Some(Arc::clone(&gate)),
        ..TestStore::with_password(&p, PW)
    };
    let mut h = harness(fake.path(), vec![p], Arc::new(store), None);
    h.pump_state();
    fake.hold();
    let start = Instant::now();
    assert_eq!(h.handle(menu(&pid(P1))), Control::Continue);
    gate.wait_entered();
    // The Keychain read is stalled: the controller still answers and renders.
    assert_eq!(h.handle(UiMsg::Tick), Control::Continue);
    assert_eq!(h.status(), "Disconnected");
    gate.open();
    // Now the command connection is stalled at the Helper.
    assert_eq!(h.handle(UiMsg::Tick), Control::Continue);
    assert_eq!(h.item(&pid(P1)), Some((false, false, "Work".into())));
    assert!(start.elapsed() < Duration::from_secs(5));
    fake.release();
    fake.wait_for("Connect", 1);
    h.pump_outcome();
    h.shutdown();
}

/// T39 (§13 last line): user Disconnect then user Connect → the cookie issued between them is
/// dropped, the next one is stored.
#[test]
fn disconnect_then_connect_stores_next_cookie() {
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let p = work();
    let store = Arc::new(TestStore::with_password(&p, PW));
    let mut h = harness(fake.path(), vec![p], store.clone(), None);
    h.pump_state();
    h.handle(menu(&pid(P1)));
    fake.wait_for("Disconnect", 1);
    fake.publish(&Reply::CookieIssued {
        profile_id: id(P1),
        cookie: cookie("A"),
    });
    fake.publish(&Reply::StateChanged {
        state: TunnelState::Idle {},
    });
    // Both the Disconnect's own result and the fresh state end the click (Guard 3); they can
    // arrive in either order (task 010: the test waited for the state only, a race).
    let seen = std::cell::Cell::new((false, false));
    h.pump_until(|m| {
        let (done, idle) = seen.get();
        let now = (
            done || matches!(m, UiMsg::DisconnectDone(_)),
            idle || *m == UiMsg::State(TunnelState::Idle {}),
        );
        seen.set(now);
        now == (true, true)
    });
    h.handle(menu(&pid(P1)));
    fake.wait_for("Connect", 1);
    fake.publish(&Reply::CookieIssued {
        profile_id: id(P1),
        cookie: cookie("B"),
    });
    let connecting = TunnelState::Connecting { profile_id: id(P1) };
    fake.publish(&Reply::StateChanged {
        state: connecting.clone(),
    });
    h.pump_until(|m| *m == UiMsg::State(connecting.clone()));
    let core = h.ctl.take().unwrap().shutdown().unwrap();
    assert_eq!(core.dropped(), 1);
    assert_eq!(store.inner.get_cookie(id(P1)).unwrap().expose_secret(), "B");
}

/// T40: the Helper's refusals and failures of a `Connect`.
#[test]
fn connect_refusals_and_failures() {
    let rows: Vec<(Script, &str)> = vec![
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::OpenconnectUnavailable {
                    reason: UnavailableReason::CopyInvalid,
                },
            }),
            "Error: openconnect unavailable",
        ),
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::SpawnFailed,
            }),
            "Error: openconnect could not start",
        ),
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::AlreadyConnected,
            }),
            "Disconnected",
        ),
        (
            Script::Reply(Reply::Error {
                code: IpcError::Malformed,
            }),
            "Disconnected",
        ),
        (Script::Close, "Disconnected"),
    ];
    for (script, text) in rows {
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        fake.script(script);
        let p = work();
        let mut h = harness(
            fake.path(),
            vec![p.clone()],
            Arc::new(TestStore::with_password(&p, PW)),
            None,
        );
        h.pump_state();
        h.handle(menu(&pid(P1)));
        h.pump_outcome();
        assert_eq!(h.status(), text);
        // Not pending any more: the item is enabled again.
        assert_eq!(
            h.item(&pid(P1)),
            Some((true, false, "Work".into())),
            "{text}"
        );
        h.shutdown();
    }
}

/// T41 (§8): the active Profile id matches no Profile → `Disconnect` still disconnects it.
#[test]
fn unknown_profile_disconnect_works() {
    let fake = FakeHelper::start(Some(connected(UNKNOWN, "10.0.0.1")));
    let store = Arc::new(TestStore::default());
    store.inner.set_cookie(id(UNKNOWN), &cookie("ck")).unwrap();
    let mut h = harness(
        fake.path(),
        vec![work(), profile(P2, "Home", "u", "vpn2.example.com")],
        store.clone(),
        None,
    );
    h.pump_state();
    assert_eq!(h.status(), "Connected (unknown Profile)");
    assert_eq!(
        h.item("disconnect"),
        Some((true, false, "Disconnect".into()))
    );
    h.handle(menu("disconnect"));
    fake.wait_for("Disconnect", 1);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    h.shutdown();
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
    assert_eq!(
        store.inner.get_cookie(id(UNKNOWN)),
        Err(CredentialError::NotFound)
    );
}

/// T46 (controller part): a Helper that acks and stays silent → the tray is due at
/// `TRAY_DEADLINE` (800 ms since task 043.01) with the `Starting…` view, not 1 ms before, and
/// Quit exits 0.
#[test]
fn silent_helper_tray_appears_at_the_deadline_and_quit_exits() {
    use ocui_core::ui_model::TRAY_DEADLINE;
    let fake = FakeHelper::start(None);
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    fake.wait_subscribers(1);
    let t0 = h.t0;
    let due = t0 + TRAY_DEADLINE;
    assert_eq!(TRAY_DEADLINE, Duration::from_millis(800));
    assert!(!h.ctl().tray_due(t0 + Duration::from_millis(799)));
    assert!(h.ctl().tray_due(due));
    let v = h.ctl().view(due);
    assert_eq!(v.status, "Starting…");
    assert_eq!(
        h.ctl().handle(menu("quit"), due, wall_now()),
        Control::Exit(0)
    );
    h.shutdown();
}

/// What the stream does while the first click's Keychain read is held (T53 rows, r1 F1).
#[derive(Debug, Clone, Copy)]
enum Redeliver {
    /// `StateChanged(Idle)` sent again.
    Idle,
    /// `Error{Lagged}`, then the resubscription's first event `Idle`.
    Lagged,
    /// `Error{TooManySubscribers}`, then the resubscription's first event `Idle`.
    TooMany,
    /// `Error{Malformed}` → `HelperDown`, then the resubscription's first event `Idle`.
    Down,
    /// Nothing (a plain double click).
    Nothing,
}

/// Opens its gate when dropped.
struct OpenOnDrop(Arc<Gate>);

impl Drop for OpenOnDrop {
    fn drop(&mut self) {
        self.0.open();
    }
}

/// One T53 row: click `Work` with the password read held, apply `shape`, click again, then
/// open the read. Returns (password reads started before the gate opened, `Connect` frames).
fn guard3_run(shape: Redeliver) -> (usize, usize) {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = TestStore {
        gate: Some(Arc::clone(&gate)),
        ..TestStore::with_password(&p, PW)
    };
    let mut h = harness(fake.path(), vec![p], Arc::new(store), None);
    // Declared after `h`, so dropped first: a failed assertion below still opens the gate, and
    // the held read ends instead of hanging the runtime's shutdown.
    let _open = OpenOnDrop(Arc::clone(&gate));
    h.pump_state();
    fake.wait_subscribers(1);
    h.handle(menu(&pid(P1)));
    gate.wait_entered();
    assert_eq!(
        h.item(&pid(P1)),
        Some((false, false, "Work".into())),
        "{shape:?}"
    );
    match shape {
        Redeliver::Idle => fake.publish(&Reply::StateChanged {
            state: TunnelState::Idle {},
        }),
        Redeliver::Lagged => fake.publish(&Reply::Error {
            code: IpcError::Lagged,
        }),
        Redeliver::TooMany => fake.publish(&Reply::Error {
            code: IpcError::TooManySubscribers,
        }),
        Redeliver::Down => {
            fake.publish(&Reply::Error {
                code: IpcError::Malformed,
            });
            h.pump_until(|m| *m == UiMsg::HelperDown);
        }
        Redeliver::Nothing => {}
    }
    if !matches!(shape, Redeliver::Nothing) {
        h.pump_state();
    }
    assert_eq!(
        h.item(&pid(P1)),
        Some((false, false, "Work".into())),
        "{shape:?}"
    );
    assert_eq!(h.handle(menu(&pid(P1))), Control::Continue);
    // A second Connect task would reach the held read within this wait.
    std::thread::sleep(Duration::from_millis(300));
    let reads = *gate.entered.lock().unwrap();
    gate.open();
    fake.wait_for("Connect", 1);
    h.pump_outcome();
    std::thread::sleep(Duration::from_millis(300));
    let frames = fake.of_kind("Connect").len();
    h.shutdown();
    (reads, frames)
}

/// T53 (Guard 3, r1 F1 probe made permanent): whatever the stream does while the first click's
/// Keychain read runs, the second click starts no second read and sends no second `Connect`.
#[test]
fn guard3_second_click_sends_nothing_whatever_the_stream_does() {
    for shape in [
        Redeliver::Idle,
        Redeliver::Lagged,
        Redeliver::TooMany,
        Redeliver::Down,
        Redeliver::Nothing,
    ] {
        assert_eq!(guard3_run(shape), (1, 1), "{shape:?}");
    }
}

/// T54 (Guard 3): after the Helper's `Connecting` reply and before the stream reports it, the
/// Profile items stay disabled and a click sends nothing; the stream's `Connecting` of the Profile
/// then ends the click.
#[test]
fn click_after_sent_before_stream_sends_nothing() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    fake.wait_subscribers(1);
    h.handle(menu(&pid(P1)));
    fake.wait_for("Connect", 1);
    h.pump_outcome();
    assert_eq!(h.item(&pid(P1)), Some((false, false, "Work".into())));
    h.handle(menu(&pid(P1)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.of_kind("Connect").len(), 1);
    fake.publish(&Reply::StateChanged {
        state: TunnelState::Connecting { profile_id: id(P1) },
    });
    h.pump_state();
    assert_eq!(
        h.item(&pid(P1)),
        Some((true, true, "Disconnect Work".into()))
    );
    h.shutdown();
    assert_eq!(fake.of_kind("Connect").len(), 1);
}

/// T55 (Guard 3, the Disconnect sibling): while the first Disconnect command is held, a re-sent
/// `Connected` does not re-enable the item, and a second click sends no second `Disconnect`.
#[test]
fn second_disconnect_click_while_first_in_flight_sends_nothing() {
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    h.pump_state();
    fake.wait_subscribers(1);
    fake.hold();
    h.handle(menu(&pid(P1)));
    fake.publish(&Reply::StateChanged {
        state: connected(P1, "10.0.0.1"),
    });
    h.pump_state();
    assert_eq!(
        h.item(&pid(P1)),
        Some((false, true, "Disconnect Work".into()))
    );
    h.handle(menu(&pid(P1)));
    fake.release();
    fake.wait_for("Disconnect", 1);
    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(_)));
    // The command returned but the stream still shows the Tunnel: the item stays disabled and a
    // click sends nothing (no second `Disconnect`).
    assert_eq!(
        h.item(&pid(P1)),
        Some((false, true, "Disconnect Work".into()))
    );
    h.handle(menu(&pid(P1)));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
    // The Tunnel's end ends the click.
    fake.publish(&Reply::StateChanged {
        state: TunnelState::Idle {},
    });
    h.pump_state();
    assert_eq!(h.item(&pid(P1)), Some((true, false, "Work".into())));
    h.shutdown();
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
}

/// What the stream does while a T58 row's password read is held.
#[derive(Debug, Clone, Copy)]
enum During {
    /// Nothing.
    Nothing,
    /// The start state sent again.
    Resend,
    /// `Error{Lagged}`, then the resubscription's first event (the start state).
    Lagged,
    /// `Error{TooManySubscribers}`, then the resubscription's first event (the start state).
    TooMany,
    /// `Error{Malformed}` → `HelperDown`, then the resubscription's first event (the start state).
    Down,
}

/// What the stream does after a T58 row's own `Sent`.
#[derive(Debug, Clone)]
enum After {
    /// Nothing.
    Nothing,
    /// This state.
    State(TunnelState),
    /// `Error{Lagged}`, then the resubscription's first event (the start state).
    Lagged,
}

fn exited(i: &str) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason: ExitReason::AuthFailed,
        at: 0,
        was_connected: false,
    }
}

/// Applies `during` on the fake's stream and feeds the controller what it caused; `subs` counts
/// the `Subscribe` streams the fake registered, and a resubscription waits for its own.
fn redeliver(
    h: &mut Harness,
    fake: &FakeHelper,
    subs: &mut usize,
    start: &TunnelState,
    during: During,
) {
    match during {
        During::Nothing => return,
        During::Resend => fake.publish(&Reply::StateChanged {
            state: start.clone(),
        }),
        During::Lagged => fake.publish(&Reply::Error {
            code: IpcError::Lagged,
        }),
        During::TooMany => fake.publish(&Reply::Error {
            code: IpcError::TooManySubscribers,
        }),
        During::Down => {
            fake.publish(&Reply::Error {
                code: IpcError::Malformed,
            });
            h.pump_until(|m| *m == UiMsg::HelperDown);
        }
    }
    h.pump_state();
    if !matches!(during, During::Resend) {
        *subs += 1;
        fake.wait_subscribers(*subs);
    }
}

/// One T58 row: the Helper's stream starts at `start` (also every resubscription's first
/// event); click `Work` with the password read held, apply `during`, let the read go, take the
/// Helper's `Connecting` reply (`Sent`), apply `after`, then check the item is disabled and a
/// second click sends nothing. Then the stream's `Connecting` of the Profile ends the click.
/// Returns (password reads, `Connect` frames) after the second click.
fn guard3_after_sent_run(start: &TunnelState, during: During, after: &After) -> (usize, usize) {
    let fake = FakeHelper::start(Some(start.clone()));
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = TestStore {
        gate: Some(Arc::clone(&gate)),
        ..TestStore::with_password(&p, PW)
    };
    let mut h = harness(fake.path(), vec![p], Arc::new(store), None);
    // Declared after `h`, so dropped first: a failed assertion still lets the held read end.
    let _open = OpenOnDrop(Arc::clone(&gate));
    let row = format!("{start:?} / {during:?} / {after:?}");
    let mut subs = 1;
    h.pump_state();
    fake.wait_subscribers(subs);
    assert_eq!(
        h.item(&pid(P1)),
        Some((true, false, "Work".into())),
        "{row}"
    );
    h.handle(menu(&pid(P1)));
    gate.wait_entered();
    redeliver(&mut h, &fake, &mut subs, start, during);
    gate.open();
    fake.wait_for("Connect", 1);
    // Sent; the fake publishes no `Connecting` (a delayed or lost stream update).
    h.pump_outcome();
    match after {
        After::Nothing => {}
        After::State(s) => {
            fake.publish(&Reply::StateChanged { state: s.clone() });
            h.pump_state();
        }
        After::Lagged => redeliver(&mut h, &fake, &mut subs, start, During::Lagged),
    }
    assert_eq!(
        h.item(&pid(P1)),
        Some((false, false, "Work".into())),
        "items must stay disabled: {row}"
    );
    assert_eq!(h.handle(menu(&pid(P1))), Control::Continue);
    // A second Connect task would read the (open) store and send its frame within this wait.
    std::thread::sleep(Duration::from_millis(300));
    let result = (*gate.entered.lock().unwrap(), fake.of_kind("Connect").len());
    // The other side of the boundary: a fresh state of the click's Tunnel ends it.
    fake.publish(&Reply::StateChanged {
        state: TunnelState::Connecting { profile_id: id(P1) },
    });
    h.pump_state();
    assert_eq!(
        h.item(&pid(P1)),
        Some((true, true, "Disconnect Work".into())),
        "{row}"
    );
    h.shutdown();
    result
}

/// T58 (Guard 3, r2 F1 probe made permanent, with its siblings): a re-sent, resubscribed or
/// other Profile's `Idle` / `Exited` before or after the click's own `Sent` never re-enables
/// the Profile items: one password read, one `Connect`.
#[test]
fn guard3_stale_state_around_sent_sends_one_connect() {
    let rows: [(TunnelState, During, After); 11] = [
        // r2 F1 shape 1 (the reviewer's probe): retry after a failure, `Lagged` during the read.
        (exited(P1), During::Lagged, After::Nothing),
        (exited(P1), During::TooMany, After::Nothing),
        // r2 F1 shape 2: `HelperDown` → resubscribe → `Exited` of P1.
        (exited(P1), During::Down, After::Nothing),
        (exited(P1), During::Resend, After::Nothing),
        (exited(P1), During::Nothing, After::State(exited(P1))),
        (exited(P1), During::Nothing, After::Lagged),
        (exited(P1), During::Down, After::State(exited(P1))),
        // r2 F1 shape 3: `Idle`; own `Sent` → `Started`; stale `Idle`.
        (
            TunnelState::Idle {},
            During::Nothing,
            After::State(TunnelState::Idle {}),
        ),
        // r2 F1 shape 5: `Idle`; `Lagged` → resubscribe `Idle`; `Sent`.
        (TunnelState::Idle {}, During::Lagged, After::Nothing),
        (TunnelState::Idle {}, During::Nothing, After::Lagged),
        // r2 F1 shape 4: another Profile's `Exited` shown and re-sent after `Sent`.
        (exited(P2), During::Nothing, After::State(exited(P2))),
    ];
    for (start, during, after) in rows {
        assert_eq!(
            guard3_after_sent_run(&start, during, &after),
            (1, 1),
            "{start:?} / {during:?} / {after:?}"
        );
    }
}

// ---- Task 015: notifications through the controller (`015-log-plan.md`). ----

fn publish(fake: &FakeHelper, state: TunnelState) {
    fake.publish(&Reply::StateChanged { state });
}

fn connecting(i: &str) -> TunnelState {
    TunnelState::Connecting { profile_id: id(i) }
}

/// Clicks Work, lets the Helper accept, publishes `Connecting` then `Connected` and waits for
/// the `n`-th post.
fn user_connect(h: &mut Harness, fake: &FakeHelper, n: usize) {
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    publish(fake, connecting(P1));
    publish(fake, connected(P1, "10.0.0.5"));
    h.pump_posts(n);
}

/// A harness whose store `get` fails with `err`.
fn refusing(fake: &FakeHelper, err: CredentialError, mode: Mode) -> Harness {
    let store = TestStore {
        get_error: Some(err),
        ..TestStore::default()
    };
    harness_notified(fake.path(), vec![work()], Arc::new(store), None, mode)
}

/// T6 (app), §8: a user connect whose Tunnel ends before `Connected` posts one `Couldn't
/// connect` with 009's reason text; the password prompt opens too (012).
#[test]
fn user_connect_auth_failure_posts_one_notice() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    publish(&fake, connecting(P1));
    publish(&fake, exited(P1));
    h.pump_posts(1);
    h.drain_quiet();
    assert_eq!(
        h.notifier.titles(),
        ["Couldn't connect to Work: authentication failed"]
    );
    assert!(h.ctl().prompt_view().is_some());
    h.shutdown();
}

/// T29, F1: each Connect refused before a Tunnel starts posts exactly one `Couldn't connect`
/// with table C's text, identifier P1.
#[test]
fn refused_connect_posts_one_notice_per_kind() {
    let keychain = [
        (CredentialError::Locked, "Keychain locked"),
        (CredentialError::AccessDenied, "Keychain access denied"),
        (CredentialError::Other(-1), "Keychain error"),
    ];
    for (err, text) in keychain {
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        let mut h = refusing(&fake, err, Mode::Grant);
        h.pump_state();
        h.handle(menu(&pid(P1)));
        h.pump_posts(1);
        h.drain_quiet();
        let posts = h.notifier.posts();
        assert_eq!(posts.len(), 1, "{err:?}");
        assert_eq!(posts[0].title, format!("Couldn't connect to Work: {text}"));
        assert_eq!(posts[0].identifier, P1);
        assert_eq!(posts[0].body, "");
        h.shutdown();
    }
    let helper: Vec<(Script, &str)> = vec![
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::OpenconnectUnavailable {
                    reason: UnavailableReason::CopyInvalid,
                },
            }),
            "openconnect unavailable",
        ),
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::SpawnFailed,
            }),
            "openconnect could not start",
        ),
        (
            Script::Reply(Reply::Refused {
                error: TunnelError::Busy,
            }),
            "the Helper is busy, try again",
        ),
        (Script::Close, "Helper not running"),
    ];
    for (script, text) in helper {
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        fake.script(script);
        let p = work();
        let mut h = harness(
            fake.path(),
            vec![p.clone()],
            Arc::new(TestStore::with_password(&p, PW)),
            None,
        );
        h.pump_state();
        h.handle(menu(&pid(P1)));
        h.pump_posts(1);
        h.drain_quiet();
        assert_eq!(
            h.notifier.titles(),
            [format!("Couldn't connect to Work: {text}")]
        );
        h.shutdown();
    }
}

/// T29b: `NoPassword` and `AlreadyConnected` post nothing; after `AlreadyConnected` (the
/// refused click is forgotten) a Helper `Connecting` → `Connected` the user did not start posts
/// nothing either; a later user connect posts `Connected` (positive control).
#[test]
fn no_password_and_already_connected_post_nothing() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    h.drain_quiet();
    assert!(h.ctl().prompt_view().is_some());
    assert_eq!(h.notifier.posts().len(), 0);
    h.shutdown();

    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    fake.script(Script::Reply(Reply::Refused {
        error: TunnelError::AlreadyConnected,
    }));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    publish(&fake, connecting(P1));
    publish(&fake, connected(P1, "10.0.0.4"));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    h.drain_quiet();
    assert_eq!(h.notifier.posts().len(), 0);
    publish(&fake, TunnelState::Idle {});
    h.pump_state();
    user_connect(&mut h, &fake, 1);
    assert_eq!(h.notifier.titles(), ["Connected to Work"]);
    assert_eq!(h.notifier.posts()[0].body, "10.0.0.5");
    h.shutdown();
}

/// Coordinator note 2: a Connect refused before a Tunnel (Keychain locked) followed by a
/// `Connecting` → `Connected` the user did not start posts no `Connected` notice.
#[test]
fn refused_connect_then_foreign_connect_posts_no_connected() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = refusing(&fake, CredentialError::Locked, Mode::Grant);
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_posts(1);
    publish(&fake, connecting(P1));
    publish(&fake, connected(P1, "10.0.0.4"));
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    h.drain_quiet();
    assert_eq!(
        h.notifier.titles(),
        ["Couldn't connect to Work: Keychain locked"]
    );
    h.shutdown();
}

/// P16: an outcome of a click that is not the one in flight posts nothing; the click in flight
/// still posts.
#[test]
fn stale_click_outcome_posts_nothing() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = refusing(&fake, CredentialError::Locked, Mode::Grant);
    h.pump_state();
    h.handle(menu(&pid(P1)));
    let first = loop {
        let msg = h.rx.recv_timeout(WAIT).unwrap();
        let hit = matches!(msg, UiMsg::ConnectOutcome(..));
        h.handle(msg.clone());
        if hit {
            break msg;
        }
    };
    h.pump_posts(1);
    // A second click is in flight; the first click's outcome comes again.
    h.handle(menu(&pid(P1)));
    h.handle(first);
    assert_eq!(h.notifier.posts().len(), 1);
    h.pump_posts(2);
    h.drain_quiet();
    assert_eq!(h.notifier.posts().len(), 2);
    h.shutdown();
}

/// T9: denied → one request, one `notifications_off` info line, no post for three notices.
#[test]
fn denied_logs_once_and_posts_nothing() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = refusing(&fake, CredentialError::Locked, Mode::Deny);
    h.pump_state();
    for _ in 0..3 {
        h.handle(menu(&pid(P1)));
        h.pump_outcome();
    }
    h.drain_quiet();
    h.shutdown();
    assert_eq!(h.notifier.requests(), 1);
    assert_eq!(h.notifier.posts().len(), 0);
    let text = logs.text();
    let off: Vec<_> = text
        .lines()
        .filter(|l| l.contains("event=\"notifications_off\""))
        .collect();
    assert_eq!(off.len(), 1, "{text}");
    assert!(
        off[0].contains(" INFO ") && off[0].contains("reason=\"denied\""),
        "{}",
        off[0]
    );
}

/// T13a: posts run on the thread that calls `Controller::handle` (the main thread in the app),
/// for a driver notice and a refused click's notice.
#[test]
fn post_runs_on_the_handling_thread() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    user_connect(&mut h, &fake, 1);
    let here = std::thread::current().id();
    assert_eq!(h.notifier.posts()[0].thread, here);
    assert_eq!(h.notifier.posts()[0].identifier, P1);
    assert_eq!(h.notifier.posts()[0].thread_id, P1);
    h.shutdown();
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = refusing(&fake, CredentialError::Locked, Mode::Grant);
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_posts(1);
    assert_eq!(h.notifier.posts()[0].thread, here);
    h.shutdown();
}

/// T13b: a held authorization never blocks the loop; the latest queued notice is posted once
/// the answer comes.
#[test]
fn held_authorization_never_blocks() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = refusing(&fake, CredentialError::Locked, Mode::Hold);
    h.pump_state();
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    h.handle(menu(&pid(P1)));
    h.pump_outcome();
    // The menu still answers.
    assert_eq!(h.handle(menu("settings")), Control::Continue);
    h.drain_quiet();
    assert_eq!(h.notifier.requests(), 1);
    assert_eq!(h.notifier.posts().len(), 0);
    assert!(h.notifier.answer(ocui_core::notify::AuthAnswer::Granted));
    h.pump_until(|m| matches!(m, UiMsg::NoticeAuth(_)));
    h.drain_quiet();
    assert_eq!(
        h.notifier.titles(),
        ["Couldn't connect to Work: Keychain locked"]
    );
    h.shutdown();
}

/// T16: a user Disconnect posts nothing (control: the `Connected` post before it).
#[test]
fn user_disconnect_posts_nothing() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    user_connect(&mut h, &fake, 1);
    h.handle(menu(&pid(P1)));
    fake.wait_for("Disconnect", 1);
    publish(&fake, TunnelState::Disconnecting {});
    publish(&fake, TunnelState::Idle {});
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Idle {})));
    h.drain_quiet();
    assert_eq!(h.notifier.titles(), ["Connected to Work"]);
    h.shutdown();
}

/// T37 (task 032, UI thread): `Turn Off Kill Switch` appears with the stream's `Active`, its
/// click sends exactly `{"type":"KillSwitchOff"}` from the runtime, and the controller answers
/// at once while the Helper's reply is held.
#[test]
fn turn_off_sends_kill_switch_off_off_the_ui_thread() {
    use ocui_core::killswitch::KillSwitchStatus;
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    fake.wait_subscribers(1);
    fake.publish(&Reply::KillSwitchChanged {
        kill_switch: KillSwitchStatus::Active,
    });
    h.pump_until(|m| matches!(m, UiMsg::KillSwitch(_)));
    assert_eq!(h.status(), "Kill switch on — internet blocked");
    assert_eq!(
        h.item("kill_switch_off"),
        Some((true, false, "Turn Off Kill Switch".into()))
    );
    fake.hold_replies();
    let start = Instant::now();
    assert_eq!(h.handle(menu("kill_switch_off")), Control::Continue);
    assert_eq!(h.handle(UiMsg::Tick), Control::Continue);
    assert!(start.elapsed() < Duration::from_secs(1));
    let frames = fake.wait_for("KillSwitchOff", 1);
    assert_eq!(frames[0].raw, br#"{"type":"KillSwitchOff"}"#);
    fake.release_replies();
    h.shutdown();
}

/// The popover of the controller's current view (task 043).
fn popover(h: &mut Harness) -> ocui_core::popover::PopoverModel {
    ocui_core::popover::PopoverModel::of(&h.ctl().view(Instant::now()))
}

/// The row of `popover` with `label`, as the `UiMsg` its click sends.
fn row_msg(p: &ocui_core::popover::PopoverModel, label: &str) -> UiMsg {
    let row = p
        .actions
        .iter()
        .chain(p.profiles.iter().map(|r| &r.row))
        .chain(p.footer.iter())
        .find(|r| r.label == label)
        .unwrap_or_else(|| panic!("no row {label}: {p:?}"));
    assert!(row.enabled, "{label} disabled");
    UiMsg::Menu(row.id.to_string())
}

/// Task 043 T17 (AC 6): each popover row sends the click today's menu item sends: the active
/// Profile's row disconnects, `Turn Off Kill Switch` turns it off, `View logs` opens the log
/// folder, `Settings…` opens Settings, `Quit` asks the Quit question; the switch's target is
/// the active Profile's row.
#[test]
fn popover_rows_send_their_menu_click() {
    use agent::ui::controller::WindowWish;
    use ocui_core::killswitch::KillSwitchStatus;
    // Connected: the Profile row and the switch disconnect; footer rows.
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let p = work();
    let log_dir = ocui_core::logging::agent_log_dir(Path::new("/Users/x"));
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        Some(log_dir.clone()),
    );
    h.desktop
        .answers
        .lock()
        .unwrap()
        .extend([QuitChoice::Cancel]);
    h.pump_state();
    let m = popover(&mut h);
    assert_eq!(
        m.switch.target.map(|t| t.to_string()),
        Some(pid(P1)),
        "the switch clicks the active Profile's row"
    );
    assert_eq!(h.handle(row_msg(&m, "View logs")), Control::Continue);
    assert_eq!(*h.desktop.opened.lock().unwrap(), [log_dir]);
    assert_eq!(h.handle(row_msg(&m, "Settings…")), Control::Continue);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    assert_eq!(h.handle(row_msg(&m, "Quit")), Control::Continue);
    assert_eq!(*h.desktop.asked.lock().unwrap(), 1);
    assert_eq!(h.handle(row_msg(&m, "Disconnect Work")), Control::Continue);
    fake.wait_for("Disconnect", 1);
    h.shutdown();

    // Idle with the kill switch on: `Turn Off Kill Switch`.
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        fake.path(),
        vec![p.clone()],
        Arc::new(TestStore::with_password(&p, PW)),
        None,
    );
    h.pump_state();
    fake.wait_subscribers(1);
    fake.publish(&Reply::KillSwitchChanged {
        kill_switch: KillSwitchStatus::Active,
    });
    h.pump_until(|m| matches!(m, UiMsg::KillSwitch(_)));
    let m = popover(&mut h);
    assert_eq!(m.status, "Kill switch on — internet blocked");
    assert_eq!(
        h.handle(row_msg(&m, "Turn Off Kill Switch")),
        Control::Continue
    );
    fake.wait_for("KillSwitchOff", 1);
    // The Profile row connects.
    let m = popover(&mut h);
    assert_eq!(h.handle(row_msg(&m, "Work")), Control::Continue);
    fake.wait_for("Connect", 1);
    h.shutdown();
}

/// Task 043 T18 (§8 no Profiles): the empty state's `Add Profile…` row opens Settings.
#[test]
fn add_profile_row_opens_settings() {
    use agent::ui::controller::WindowWish;
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(fake.path(), vec![], Arc::new(TestStore::default()), None);
    h.pump_state();
    let m = popover(&mut h);
    assert_eq!(h.handle(row_msg(&m, "Add Profile…")), Control::Continue);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    h.shutdown();
}

/// Task 046 T32 (AC2, §13-2): closing the last window (Settings) with a Tunnel up keeps the
/// Agent running, sends no Disconnect and leaves the menu as it was; `Settings…` opens again.
#[test]
fn closing_last_window_keeps_agent_and_tunnel() {
    use agent::ui::controller::WindowWish;
    use ocui_core::settings_model::SettingsMsg;
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    h.pump_state();
    assert_eq!(h.handle(menu("settings")), Control::Continue);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    // The window's `Load` result (this harness's repo is unavailable) comes first.
    h.drain_quiet();
    let before = (h.status(), h.ctl().view(Instant::now()).items.len());
    assert!(
        before.0.starts_with("Connected") || before.0.starts_with("Work"),
        "{}",
        before.0
    );
    assert_eq!(
        h.handle(UiMsg::Settings(SettingsMsg::CloseRequested)),
        Control::Continue
    );
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Close);
    assert!(h.ctl().settings().is_none());
    h.drain_quiet();
    assert!(fake.of_kind("Disconnect").is_empty());
    assert_eq!(*h.desktop.asked.lock().unwrap(), 0, "no Quit question");
    assert_eq!(
        (h.status(), h.ctl().view(Instant::now()).items.len()),
        before
    );
    assert_eq!(h.handle(menu("settings")), Control::Continue);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    h.shutdown();
    assert!(fake.of_kind("Disconnect").is_empty());
}

/// Task 046 T39: the Quit a window's ⌘Q (and the Dock menu's Quit) dispatches is the popover's:
/// with a Tunnel up it asks once.
#[test]
fn window_quit_asks_while_connected() {
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    h.desktop
        .answers
        .lock()
        .unwrap()
        .push_back(QuitChoice::Cancel);
    h.pump_state();
    assert_eq!(
        h.handle(UiMsg::Menu(ocui_core::ui_model::MenuId::Quit.to_string())),
        Control::Continue
    );
    assert_eq!(*h.desktop.asked.lock().unwrap(), 1);
    h.shutdown();
    assert!(fake.of_kind("Disconnect").is_empty());
}

/// Task 046 T40 (P3): a second Quit while the first waits on its Disconnect asks nothing more
/// and sends no second Disconnect.
#[test]
fn second_quit_while_quitting_does_nothing() {
    let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
    let mut h = harness(
        fake.path(),
        vec![work()],
        Arc::new(TestStore::default()),
        None,
    );
    h.desktop
        .answers
        .lock()
        .unwrap()
        .push_back(QuitChoice::DisconnectAndQuit);
    h.pump_state();
    assert_eq!(h.handle(menu("quit")), Control::Continue);
    fake.wait_for("Disconnect", 1);
    assert_eq!(h.handle(menu("quit")), Control::Continue);
    assert_eq!(*h.desktop.asked.lock().unwrap(), 1);
    h.drain_quiet();
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
    fake.publish(&Reply::StateChanged {
        state: TunnelState::Idle {},
    });
    assert_eq!(h.pump_state(), Control::Exit(0));
    h.shutdown();
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
}
