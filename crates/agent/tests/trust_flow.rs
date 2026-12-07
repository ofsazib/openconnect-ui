//! Task 013 T38–T49, T53, T63: the Server fingerprint trust flow through the controller, with
//! the real Settings worker over a Profile store in a temp dir, a recording credential store, a
//! scripted mismatch alert (the `Desktop` fake) and the fake Helper, driven message by message on
//! the test thread.

#![forbid(unsafe_code)]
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
#[path = "support/login_fake.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fake")]
mod login_fake;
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

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, WindowWish, wall_now};
use fake_helper::{FakeHelper, Script};
use login_fake::FakeLoginItem;
use ocui_core::credentials::{CredentialStore, Password};
use ocui_core::ipc::{ExitReason, ProbeFailure, Reply, Request, TunnelState, decode_request};
use ocui_core::openconnect::{AuthInput, args};
use ocui_core::profile::{Fingerprint, Profile, ProfileId, ProfileStore};
use ocui_core::redact::SecretString;
use ocui_core::settings_model::{PromptChoice, SettingsMsg, Text};
use ocui_core::trust_model::{MismatchChoice, TrustMsg, TrustView};
use ocui_core::ui_model::{MenuId, QuitChoice};
use ocui_test_support::capture_logs;
use recording::{Gate, Recording, RepoProbe, TempRepo};

const WAIT: Duration = Duration::from_secs(10);
const PW: &str = "PLANTED-pw-013";
const SERVER: &str = "vpn.example.com";
/// The pin stored before a test runs.
const S: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
/// The pin the server presents.
const P: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";
/// Another presented pin.
const P2: &str = "pin-sha256:b3RoZXItcGluLWZvci10aGUtcmFjZS10MDEzLXRzdCE=";

fn fp(s: &str) -> Fingerprint {
    Fingerprint::try_from(s).unwrap()
}

/// The `Desktop` fake: the mismatch alert answers from a script (default `Cancel`) and records
/// the names it was shown for.
#[derive(Clone, Default)]
struct FakeDesktop {
    answers: Arc<Mutex<VecDeque<MismatchChoice>>>,
    alerts: Arc<Mutex<Vec<String>>>,
}

impl Desktop for FakeDesktop {
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::KeepRunning
    }
    fn open_folder(&self, _: &Path) -> bool {
        true
    }
    fn app_in_front(&self) -> bool {
        true
    }
    fn mismatch_alert(&self, name: &str) -> MismatchChoice {
        self.alerts.lock().unwrap().push(name.to_owned());
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(MismatchChoice::Cancel)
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

struct H {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    desktop: FakeDesktop,
    creds: Arc<Recording>,
    probe: Arc<RepoProbe>,
    fake: FakeHelper,
    dir: PathBuf,
    launcher: Arc<launcher::FakeLauncher>,
}

/// A controller over a repo seeded with `(name, user, pin)` Profiles (each with a saved
/// password), the fake Helper streaming `Idle`.
fn harness(seed: &[(&str, &str, Option<&str>)]) -> (H, Vec<ProfileId>) {
    harness_auth(seed, "password")
}

/// [`harness`] with every seeded Profile's `auth` set to `auth` (task 020: `"sso"`).
fn harness_auth(seed: &[(&str, &str, Option<&str>)], auth: &str) -> (H, Vec<ProfileId>) {
    harness_setup(seed, auth, None)
}

/// [`harness_auth`] with the Helper install set up (task 029).
fn harness_setup(
    seed: &[(&str, &str, Option<&str>)],
    auth: &str,
    helper_setup: Option<agent::ui::controller::HelperSetupDeps>,
) -> (H, Vec<ProfileId>) {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut repo = TempRepo::new();
    let ids: Vec<ProfileId> = seed
        .iter()
        .map(|(n, u, pin)| {
            repo.store
                .add(&ocui_core::profile::ProfileInput {
                    name: (*n).into(),
                    server_url: SERVER.into(),
                    username: (*u).into(),
                    server_fingerprint: pin.map(Into::into),
                    auth: Some(auth.into()),
                    ..ocui_core::profile::ProfileInput::default()
                })
                .unwrap()
        })
        .collect();
    let profiles = repo.store.list().to_vec();
    let dir = repo.dir.path().to_owned();
    let probe = Arc::clone(&repo.probe);
    let creds = Recording::new();
    for p in &profiles {
        creds
            .inner
            .set(
                p.id(),
                p.fields().username(),
                &Password::parse(SecretString::from(PW.to_owned())).unwrap(),
            )
            .unwrap();
    }
    let (tx, rx) = mpsc::channel();
    let desktop = FakeDesktop::default();
    let fake_launcher = launcher::FakeLauncher::new();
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
        login_item: FakeLoginItem::new(0),
        desktop: Box::new(desktop.clone()),
        sink: Arc::new(ChanSink(Mutex::new(tx))),
        log_dir: None,
        now: Instant::now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit: Duration::from_millis(1),
        clock: agent::runtime::reconnect::SystemClock,
        random: Box::new(agent::runtime::reconnect::StdRandom::new()),
        marker_dir: None,
        monitors: Vec::new(),
        suspend_wait: Duration::from_secs(10),
        notifier: notifier::RecordingNotifier::new(notifier::Mode::Grant).boxed(),
        totp_clock: std::sync::Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: fake_launcher.clone(),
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
        desktop,
        creds,
        probe,
        fake,
        dir,
        launcher: fake_launcher,
    };
    h.pump_until(|m| matches!(m, UiMsg::State(_)));
    // The driver's one report on the first state (task 022) comes after it; taking it here keeps
    // the messages each test then waits for in a fixed order.
    h.pump_until(|m| matches!(m, UiMsg::FirstStateTaken { .. }));
    (h, ids)
}

