//! Task 012 T40–T55, T59: the controller with the password prompt, its real `settings-worker`
//! thread over a Profile store in a temp dir, a recording credential store, the real Reconnect
//! policy driver and the fake Helper, driven message by message on the test thread.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fake Helper")]
mod fake_helper;
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/installer_fake.rs"]
mod installer_fake;
#[path = "support/launcher.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with reconnect_flow, which uses the rest"
)]
mod launcher;
#[path = "support/notifier.rs"]
#[allow(
    dead_code,
    reason = "the support module is shared with menu_flow, which uses the rest"
)]
mod notifier;
#[path = "support/recording.rs"]
mod recording;
#[path = "support/wifi.rs"]
#[allow(dead_code, reason = "the support module is shared with trusted_flow")]
mod wifi;

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, WindowWish, wall_now};
use fake_helper::FakeHelper;
use ocui_core::credentials::{CredentialError, CredentialStore as _, Password};
use ocui_core::ipc::{ExitKind, ExitReason, Reply, Request, Secret, TunnelState, decode_request};
use ocui_core::password_prompt::{PromptMsg, PromptView};
use ocui_core::profile::{ProfileId, Username};
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::settings_model::{self, SettingsMsg};
use ocui_core::ui_model::{MenuId, QuitChoice};
use recording::{Gate, Recording, TempRepo, call};

const PW: &str = "PLANTED-pw-012";
const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Default)]
struct FakeDesktop;

impl Desktop for FakeDesktop {
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::DisconnectAndQuit
    }
    fn open_folder(&self, _: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<std::path::PathBuf> {
        None
    }
    fn app_in_front(&self) -> bool {
        true
    }
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
}

/// A login item these tests never touch (no Settings window opens its worker's calls).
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

struct H {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    creds: Arc<Recording>,
    fake: FakeHelper,
    work: ProfileId,
    home: ProfileId,
    handled: Vec<String>,
    notifier: notifier::RecordingNotifier,
}

fn pw(s: &str) -> Password {
    Password::parse(SecretString::from(s.to_owned())).unwrap()
}

fn user(s: &str) -> Username {
    Username::try_from(s).unwrap()
}

/// A stored Server fingerprint (task 013: a Profile with one connects without a probe).
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

/// A controller over Work (alice) and Home (bob), both with a stored pin, the fake Helper
/// starting at `initial`.
fn harness(initial: TunnelState) -> H {
    harness_with(initial, None)
}

/// [`harness`] with the Helper install set up (task 029).
fn harness_with(
    initial: TunnelState,
    helper_setup: Option<agent::ui::controller::HelperSetupDeps>,
) -> H {
    let fake = FakeHelper::start(Some(initial));
    let mut repo = TempRepo::new();
    let work = repo.seed_with("Work", "alice", "vpn.example.com", Some(PIN));
    let home = repo.seed_with("Home", "bob", "vpn.example.com", Some(PIN));
    let profiles = repo.store.list().to_vec();
    let creds = Recording::new();
    let notifier = notifier::RecordingNotifier::new(notifier::Mode::Grant);
    let (tx, rx) = mpsc::channel();
    let ctl = Controller::new(ControllerDeps {
        helper: HelperEndpoint::socket(fake.path().to_str().unwrap().parse().unwrap()),
        profiles,
        profiles_unreadable: false,
        store: creds.clone(),
        profile_repo: Box::new(repo),
        app_settings: ocui_core::settings_model::AppSnapshot::of(
            ocui_core::settings::AppSettings::default(),
            None,
        ),
        settings_repo: Box::new(agent::runtime::settings_worker::UnavailableSettingsRepo(
            std::io::ErrorKind::NotFound,
        )),
        desktop: Box::new(FakeDesktop),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: Instant::now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: agent::runtime::reconnect::SystemClock,
        random: Box::new(agent::runtime::reconnect::StdRandom::new()),
        marker_dir: None,
        login_item: Arc::new(NoLoginItem),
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
        helper_setup,
    })
    .unwrap();
    let mut h = H {
        ctl: Some(ctl),
        rx,
        creds,
        fake,
        work,
        home,
        handled: Vec::new(),
        notifier,
    };
    h.pump_until(|m| matches!(m, UiMsg::State(_)));
    // The driver's one report on the first state (task 022) comes after it; taking it here keeps
    // the messages each test then waits for in a fixed order.
    h.pump_until(|m| matches!(m, UiMsg::FirstStateTaken { .. }));
    h
}

impl H {
    fn ctl(&mut self) -> &mut Controller {
        self.ctl.as_mut().unwrap()
    }
    fn handle(&mut self, msg: UiMsg) -> Control {
        self.handled.push(format!("{msg:?}"));
        self.ctl().handle(msg, Instant::now(), wall_now())
    }
    fn pump_until(&mut self, pred: impl Fn(&UiMsg) -> bool) -> Control {
        loop {
            let msg = self.rx.recv_timeout(WAIT).expect("no message within 10 s");
            let hit = pred(&msg);
            let c = self.handle(msg);
            if hit {
                return c;
            }
        }
    }
    fn pump_state(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::State(_)));
    }
    fn pump_probe(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::PromptProbe { .. }));
    }
    fn view(&self) -> Option<PromptView> {
        self.ctl.as_ref().unwrap().prompt_view()
    }
    fn status(&self) -> String {
        self.ctl.as_ref().unwrap().view(Instant::now()).status
    }
    fn item(&self, id: MenuId) -> Option<(bool, bool, String)> {
        self.ctl
            .as_ref()
            .unwrap()
            .view(Instant::now())
            .item(id)
            .map(|(e, c, l)| (e, c, l.to_owned()))
    }
    fn click(&mut self, id: ProfileId) -> Control {
        self.handle(UiMsg::Menu(MenuId::Profile(id).to_string()))
    }
    fn type_pw(&mut self, text: &str) {
        match self.ctl().prompt_edit() {
            Some(settings_model::Secret::Edit(b)) => {
                b.clear();
                b.insert_text(text, 0);
            }
            _ => panic!("the field is not editable"),
        }
    }
    fn prompt(&mut self, msg: PromptMsg) -> Control {
        self.handle(UiMsg::Prompt(msg))
    }
    fn wish(&mut self) -> WindowWish {
        self.ctl().take_prompt_wish()
    }
    fn publish(&self, state: TunnelState) {
        self.fake.publish(&Reply::StateChanged { state });
    }
    /// Publishes `state` and applies it.
    fn state(&mut self, state: TunnelState) {
        self.publish(state);
        self.pump_state();
    }
    /// Click Work with no stored password: the prompt opens (trigger 1).
    fn open_by_click(&mut self) {
        let w = self.work;
        self.click(w);
        self.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
        assert!(self.view().is_some(), "the prompt did not open");
        self.pump_probe();
    }
    /// Types `text` and sends `Connect`; waits for its frame and outcome.
    fn connect_typed(&mut self, text: &str, remember: bool) {
        self.type_pw(text);
        self.prompt(PromptMsg::SetRemember(remember));
        let before = self.fake.of_kind("Connect").len();
        self.prompt(PromptMsg::Connect);
        self.fake.wait_for("Connect", before + 1);
        self.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    }
    fn connects(&self) -> usize {
        self.fake.of_kind("Connect").len()
    }
    fn sets(&self) -> Vec<String> {
        self.creds
            .take_log()
            .into_iter()
            .filter(|c| c.starts_with("set("))
            .collect()
    }
    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

fn connecting(id: ProfileId) -> TunnelState {
    TunnelState::Connecting { profile_id: id }
}

fn connected(id: ProfileId) -> TunnelState {
    TunnelState::Connected {
        profile_id: id,
        ip: "10.0.0.1".parse().unwrap(),
        since: wall_now(),
    }
}

fn exited(id: ProfileId, reason: ExitReason, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id,
        reason,
        at: wall_now(),
        was_connected,
    }
}

fn code() -> ExitReason {
    ExitReason::Exited {
        code_or_signal: ExitKind::Code(1),
    }
}

/// The `n`-th `Connect` frame's Profile and password.
fn connect_frame(fake: &FakeHelper, n: usize) -> (ProfileId, String) {
    let frames = fake.of_kind("Connect");
    match decode_request(&frames[n].raw).unwrap() {
        Request::Connect {
            profile,
            secret: Secret::Password(p),
        } => (profile.profile().id(), p.expose_secret().to_owned()),
        other => panic!("not a password Connect: {other:?}"),
    }
}