impl H {
    fn ctl(&mut self) -> &mut Controller {
        self.ctl.as_mut().unwrap()
    }
    fn handle(&mut self, msg: UiMsg) -> Control {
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
    fn click(&mut self, id: ProfileId) {
        assert_eq!(
            self.handle(UiMsg::Menu(format!("profile:{id}"))),
            Control::Continue
        );
    }
    fn trust(&mut self, msg: TrustMsg) -> Control {
        self.handle(UiMsg::Trust(msg))
    }
    /// Publishes `state` on the stream and feeds it to the controller.
    fn state(&mut self, state: TunnelState) {
        self.fake.publish(&Reply::StateChanged {
            state: state.clone(),
        });
        let want = state;
        self.pump_until(move |m| *m == UiMsg::State(want.clone()));
    }
    /// The Profiles as `profiles.toml` holds them now.
    fn stored(&self) -> Vec<Profile> {
        ProfileStore::open(&self.dir).list().to_vec()
    }
    fn stored_pin(&self, id: ProfileId) -> Option<String> {
        self.stored().iter().find(|p| p.id() == id).and_then(|p| {
            p.fields()
                .server_fingerprint()
                .map(|f| f.as_str().to_owned())
        })
    }
    fn item_enabled(&mut self, id: ProfileId) -> bool {
        self.ctl()
            .view(Instant::now())
            .item(MenuId::Profile(id))
            .is_some_and(|(e, _, _)| e)
    }
    fn status(&mut self) -> String {
        self.ctl().view(Instant::now()).status
    }
    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

/// The pins of each `Connect` frame the fake received, in order.
fn connect_pins(fake: &FakeHelper) -> Vec<Option<String>> {
    fake.of_kind("Connect")
        .iter()
        .map(|f| match decode_request(&f.raw).unwrap() {
            Request::Connect { profile, .. } => profile
                .profile()
                .fields()
                .server_fingerprint()
                .map(|p| p.as_str().to_owned()),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn exited(id: ProfileId, reason: ExitReason, at: u64, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id,
        reason,
        at,
        was_connected,
    }
}

fn mismatch(id: ProfileId, pin: &str, at: u64) -> TunnelState {
    exited(id, ExitReason::CertMismatch { pin: fp(pin) }, at, false)
}

/// Clicks a pinless Profile and answers its probe with `pin`; the first-use view is open.
fn probe_to_dialog(h: &mut H, id: ProfileId, pin: &str) {
    h.fake
        .script(Script::Reply(Reply::Fingerprint { pin: fp(pin) }));
    h.click(id);
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
}

/// T38 (AC1, AC3, §13 lines 1 and 3): the first connect probes (no `Connect`, no Keychain read);
/// the dialog shows the name, host and exact pin and freezes the Profile items; `Trust and
/// Connect` stores the pin and the next `Connect` carries it, so its argv has `--servercert`.
#[test]
fn first_connect_probes_then_trust_connects_with_pin() {
    let (mut h, ids) = harness(&[("Work", "alice", None)]);
    let work = ids[0];
    h.creds.take_log();
    probe_to_dialog(&mut h, work, P);
    assert_eq!(h.fake.of_kind("ProbeFingerprint").len(), 1);
    assert!(h.fake.of_kind("Connect").is_empty());
    assert_eq!(h.creds.take_log(), Vec::<String>::new(), "no Keychain call");
    let probe_frame = &h.fake.of_kind("ProbeFingerprint")[0].raw;
    assert!(!String::from_utf8_lossy(probe_frame).contains("secret"));
    assert_eq!(
        h.ctl().trust_view(),
        Some(TrustView::FirstUse {
            text: "Work · vpn.example.com".into(),
            pin: P.into()
        })
    );
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::Show);
    assert!(
        !h.item_enabled(work),
        "the menu is frozen while the dialog is open"
    );
    assert_eq!(h.stored_pin(work), None);
    h.trust(TrustMsg::Trust);
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::Close);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert_eq!(h.stored_pin(work).as_deref(), Some(P));
    assert_eq!(connect_pins(&h.fake), vec![Some(P.to_owned())]);
    let saved = h.stored().into_iter().find(|p| p.id() == work).unwrap();
    let argv: Vec<String> = args::build(saved.fields(), AuthInput::Password)
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(argv.contains(&format!("--servercert={P}")));
    h.shutdown();
}

/// T39 (AC3): `Cancel`, `CloseRequested` (and Return/Escape, which the view maps to `Cancel`)
/// store nothing and send no `Connect`; the menu unfreezes.
#[test]
fn cancel_stores_nothing_and_sends_no_connect() {
    for msg in [TrustMsg::Cancel, TrustMsg::CloseRequested] {
        let (mut h, ids) = harness(&[("Work", "alice", None)]);
        let work = ids[0];
        probe_to_dialog(&mut h, work, P);
        h.probe.take_log();
        h.trust(msg);
        assert_eq!(h.ctl().trust_view(), None);
        assert!(h.item_enabled(work));
        assert_eq!(h.probe.take_log(), Vec::<String>::new(), "{msg:?}");
        assert_eq!(h.stored_pin(work), None);
        assert!(h.fake.of_kind("Connect").is_empty());
        h.shutdown();
    }
}

/// T40 (AC4): a Profile with a stored pin connects at once, with that pin; no probe.
#[test]
fn stored_pin_connects_without_probe() {
    let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
    h.click(ids[0]);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert!(h.fake.of_kind("ProbeFingerprint").is_empty());
    assert_eq!(connect_pins(&h.fake), vec![Some(S.to_owned())]);
    h.shutdown();
}

/// T41 (AC5, §13 mismatch line): `Exited{CertMismatch}` with a stored pin, from a user connect and
/// from a connected Tunnel (010's give-up path), shows the critical alert once; `Cancel` stores
/// nothing and sends nothing; `Show Details…` opens the replace view, where `Trust New Key` does
/// nothing until the checkbox is ticked; then the new pin is stored and one `Connect` carries it.
#[test]
fn mismatch_alert_then_two_step_trust() {
    for was_connected in [false, true] {
        let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
        let work = ids[0];
        let t = wall_now();
        h.click(work);
        h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
        h.state(TunnelState::Connecting { profile_id: work });
        // Cancel.
        h.state(exited(
            work,
            ExitReason::CertMismatch { pin: fp(P) },
            t,
            was_connected,
        ));
        assert_eq!(*h.desktop.alerts.lock().unwrap(), vec!["Work".to_owned()]);
        assert_eq!(h.ctl().trust_view(), None);
        assert_eq!(h.stored_pin(work).as_deref(), Some(S));
        assert_eq!(
            h.fake.of_kind("Connect").len(),
            1,
            "no reconnect, no Connect"
        );
        // The same exit re-sent: no second alert.
        h.state(TunnelState::Idle {});
        h.state(exited(
            work,
            ExitReason::CertMismatch { pin: fp(P) },
            t,
            was_connected,
        ));
        assert_eq!(h.desktop.alerts.lock().unwrap().len(), 1);
        // A new connect and its exit: Show Details… → the replace view.
        h.click(work);
        h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
        h.state(TunnelState::Connecting { profile_id: work });
        h.desktop
            .answers
            .lock()
            .unwrap()
            .push_back(MismatchChoice::ShowDetails);
        h.state(exited(
            work,
            ExitReason::CertMismatch { pin: fp(P) },
            t + 1,
            was_connected,
        ));
        assert_eq!(h.desktop.alerts.lock().unwrap().len(), 2);
        match h.ctl().trust_view() {
            Some(TrustView::Replace {
                stored,
                presented,
                confirmed: false,
                ..
            }) => assert_eq!((stored.as_str(), presented.as_str()), (S, P)),
            other => panic!("{other:?}"),
        }
        h.probe.take_log();
        h.trust(TrustMsg::TrustNewKey);
        assert_eq!(
            h.probe.take_log(),
            Vec::<String>::new(),
            "unconfirmed: nothing"
        );
        assert_eq!(h.stored_pin(work).as_deref(), Some(S));
        h.trust(TrustMsg::SetConfirmed(true));
        h.trust(TrustMsg::TrustNewKey);
        h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
        assert_eq!(h.stored_pin(work).as_deref(), Some(P));
        assert_eq!(
            connect_pins(&h.fake),
            vec![Some(S.to_owned()), Some(S.to_owned()), Some(P.to_owned())]
        );
        h.shutdown();
    }
}

/// T42 (§2): `CertUntrusted` with no stored pin opens the first-use dialog with that pin (the pin
/// was cleared in Settings after the Agent's `Connect` of the same server).
#[test]
fn untrusted_without_pin_opens_trust_dialog() {
    let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
    let work = ids[0];
    h.click(work);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(TunnelState::Connecting { profile_id: work });
    h.handle(UiMsg::Menu("settings".into()));
    settle(&mut h);
    h.handle(UiMsg::Settings(SettingsMsg::ClearFingerprint));
    h.handle(UiMsg::Settings(SettingsMsg::Save));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert_eq!(h.stored_pin(work), None);
    h.state(exited(
        work,
        ExitReason::CertUntrusted { pin: fp(P) },
        wall_now(),
        false,
    ));
    assert!(h.desktop.alerts.lock().unwrap().is_empty());
    assert_eq!(
        h.ctl().trust_view(),
        Some(TrustView::FirstUse {
            text: "Work · vpn.example.com".into(),
            pin: P.into()
        })
    );
    h.trust(TrustMsg::Trust);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert_eq!(h.stored_pin(work).as_deref(), Some(P));
    h.shutdown();
}

/// T43 (AC6): a probe that read no pin shows the menu error and opens no dialog.
#[test]
fn probe_failure_shows_menu_error() {
    for reason in [ProbeFailure::Timeout, ProbeFailure::Network] {
        let (mut h, ids) = harness(&[("Work", "alice", None)]);
        h.fake.script(Script::Reply(Reply::ProbeFailed { reason }));
        h.click(ids[0]);
        h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
        assert_eq!(h.status(), "Error: could not read the server fingerprint");
        assert_eq!(h.ctl().trust_view(), None);
        assert!(h.item_enabled(ids[0]));
        assert!(h.fake.of_kind("Connect").is_empty());
        h.shutdown();
    }
}

/// T44 (AC8): `Clear` in Settings, then Save, makes the next connect probe again.
#[test]
fn clearing_the_pin_makes_the_next_connect_probe() {
    let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
    let work = ids[0];
    h.handle(UiMsg::Menu("settings".into()));
    settle(&mut h);
    h.handle(UiMsg::Settings(SettingsMsg::ClearFingerprint));
    h.handle(UiMsg::Settings(SettingsMsg::Save));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert_eq!(h.stored_pin(work), None);
    h.click(work);
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    assert_eq!(h.fake.of_kind("ProbeFingerprint").len(), 1);
    assert!(h.fake.of_kind("Connect").is_empty());
    h.shutdown();
}

fn settle(h: &mut H) {
    while h
        .ctl()
        .settings()
        .is_some_and(ocui_core::settings_model::SettingsState::is_busy)
    {
        h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    }
}

/// T45 (§8): two Profiles for the same server pin on their own.
#[test]
fn two_profiles_same_server_pin_separately() {
    let (mut h, ids) = harness(&[("Work", "alice", None), ("Work 2", "bob", None)]);
    probe_to_dialog(&mut h, ids[0], P);
    h.trust(TrustMsg::Trust);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert_eq!(h.stored_pin(ids[0]).as_deref(), Some(P));
    assert_eq!(h.stored_pin(ids[1]), None);
    h.state(TunnelState::Connecting { profile_id: ids[0] });
    h.state(TunnelState::Idle {});
    h.click(ids[1]);
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    assert_eq!(h.fake.of_kind("ProbeFingerprint").len(), 2);
    h.shutdown();
}

/// T46 (§8): the key changing between probe and connect → the connect's `CertMismatch` shows the
/// loud alert, not the first-use dialog.
#[test]
fn key_change_after_trust_is_the_loud_alert() {
    let (mut h, ids) = harness(&[("Work", "alice", None)]);
    let work = ids[0];
    probe_to_dialog(&mut h, work, P);
    h.trust(TrustMsg::Trust);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(TunnelState::Connecting { profile_id: work });
    h.state(mismatch(work, P2, 9));
    assert_eq!(*h.desktop.alerts.lock().unwrap(), vec!["Work".to_owned()]);
    assert_eq!(h.ctl().trust_view(), None);
    assert_eq!(h.stored_pin(work).as_deref(), Some(P));
    h.shutdown();
}

/// T47 (§4c OS states): quitting with the dialog open stores nothing and closes the window.
#[test]
fn quit_with_dialog_open_stores_nothing() {
    let (mut h, ids) = harness(&[("Work", "alice", None)]);
    probe_to_dialog(&mut h, ids[0], P);
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::Show);
    h.probe.take_log();
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Exit(0));
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::Close);
    assert_eq!(h.ctl().trust_view(), None);
    h.shutdown();
    assert_eq!(h.probe.take_log(), Vec::<String>::new());
    assert_eq!(h.stored_pin(ids[0]), None);
}

/// T48 (Guard 2 races): the Profile deleted, or its server edited, while the dialog is open →
/// `Trust` stores nothing, shows the notice and sends no `Connect`.
#[test]
fn profile_changed_under_the_dialog() {
    for change in ["delete", "server"] {
        let (mut h, ids) = harness(&[("Work", "alice", None), ("Home", "bob", None)]);
        let work = ids[0];
        probe_to_dialog(&mut h, work, P);
        h.handle(UiMsg::Menu("settings".into()));
        settle(&mut h);
        h.handle(UiMsg::Settings(SettingsMsg::Select(work)));
        settle(&mut h);
        if change == "delete" {
            h.handle(UiMsg::Settings(SettingsMsg::DeleteClicked));
            h.handle(UiMsg::Settings(SettingsMsg::Answer(PromptChoice::Confirm)));
        } else {
            match h.ctl().settings_form().unwrap().server {
                Text::Edit(s) => *s = "other.example.com".into(),
                Text::Show(_) => panic!("server not editable"),
            }
            h.handle(UiMsg::Settings(SettingsMsg::Save));
        }
        h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
        h.trust(TrustMsg::Trust);
        h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
        assert_eq!(
            h.status(),
            "Error: the server fingerprint could not be saved",
            "{change}"
        );
        assert!(
            h.stored()
                .iter()
                .all(|p| p.fields().server_fingerprint().is_none())
        );
        assert!(h.fake.of_kind("Connect").is_empty(), "{change}");
        h.shutdown();
    }
}