/// T40 (AC1 trigger 1, §9b): no stored password → the prompt, no frame, no notice text.
#[test]
fn no_saved_password_opens_dialog() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.click(w);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    let v = h.view().unwrap();
    assert_eq!(v.title, "Connect to Work");
    assert_eq!(v.body, "Password for alice");
    assert!(!v.failed);
    assert_eq!(h.wish(), WindowWish::Show);
    assert_eq!(h.status(), "Disconnected");
    h.shutdown();
    assert_eq!(h.connects(), 0);
}

/// T41 (AC2): a valid password sends exactly one `Connect` with it; an invalid one sends none.
#[test]
fn dialog_connect_sends_one_frame() {
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    h.creds.take_log();
    h.type_pw("a\nb");
    h.prompt(PromptMsg::Connect);
    assert_eq!(
        h.view().unwrap().error,
        Some("Must not contain a line break")
    );
    h.connect_typed(PW, false);
    assert_eq!(h.connects(), 1);
    assert_eq!(connect_frame(&h.fake, 0), (h.work, PW.to_owned()));
    // No Keychain read for the typed password.
    assert!(!h.creds.take_log().iter().any(|c| c.starts_with("get(")));
    h.shutdown();
}

/// T42 (AC3): stored only for (Remember on, `Connected`).
#[test]
fn store_after_connected_only() {
    // (on, Connected) → one set with the typed password.
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    h.creds.take_log();
    h.connect_typed(PW, true);
    let w = h.work;
    h.state(connecting(w));
    h.state(connected(w));
    assert_eq!(h.wish(), WindowWish::Close);
    h.pump_until(|m| matches!(m, UiMsg::PasswordSaved { .. }));
    assert_eq!(h.sets(), [call("set", w, Some("alice"))]);
    assert_eq!(
        h.creds
            .inner
            .get(w, &user("alice"))
            .unwrap()
            .expose_secret(),
        PW
    );
    assert!(h.view().is_none());
    h.shutdown();

    // (off, Connected) → no set; an older item is left as it is.
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    let w = h.work;
    h.creds.inner.set(w, &user("alice"), &pw("older")).unwrap();
    h.creds.take_log();
    h.connect_typed(PW, false);
    h.state(connecting(w));
    h.state(connected(w));
    h.shutdown();
    assert_eq!(h.sets(), Vec::<String>::new());
    assert_eq!(
        h.creds
            .inner
            .get(w, &user("alice"))
            .unwrap()
            .expose_secret(),
        "older"
    );

    // (on, AuthFailed) → no set, reopened; (on, Exited{code}) → no set, closed.
    for (reason, open) in [(ExitReason::AuthFailed, true), (code(), false)] {
        let mut h = harness(TunnelState::Idle {});
        h.open_by_click();
        h.creds.take_log();
        h.connect_typed(PW, true);
        let w = h.work;
        h.state(connecting(w));
        h.state(exited(w, reason.clone(), false));
        assert_eq!(h.view().is_some(), open, "{reason:?}");
        h.shutdown();
        assert_eq!(h.sets(), Vec::<String>::new(), "{reason:?}");
    }
}

/// T43 (AC4, F1): the dialog's own `AuthFailed` reopens it once, empty, Remember as left, no new
/// check; a second `Connect` sends a second frame. Closed mid-connect → not reopened.
#[test]
fn auth_failed_reopens_then_second_connect() {
    let logs = ocui_test_support::capture_logs();
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.creds.inner.set(w, &user("alice"), &pw("stored")).unwrap();
    // A menu connect with the stored (wrong) password: trigger 2 opens the prompt.
    h.click(w);
    h.fake.wait_for("Connect", 1);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(connecting(w));
    h.state(exited(w, ExitReason::AuthFailed, false));
    h.pump_probe();
    assert!(
        h.view().unwrap().remember,
        "a stored item prefills Remember"
    );
    // The user turns Remember off and tries again.
    h.creds.take_log();
    h.wish();
    h.connect_typed("wrong-again", false);
    h.state(connecting(w));
    h.state(exited(w, ExitReason::AuthFailed, false));
    let v = h.view().unwrap();
    assert!(v.failed && v.field && !v.connect);
    assert!(!v.remember, "Remember as the user left it");
    assert_eq!(h.wish(), WindowWish::Show);
    let opened = logs.text().matches("password_prompt_opened").count();
    assert_eq!(opened, 2, "{}", logs.text());
    assert!(
        !h.creds
            .take_log()
            .iter()
            .any(|c| c.starts_with("has_password(")),
        "no new check"
    );
    h.connect_typed(PW, false);
    assert_eq!(h.connects(), 3);
    assert_eq!(connect_frame(&h.fake, 2).1, PW);
    // Closed mid-connect: its AuthFailed doesn't reopen.
    h.state(connecting(w));
    h.prompt(PromptMsg::CloseRequested);
    assert!(h.view().is_none());
    h.state(exited(w, ExitReason::AuthFailed, false));
    assert!(h.view().is_none());
    h.shutdown();
}

/// T44 (AC1 trigger 2, D2): a menu connect rejected for its stored password opens the prompt
/// with the failure text; the check prefills Remember.
#[test]
fn menu_connect_auth_failed_opens_with_remember() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.creds.inner.set(w, &user("alice"), &pw("stored")).unwrap();
    h.click(w);
    h.fake.wait_for("Connect", 1);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(connecting(w));
    assert!(h.view().is_none());
    h.state(exited(w, ExitReason::AuthFailed, false));
    let v = h.view().unwrap();
    assert!(v.failed);
    assert!(!v.remember);
    h.pump_probe();
    assert!(h.view().unwrap().remember);
    h.shutdown();
    // Other exits open nothing.
    for r in [code(), ExitReason::CookieRejected] {
        let mut h = harness(TunnelState::Idle {});
        let w = h.work;
        h.creds.inner.set(w, &user("alice"), &pw("stored")).unwrap();
        h.click(w);
        h.fake.wait_for("Connect", 1);
        h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
        h.state(connecting(w));
        h.state(exited(w, r.clone(), false));
        assert!(h.view().is_none(), "{r:?}");
        h.shutdown();
    }
}

/// T45 (AC5): each give-up for `AuthFailed` opens the prompt exactly once.
#[test]
fn give_up_opens_once_per_give_up() {
    let logs = ocui_test_support::capture_logs();
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    for round in 1..=2 {
        h.state(connecting(w));
        h.state(connected(w));
        h.state(exited(w, ExitReason::AuthFailed, true));
        h.pump_until(is_auth_give_up);
        assert!(h.view().unwrap().failed, "round {round}");
        assert_eq!(
            logs.text().matches("password_prompt_opened").count(),
            round,
            "{}",
            logs.text()
        );
        h.prompt(PromptMsg::Cancel);
        assert!(h.view().is_none());
    }
    h.shutdown();
    assert_eq!(h.connects(), 0);
}

/// T46 (AC7): a trigger while the prompt is open reuses the one prompt.
#[test]
fn second_trigger_reuses_dialog() {
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    assert_eq!(h.wish(), WindowWish::Show);
    h.type_pw(PW);
    let home = h.home;
    // Home's Tunnel ended on an auth failure: the Reconnect policy gives up (trigger 3).
    h.state(exited(home, ExitReason::AuthFailed, true));
    h.pump_until(is_auth_give_up);
    let v = h.view().unwrap();
    assert_eq!(v.title, "Connect to Home");
    assert_eq!(v.body, "Password for bob");
    assert!(v.failed && !v.connect, "the field is emptied");
    assert_eq!(h.wish(), WindowWish::Show, "the same window is focused");
    h.shutdown();
    assert_eq!(h.connects(), 0);
}

fn is_auth_give_up(m: &UiMsg) -> bool {
    matches!(
        m,
        UiMsg::Reconnect(Some(ocui_core::reconnect::ReconnectView::GaveUp {
            reason: ocui_core::reconnect::GiveUpReason::AuthFailed,
            ..
        }))
    )
}