/// T49 (sibling Settings Save): (a) the pin reaches a dirty form, then Save keeps it; (b) the
/// `Pin` job queued behind a stalled worker, then a Save of the stale dirty form queued after it:
/// the worker runs Pin then Save and the pin stays; the continued `Connect` carries it.
#[test]
fn trust_under_a_dirty_form_keeps_the_pin() {
    for order in ["pinned-then-save", "pin-then-stale-save"] {
        let (mut h, ids) = harness(&[("Work", "alice", None)]);
        let work = ids[0];
        h.handle(UiMsg::Menu("settings".into()));
        settle(&mut h);
        match h.ctl().settings_form().unwrap().name {
            Text::Edit(s) => *s = "Work renamed".into(),
            Text::Show(_) => panic!("name not editable"),
        }
        probe_to_dialog(&mut h, work, P);
        if order == "pinned-then-save" {
            h.trust(TrustMsg::Trust);
            h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
            h.handle(UiMsg::Settings(SettingsMsg::Save));
            h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
        } else {
            let gate = Gate::closed();
            *h.probe.gate.lock().unwrap() = Some(Arc::clone(&gate));
            h.trust(TrustMsg::Trust);
            gate.wait_entered();
            h.handle(UiMsg::Settings(SettingsMsg::Save));
            *h.probe.gate.lock().unwrap() = None;
            gate.open();
            h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
            h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
        }
        let saved = h.stored().into_iter().find(|p| p.id() == work).unwrap();
        assert_eq!(saved.fields().name().as_str(), "Work renamed", "{order}");
        assert_eq!(
            saved
                .fields()
                .server_fingerprint()
                .map(|f| f.as_str().to_owned()),
            Some(P.to_owned()),
            "{order}"
        );
        h.fake.wait_for("Connect", 1);
        assert_eq!(connect_pins(&h.fake), vec![Some(P.to_owned())], "{order}");
        h.shutdown();
    }
}

/// T53 (invariant No personal data in logs): the trust flow's log lines carry the Profile id and
/// kinds; never the Profile name, the host or a pin.
#[test]
fn trust_logs_carry_ids_only() {
    let logs = capture_logs();
    let (mut h, ids) = harness(&[("MarkerName", "alice", None)]);
    probe_to_dialog(&mut h, ids[0], P);
    h.trust(TrustMsg::Trust);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(mismatch(ids[0], P2, 5));
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("probe_requested"), "{text}");
    assert!(text.contains("server_fingerprint_mismatch"), "{text}");
    assert!(text.contains(&ids[0].to_string()), "{text}");
    for secret in ["MarkerName", SERVER, P, P2, PW] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

/// T63 (F3): a `Connect` refused with `Busy` shows the busy notice and ends the click.
#[test]
fn connect_refused_busy_shows_notice() {
    let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
    h.fake.script(Script::Reply(Reply::Refused {
        error: ocui_core::ipc::TunnelError::Busy,
    }));
    h.click(ids[0]);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert_eq!(h.status(), "Error: the Helper is busy, try again");
    assert!(h.item_enabled(ids[0]));
    h.shutdown();
}

/// Opens Settings on `id` and saves its server as `server` (the form's other fields as they
/// are); waits for the save's result.
fn edit_server(h: &mut H, id: ProfileId, server: &str) {
    if h.ctl().settings().is_none() {
        h.handle(UiMsg::Menu("settings".into()));
        settle(h);
    }
    h.handle(UiMsg::Settings(SettingsMsg::Select(id)));
    settle(h);
    match h.ctl().settings_form().unwrap().server {
        Text::Edit(s) => *s = server.into(),
        Text::Show(_) => panic!("server not editable"),
    }
    h.handle(UiMsg::Settings(SettingsMsg::Save));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
}