/// T47 (AC6): Cancel sends and stores nothing.
#[test]
fn cancel_sends_and_stores_nothing() {
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    h.wish();
    h.type_pw(PW);
    h.prompt(PromptMsg::SetRemember(true));
    h.creds.take_log();
    h.prompt(PromptMsg::Cancel);
    assert_eq!(h.wish(), WindowWish::Close);
    assert!(h.view().is_none());
    h.shutdown();
    assert_eq!(h.connects(), 0);
    assert_eq!(h.sets(), Vec::<String>::new());
}

/// T48 (AC8, §8b, F5): the planted password only in the `Connect` frame; no personal data in
/// the logs; every new event carries its listed fields only.
#[test]
fn planted_password_only_in_connect_frame() {
    let logs = ocui_test_support::capture_logs();
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.open_by_click();
    // A Remember connect → Connected → set (failing Locked: the note line).
    h.creds.fail("set", CredentialError::Locked);
    h.connect_typed(PW, true);
    h.state(connecting(w));
    h.state(connected(w));
    h.pump_until(|m| matches!(m, UiMsg::PasswordSaved { .. }));
    h.state(TunnelState::Idle {});
    // An AuthFailed reopen, then Cancel.
    h.open_by_click();
    h.connect_typed(PW, true);
    h.state(connecting(w));
    h.state(exited(w, ExitReason::AuthFailed, false));
    h.prompt(PromptMsg::Cancel);
    h.shutdown();
    let text = logs.text();
    for event in [
        "password_prompt_opened",
        "password_prompt_closed",
        "password_prompt_connect",
        "password_saved",
    ] {
        assert!(text.contains(event), "{event} missing: {text}");
    }
    for bad in [PW, "alice", "Work", "vpn.example.com"] {
        assert!(!text.contains(bad), "{bad} in {text}");
    }
    let fields = |event: &str| -> Vec<Vec<String>> {
        text.lines()
            .filter(|l| l.contains(&format!("event=\"{event}\"")))
            .map(|l| {
                let body = l.split_once(": ").map_or(l, |(_, b)| b);
                body.split(' ')
                    .filter_map(|kv| kv.split_once('=').map(|(k, _)| k.to_owned()))
                    .collect()
            })
            .collect()
    };
    let allowed: [(&str, &[&str]); 4] = [
        (
            "password_prompt_opened",
            &["event", "profile_id", "cause", "reused"],
        ),
        ("password_prompt_closed", &["event", "profile_id", "reason"]),
        ("password_prompt_connect", &["event", "profile_id"]),
        (
            "password_saved",
            &["event", "profile_id", "outcome", "error"],
        ),
    ];
    for (event, keys) in allowed {
        for line in fields(event) {
            for k in &line {
                assert!(keys.contains(&k.as_str()), "{event}: field {k}");
            }
        }
    }
    for f in h.fake.frames() {
        let has_pw = f.raw.windows(PW.len()).any(|w| w == PW.as_bytes());
        assert_eq!(has_pw, f.kind == "Connect", "{} frame", f.kind);
    }
    for m in &h.handled {
        assert!(!m.contains(PW), "{m}");
    }
}

/// T49 (§13 line 8): the Keychain check and `set` run on the `settings-worker` thread.
#[test]
fn keychain_calls_run_on_the_worker() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.open_by_click();
    h.connect_typed(PW, true);
    h.state(connecting(w));
    h.state(connected(w));
    h.pump_until(|m| matches!(m, UiMsg::PasswordSaved { .. }));
    h.shutdown();
    let threads = h.creds.take_threads();
    let mine = std::thread::current().name().unwrap_or("").to_owned();
    let ops: Vec<_> = threads
        .iter()
        .filter(|(op, _)| *op == "set" || *op == "has_password")
        .collect();
    assert!(ops.iter().any(|(op, _)| *op == "set"), "{threads:?}");
    assert!(
        ops.iter().any(|(op, _)| *op == "has_password"),
        "{threads:?}"
    );
    for (op, t) in ops {
        assert_eq!(t, "settings-worker", "{op}");
        assert_ne!(*t, mine);
    }
}

/// T50 (§8): a `Locked` store keeps the Tunnel and shows the note; a stalled `set` doesn't
/// hold the controller.
#[test]
fn locked_keychain_keeps_tunnel_and_notes() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.open_by_click();
    h.creds.fail("set", CredentialError::Locked);
    let gate = Gate::closed();
    h.creds.stall("set", Arc::clone(&gate));
    h.connect_typed(PW, true);
    h.state(connecting(w));
    h.state(connected(w));
    gate.wait_entered();
    // The worker waits in `set`; the controller keeps handling messages.
    let t = Instant::now();
    assert_eq!(h.handle(UiMsg::Tick), Control::Continue);
    h.state(connected(w));
    assert!(t.elapsed() < Duration::from_secs(1));
    gate.open();
    h.pump_until(|m| matches!(m, UiMsg::PasswordSaved { .. }));
    assert_eq!(
        h.item(MenuId::Note),
        Some((false, false, "Password not saved: Keychain locked".into()))
    );
    assert!(h.status().starts_with("Work · 10.0.0.1"), "{}", h.status());
    h.shutdown();
    assert_eq!(h.fake.of_kind("Disconnect").len(), 0);
}

/// T51 (§8): the Profile deleted in Settings closes the prompt; nothing is sent.
#[test]
fn profile_deleted_closes_dialog() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.open_by_click();
    h.wish();
    h.type_pw(PW);
    assert_eq!(h.handle(UiMsg::Menu("settings".into())), Control::Continue);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    while h
        .ctl()
        .settings()
        .is_some_and(settings_model::SettingsState::is_busy)
    {
        h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    }
    h.handle(UiMsg::Settings(SettingsMsg::Select(w)));
    while h
        .ctl()
        .settings()
        .is_some_and(settings_model::SettingsState::is_busy)
    {
        h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    }
    h.handle(UiMsg::Settings(SettingsMsg::DeleteClicked));
    h.handle(UiMsg::Settings(SettingsMsg::Answer(
        settings_model::PromptChoice::Confirm,
    )));
    h.pump_until(|m| {
        matches!(m, UiMsg::SettingsDone(r) if matches!(r.outcome, settings_model::Outcome::Deleted { .. }))
    });
    assert!(h.view().is_none());
    assert_eq!(h.wish(), WindowWish::Close);
    h.shutdown();
    assert_eq!(h.connects(), 0);
}

/// T52 (§8): another Profile can't be connected from the menu while the prompt is open.
#[test]
fn other_profile_refused_while_open() {
    let mut h = harness(TunnelState::Idle {});
    h.creds
        .inner
        .set(h.home, &user("bob"), &pw("bobs"))
        .unwrap();
    h.open_by_click();
    let home = h.home;
    assert_eq!(
        h.item(MenuId::Profile(home)),
        Some((false, false, "Home".into()))
    );
    h.click(home);
    assert_eq!(h.view().unwrap().title, "Connect to Work");
    h.shutdown();
    assert_eq!(h.connects(), 0);
}

/// T53 (§4c, §8b): Quit while the prompt's `Connect` is in flight stores nothing.
#[test]
fn quit_mid_connect_stores_nothing() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.open_by_click();
    h.connect_typed(PW, true);
    h.state(connecting(w));
    h.creds.take_log();
    let c = h.handle(UiMsg::Menu("quit".into()));
    // Connecting → the Quit question → Disconnect and Quit waits; a Connected now stores nothing.
    assert!(h.view().is_none());
    assert_eq!(h.wish(), WindowWish::Close);
    if c == Control::Continue {
        h.state(connected(w));
    }
    h.shutdown();
    assert_eq!(h.sets(), Vec::<String>::new());
}

/// T54 (§8 boundary): 1024 bytes are sent; 1025 show the error and send nothing.
#[test]
fn password_1024_bytes_boundary() {
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    h.type_pw(&"a".repeat(1025));
    h.prompt(PromptMsg::Connect);
    assert_eq!(h.view().unwrap().error, Some("At most 1024 bytes"));
    assert_eq!(h.connects(), 0);
    let max = "b".repeat(1024);
    h.connect_typed(&max, false);
    assert_eq!(connect_frame(&h.fake, 0).1, max);
    h.shutdown();
}