/// T48b (round 2, F1 probe path, the review's permanent test): the server edited while the probe
/// is in flight → no dialog for the new host, the notice, nothing stored, no `Connect`, even
/// after a `Trust` message.
#[test]
fn server_edited_during_the_probe_is_not_trusted_for_the_new_server() {
    let (mut h, ids) = harness(&[("Work", "alice", None)]);
    let work = ids[0];
    h.handle(UiMsg::Menu("settings".into()));
    settle(&mut h);
    h.fake.hold();
    h.fake
        .script(Script::Reply(Reply::Fingerprint { pin: fp(P) }));
    h.click(work);
    edit_server(&mut h, work, "other.example.com");
    h.probe.take_log();
    h.fake.release();
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    assert_eq!(h.ctl().trust_view(), None);
    assert_eq!(h.ctl().take_trust_wish(), WindowWish::None);
    assert_eq!(
        h.status(),
        "Error: the server fingerprint could not be saved"
    );
    h.trust(TrustMsg::Trust);
    assert_eq!(h.probe.take_log(), Vec::<String>::new(), "no Pin job");
    assert_eq!(h.stored_pin(work), None);
    assert!(h.item_enabled(work), "the menu is not frozen");
    assert!(h.fake.of_kind("Connect").is_empty());
    h.shutdown();
}

/// What a T48c row does before the certificate exit (closed list).
#[derive(Debug, Clone, Copy)]
enum Before {
    /// Connect, the server unchanged (the control row).
    Connected,
    /// Connect, then the server edited in Settings while connected (`Keep` keeps the pin).
    EditedWhileConnected,
    /// No `Connect` this run (the exit is the start state after an Agent restart).
    NoConnect,
    /// Connect, then the user's Disconnect.
    Disconnected,
    /// Connect, then edited and edited back to the same server.
    EditedBack,
}