/// T55 (D2, concurrency): a check answer that arrives after the prompt switched Profile is
/// ignored. Work's check is held on the worker thread while the prompt switches to Home.
#[test]
fn stale_probe_ignored() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    let home = h.home;
    h.creds.inner.set(w, &user("alice"), &pw("stored")).unwrap();
    let gate = Gate::closed();
    h.creds.stall("has_password", Arc::clone(&gate));
    h.click(w);
    h.fake.wait_for("Connect", 1);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(connecting(w));
    h.state(exited(w, ExitReason::AuthFailed, false));
    assert_eq!(h.view().unwrap().title, "Connect to Work");
    gate.wait_entered();
    h.state(exited(home, ExitReason::AuthFailed, true));
    h.pump_until(is_auth_give_up);
    assert_eq!(h.view().unwrap().title, "Connect to Home");
    gate.open();
    h.pump_probe();
    assert!(!h.view().unwrap().remember, "Work's late answer is ignored");
    h.pump_probe();
    assert!(!h.view().unwrap().remember, "Home has no item");
    h.shutdown();
    let probes: Vec<_> = h
        .creds
        .take_log()
        .into_iter()
        .filter(|c| c.starts_with("has_password("))
        .collect();
    assert_eq!(
        probes,
        [
            call("has_password", w, Some("alice")),
            call("has_password", home, Some("bob"))
        ]
    );
}

/// T59 (F2): a Tunnel started by another route closes a prompt that waits for input.
#[test]
fn tunnel_up_by_another_route_closes_dialog() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.open_by_click();
    h.wish();
    h.type_pw(PW);
    h.prompt(PromptMsg::SetRemember(true));
    h.creds.take_log();
    h.state(connecting(w));
    assert!(h.view().is_none());
    assert_eq!(h.wish(), WindowWish::Close);
    h.state(connected(w));
    h.shutdown();
    assert_eq!(h.connects(), 0);
    assert_eq!(h.sets(), Vec::<String>::new());
}

/// Fix round 2 (r1 F1): when the prompt's window can't be opened, the tray reports it; the
/// prompt closes for each trigger, nothing is sent or stored and the menu is usable again.
#[test]
fn window_open_failure_unfreezes_menu() {
    for trigger in 1..=3 {
        let mut h = harness(TunnelState::Idle {});
        let w = h.work;
        let home = h.home;
        match trigger {
            1 => {
                h.open_by_click();
            }
            2 => {
                h.creds.inner.set(w, &user("alice"), &pw("stored")).unwrap();
                h.click(w);
                h.fake.wait_for("Connect", 1);
                h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
                h.state(connecting(w));
                h.state(exited(w, ExitReason::AuthFailed, false));
            }
            _ => {
                h.state(exited(w, ExitReason::AuthFailed, true));
                h.pump_until(is_auth_give_up);
            }
        }
        assert!(h.view().is_some(), "trigger {trigger}");
        assert_eq!(h.wish(), WindowWish::Show, "trigger {trigger}");
        assert_eq!(h.item(MenuId::Profile(home)).map(|i| i.0), Some(false));
        let frames = h.connects();
        h.creds.take_log();
        // The tray's `EguiWindow::open` failed.
        h.ctl().prompt_window_failed();
        assert!(h.view().is_none(), "trigger {trigger}");
        assert_eq!(h.wish(), WindowWish::None, "trigger {trigger}");
        for p in [w, home] {
            assert_eq!(
                h.item(MenuId::Profile(p)).map(|i| i.0),
                Some(true),
                "trigger {trigger}"
            );
        }
        // A later Tick or state changes nothing; a Connected stores nothing.
        h.handle(UiMsg::Tick);
        h.state(connected(w));
        h.shutdown();
        assert_eq!(h.connects(), frames, "trigger {trigger}");
        assert_eq!(h.sets(), Vec::<String>::new(), "trigger {trigger}");
    }
}

fn suspended(id: ProfileId) -> TunnelState {
    TunnelState::Suspended {
        profile_id: id,
        at: wall_now(),
    }
}

/// Task 014 post-merge (S5): the Helper reports `Suspended` (the Mac slept; the wake run found no
/// saved password and gave up). A menu Connect opens the prompt; a re-sent `Suspended` leaves
/// it open; its `Connect` sends one frame with the typed password (allowed from `Suspended`);
/// a `Suspended` before its `Connecting` is ignored, one after it closes the prompt with no
/// `Store` and no reopen.
#[test]
fn prompt_connect_from_suspended() {
    let mut h = harness(TunnelState::Idle {});
    let w = h.work;
    h.publish(suspended(w));
    h.pump_until(|m| {
        matches!(
            m,
            UiMsg::Reconnect(Some(ocui_core::reconnect::ReconnectView::GaveUp { .. }))
        )
    });
    assert!(h.view().is_none(), "a suspend opens no prompt");
    h.open_by_click();
    assert!(!h.view().unwrap().failed);
    h.state(suspended(w));
    assert!(h.view().is_some(), "Editing survives a re-sent Suspended");
    let before = h.connects();
    h.connect_typed(PW, true);
    assert_eq!(h.connects(), before + 1);
    assert_eq!(connect_frame(&h.fake, before), (w, PW.to_owned()));
    h.state(suspended(w));
    assert!(h.view().is_some(), "the start state re-sent is ignored");
    h.state(connecting(w));
    h.wish();
    h.state(suspended(w));
    assert!(h.view().is_none(), "a Suspended after Connecting closes");
    assert_eq!(h.wish(), WindowWish::Close);
    h.state(exited(w, ExitReason::AuthFailed, false));
    assert!(h.view().is_none(), "no reopen after the suspend");
    h.shutdown();
    assert!(h.sets().is_empty(), "nothing stored");
}

/// Task 015 T30: the prompt's Connect refused by the Helper (`SpawnFailed`) posts exactly one
/// `Couldn't connect` notice.
#[test]
fn prompt_connect_refused_posts_one_notice() {
    let mut h = harness(TunnelState::Idle {});
    h.open_by_click();
    assert_eq!(h.notifier.posts().len(), 0);
    h.fake.script(fake_helper::Script::Reply(Reply::Refused {
        error: ocui_core::ipc::TunnelError::SpawnFailed,
    }));
    h.connect_typed(PW, false);
    while h.notifier.posts().is_empty() {
        let msg = h.rx.recv_timeout(WAIT).expect("no message within 10 s");
        h.handle(msg);
    }
    let end = Instant::now() + Duration::from_millis(300);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match h.rx.recv_timeout(left) {
            Ok(msg) => {
                h.handle(msg);
            }
            Err(_) => break,
        }
    }
    assert_eq!(
        h.notifier.titles(),
        ["Couldn't connect to Work: openconnect could not start"]
    );
    h.shutdown();
}

/// Task 029 CF-prompt-submit-while-remove (plan fix F1): the prompt's `Connect` while a Helper
/// removal runs sends no `Connect`; the prompt closes (start refused) and the removal runs once.
#[test]
fn prompt_connect_refused_while_helper_removal_runs() {
    use ocui_core::helper_setup::{HelperOp, InstallOutcome};
    let installer =
        installer_fake::RecordingInstaller::new("/Applications/A.app", InstallOutcome::Done);
    installer.hold();
    let mut h = harness_with(
        TunnelState::Idle {},
        Some(agent::ui::controller::HelperSetupDeps {
            installer: installer.clone(),
            app_version: env!("CARGO_PKG_VERSION").parse().unwrap(),
            translocated: false,
        }),
    );
    if !h.handled.iter().any(|m| m.starts_with("HelperChecked")) {
        h.pump_until(|m| matches!(m, UiMsg::HelperChecked(_)));
    }
    h.open_by_click();
    h.handle(UiMsg::HelperRequest(HelperOp::Remove));
    installer.wait_runs(1);
    h.type_pw(PW);
    h.prompt(PromptMsg::Connect);
    assert_eq!(h.view(), None, "the start was refused: the prompt closed");
    let end = Instant::now() + Duration::from_millis(300);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(msg) = h.rx.recv_timeout(left) {
            h.handle(msg);
        }
    }
    assert_eq!(h.connects(), 0);
    assert_eq!(installer.runs().len(), 1);
    installer.release();
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    h.shutdown();
}