/// T48c (round 2, F1 `Exited` path, sibling table): a certificate exit is paired with the server
/// of the Agent's one `Connect` frame since the Profile's last exit; when that server is not the
/// Profile's current one, or there is none, no alert or dialog opens and nothing is stored.
#[test]
fn certificate_exit_is_paired_with_the_connected_server() {
    let rows = [
        (Before::Connected, true),
        (Before::EditedWhileConnected, false),
        (Before::NoConnect, false),
        (Before::Disconnected, false),
        (Before::EditedBack, true),
    ];
    for (before, alerts) in rows {
        for untrusted in [false, true] {
            let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
            let work = ids[0];
            if !matches!(before, Before::NoConnect) {
                h.click(work);
                h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
                h.state(TunnelState::Connecting { profile_id: work });
            }
            match before {
                Before::EditedWhileConnected => edit_server(&mut h, work, "other.example.com"),
                Before::EditedBack => {
                    edit_server(&mut h, work, "other.example.com");
                    edit_server(&mut h, work, SERVER);
                }
                Before::Disconnected => {
                    h.handle(UiMsg::Menu(format!("profile:{work}")));
                    h.pump_until(|m| matches!(m, UiMsg::DisconnectDone(..)));
                    h.state(TunnelState::Idle {});
                }
                Before::Connected | Before::NoConnect => {}
            }
            h.probe.take_log();
            let reason = if untrusted {
                ExitReason::CertUntrusted { pin: fp(P) }
            } else {
                ExitReason::CertMismatch { pin: fp(P) }
            };
            h.state(exited(work, reason, wall_now(), false));
            let shown = h.desktop.alerts.lock().unwrap().len();
            assert_eq!(
                shown,
                usize::from(alerts),
                "{before:?} untrusted={untrusted}"
            );
            assert_eq!(h.ctl().trust_view(), None, "{before:?}");
            assert_eq!(h.probe.take_log(), Vec::<String>::new(), "{before:?}");
            assert_eq!(h.stored_pin(work).as_deref(), Some(S), "{before:?}");
            h.shutdown();
        }
    }
}

/// T55 (§9b 012 dialog connect, §8 012 row; Known limit 7 now covered): the password prompt's
/// `Connect` of a Profile with no stored pin runs the probe and the trust dialog; the typed
/// password is never sent, and no Keychain read is made for it.
#[test]
fn prompt_connect_of_a_pinless_profile_probes_first() {
    use ocui_core::password_prompt::PromptMsg;
    use ocui_core::settings_model::Secret as Field;
    let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
    let work = ids[0];
    // No saved password: the menu connect opens the prompt.
    h.creds
        .inner
        .delete(
            work,
            &ocui_core::profile::Username::try_from("alice").unwrap(),
        )
        .unwrap();
    h.click(work);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert!(h.ctl().prompt_view().is_some(), "the prompt opened");
    // The pin is cleared while the prompt is open.
    h.handle(UiMsg::Menu("settings".into()));
    settle(&mut h);
    h.handle(UiMsg::Settings(SettingsMsg::ClearFingerprint));
    h.handle(UiMsg::Settings(SettingsMsg::Save));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert_eq!(h.stored_pin(work), None);
    assert!(h.ctl().prompt_view().is_some(), "the prompt stays open");
    h.fake
        .script(Script::Reply(Reply::Fingerprint { pin: fp(P) }));
    match h.ctl().prompt_edit() {
        Some(Field::Edit(b)) => {
            b.insert_text(PW, 0);
        }
        _ => panic!("the field is not editable"),
    }
    h.creds.take_log();
    h.handle(UiMsg::Prompt(PromptMsg::Connect));
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    assert_eq!(h.fake.of_kind("ProbeFingerprint").len(), 1);
    assert!(h.fake.of_kind("Connect").is_empty(), "no password sent");
    for f in h.fake.frames() {
        assert!(!String::from_utf8_lossy(&f.raw).contains(PW));
    }
    assert!(
        !h.creds
            .take_log()
            .iter()
            .any(|c| c.starts_with("get(") || c.starts_with("set(")),
        "no Keychain call for the typed password"
    );
    assert_eq!(h.ctl().prompt_view(), None, "the prompt closed");
    assert_eq!(
        h.ctl().trust_view(),
        Some(TrustView::FirstUse {
            text: "Work · vpn.example.com".into(),
            pin: P.into()
        })
    );
    h.shutdown();
}

/// T35b (task 020 review round 1, normal finding 1; §8 "No pin yet → 013's probe and trust dialog
/// run first, then the browser flow"): an unpinned SSO Profile probes, the trust dialog stores the
/// pin, and the continuation starts the sign-in: the launcher is entered once, no password is
/// read, no `Connect` with a password is sent, and the menu shows the sign-in status.
#[test]
fn sso_without_pin_probes_then_trust_starts_sign_in() {
    let (mut h, ids) = harness_auth(&[("Work", "alice", None)], "sso");
    let work = ids[0];
    h.creds.take_log();
    probe_to_dialog(&mut h, work, P);
    assert_eq!(h.fake.of_kind("ProbeFingerprint").len(), 1);
    assert_eq!(h.launcher.entered_count(), 0, "no sign-in before the trust");
    assert!(matches!(
        h.ctl().trust_view(),
        Some(TrustView::FirstUse { .. })
    ));
    h.trust(TrustMsg::Trust);
    h.pump_until(|m| matches!(m, UiMsg::SignInStarted(_)));
    assert_eq!(h.stored_pin(work).as_deref(), Some(P));
    assert_eq!(h.launcher.entered_count(), 1);
    assert_eq!(h.status(), "Signing in to Work in your browser…");
    let log = h.creds.take_log();
    assert!(
        !log.iter().any(|c| c.starts_with("get(")),
        "no password read: {log:?}"
    );
    assert!(
        h.fake.of_kind("Connect").is_empty(),
        "no Connect frame (so none with a password); no cookie yet"
    );
    h.shutdown();
}

/// Task 029 CF-trust-accept-while-missing (plan fix F1): `Trust and Connect` while the Helper is
/// missing stores the pin, and its continued Connect (the menu click) sends no `Connect`.
#[test]
fn trust_accept_while_helper_missing_sends_no_connect() {
    use ocui_core::helper_setup::{CheckError, InstallOutcome};
    let logs = capture_logs();
    let installer =
        installer_fake::RecordingInstaller::new("/Applications/A.app", InstallOutcome::Done);
    let (mut h, ids) = harness_setup(
        &[("Work", "alice", None)],
        "password",
        Some(agent::ui::controller::HelperSetupDeps {
            installer,
            app_version: env!("CARGO_PKG_VERSION").parse().unwrap(),
            translocated: false,
        }),
    );
    let work = ids[0];
    probe_to_dialog(&mut h, work, P);
    // Let the start-up check land, then report the Helper missing.
    let end = Instant::now() + Duration::from_millis(300);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(msg) = h.rx.recv_timeout(left) {
            h.handle(msg);
        }
    }
    h.handle(UiMsg::HelperChecked(Err(CheckError::NotRunning)));
    h.trust(TrustMsg::Trust);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    let end = Instant::now() + Duration::from_millis(300);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(msg) = h.rx.recv_timeout(left) {
            h.handle(msg);
        }
    }
    assert_eq!(h.stored_pin(work).as_deref(), Some(P));
    assert!(h.fake.of_kind("Connect").is_empty());
    assert_eq!(h.fake.of_kind("ProbeFingerprint").len(), 1);
    assert!(logs.text().contains("trusted_connect"), "{}", logs.text());
    h.shutdown();
}

/// Task 045.02 T24 (AC 4, ruling Q1): after a dismissed mismatch alert the popover offers
/// `Review fingerprint…`; it connects the Profile again, and that connect's certificate exit
/// opens the existing alert a second time; nothing is stored until `Trust New Key`.
#[test]
fn review_fingerprint_reconnects_and_alerts() {
    let (mut h, ids) = harness(&[("Work", "alice", Some(S))]);
    let work = ids[0];
    let t = wall_now();
    h.click(work);
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    h.state(TunnelState::Connecting { profile_id: work });
    h.state(mismatch(work, P, t));
    assert_eq!(h.desktop.alerts.lock().unwrap().len(), 1);
    let pop = ocui_core::popover::PopoverModel::of(&h.ctl().view(Instant::now()));
    let action = pop.action.expect("Failed card action");
    assert_eq!(action.label, "Review fingerprint…");
    assert!(action.enabled && !action.closes);
    let target = action.target.unwrap();
    assert_eq!(target, MenuId::Profile(work));
    h.probe.take_log();
    h.handle(UiMsg::Menu(target.to_string()));
    h.pump_until(|m| matches!(m, UiMsg::ConnectOutcome(..)));
    assert_eq!(h.fake.of_kind("Connect").len(), 2);
    h.state(TunnelState::Connecting { profile_id: work });
    h.desktop
        .answers
        .lock()
        .unwrap()
        .push_back(MismatchChoice::ShowDetails);
    h.state(mismatch(work, P, t + 1));
    assert_eq!(h.desktop.alerts.lock().unwrap().len(), 2);
    assert!(matches!(
        h.ctl().trust_view(),
        Some(TrustView::Replace { .. })
    ));
    assert_eq!(h.probe.take_log(), Vec::<String>::new(), "no Pin job");
    assert_eq!(h.stored_pin(work).as_deref(), Some(S));
    h.shutdown();
}
