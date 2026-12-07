//! Task 029 CF-*: the controller's Helper check and Helper ops against the fake Helper (a test
//! socket) and a recording installer, driven message by message on the test thread.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/fake_helper.rs"]
#[allow(dead_code, reason = "shared support module")]
mod fake_helper;
#[path = "support/hotkeys.rs"]
mod hotkeys;
#[path = "support/installer_fake.rs"]
mod installer_fake;
#[path = "support/launcher.rs"]
#[allow(dead_code, reason = "shared support module")]
mod launcher;
#[path = "support/notifier.rs"]
#[allow(dead_code, reason = "shared support module")]
mod notifier;
#[path = "support/wifi.rs"]
#[allow(dead_code, reason = "shared support module")]
mod wifi;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{
    Control, Controller, ControllerDeps, Desktop, HelperSetupDeps, wall_now,
};
use fake_helper::FakeHelper;
use installer_fake::RecordingInstaller;
use ocui_core::credentials::{CredentialStore, MemoryCredentialStore, Password};
use ocui_core::helper_setup::{FailCode, HelperOp, InstallOutcome};
use ocui_core::ipc::{TunnelState, Version};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_core::redact::SecretString;
use ocui_core::ui_model::{MenuId, QuitChoice};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const WAIT: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_millis(300);
const BUNDLE: &str = "/Applications/My App.app";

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

fn app_version() -> Version {
    env!("CARGO_PKG_VERSION").parse().unwrap()
}

/// The install argv written out by hand (AC 2).
fn install_text() -> String {
    "do shell script \"/bin/bash '/Applications/My App.app/Contents/Resources/helper/install.sh' '501'\" with prompt \"OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up.\" with administrator privileges".to_owned()
}

#[derive(Clone, Default)]
struct FakeDesktop;

impl Desktop for FakeDesktop {
    fn app_in_front(&self) -> bool {
        true
    }
    fn mismatch_alert(&self, _name: &str) -> ocui_core::trust_model::MismatchChoice {
        ocui_core::trust_model::MismatchChoice::Cancel
    }
    fn ask_quit(&self) -> QuitChoice {
        QuitChoice::DisconnectAndQuit
    }
    fn open_folder(&self, _dir: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<PathBuf> {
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

struct H {
    ctl: Option<Controller>,
    rx: Receiver<UiMsg>,
    tx: Sender<UiMsg>,
    installer: Arc<RecordingInstaller>,
}

/// A controller on the socket `socket` (absent: no Helper), with the recording installer;
/// `backoff_unit` is one backoff second.
fn harness(socket: &Path, installer: Arc<RecordingInstaller>, backoff_unit: Duration) -> H {
    let (tx, rx) = mpsc::channel();
    let p = work();
    let store = MemoryCredentialStore::new();
    store
        .set(
            p.id(),
            p.fields().username(),
            &Password::parse(SecretString::from("pw-029".to_owned())).unwrap(),
        )
        .unwrap();
    let store: Arc<dyn CredentialStore> = Arc::new(store);
    let ctl = Controller::new(ControllerDeps {
        helper: HelperEndpoint::socket(socket.to_str().unwrap().parse().unwrap()),
        profiles: vec![p],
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
        desktop: Box::new(FakeDesktop),
        sink: Arc::new(ChanSink(Mutex::new(tx.clone()))),
        log_dir: None,
        now: Instant::now(),
        first_event_deadline: Duration::from_secs(5),
        backoff_unit,
        clock: agent::runtime::reconnect::SystemClock,
        random: Box::new(agent::runtime::reconnect::StdRandom::new()),
        marker_dir: None,
        monitors: Vec::new(),
        suspend_wait: Duration::from_secs(10),
        notifier: notifier::RecordingNotifier::new(notifier::Mode::Grant).boxed(),
        totp_clock: Arc::new(agent::runtime::totp::SystemTotpClock),
        launcher: launcher::FakeLauncher::new(),
        sso_deadline: Duration::from_secs(300),
        wifi: wifi::none(),
        wifi_timeout: Duration::from_secs(2),
        location: wifi::no_location(),
        history: agent::runtime::history_worker::HistoryDeps::none(),
        hotkeys: hotkeys::FakeHotkeys::new().boxed(),
        helper_setup: Some(HelperSetupDeps {
            installer: installer.clone(),
            app_version: app_version(),
            translocated: false,
        }),
    })
    .unwrap();
    H {
        ctl: Some(ctl),
        rx,
        tx,
        installer,
    }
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

    fn pump_checked(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::HelperChecked(_)));
    }

    /// Pumps until both a `HelperChecked` and a `State` were applied, in either order.
    fn pump_checked_and_state(&mut self) {
        let (mut checked, mut state) = (false, false);
        while !(checked && state) {
            let msg = self
                .rx
                .recv_timeout(WAIT)
                .expect("no worker message within 10 s");
            checked |= matches!(msg, UiMsg::HelperChecked(_));
            state |= matches!(msg, UiMsg::State(_));
            self.handle(msg);
        }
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

    fn item(&self, id: MenuId) -> Option<(bool, String)> {
        self.ctl
            .as_ref()
            .unwrap()
            .view(Instant::now())
            .item(id)
            .map(|(e, _, l)| (e, l.to_owned()))
    }

    fn status(&self) -> String {
        self.ctl.as_ref().unwrap().view(Instant::now()).status
    }

    fn profile_enabled(&self) -> bool {
        self.item(MenuId::Profile(id())).unwrap().0
    }

    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

fn menu(id: MenuId) -> UiMsg {
    UiMsg::Menu(id.to_string())
}

/// A socket path in a temp dir where no Helper listens.
fn absent_socket() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helper.sock");
    (dir, path)
}

/// CF-start-check: at start the controller checks the Helper (`Hello`, `Ping`); a current
/// Helper adds no item and Connect stays enabled.
#[test]
fn start_check_with_a_current_helper() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut h = harness(
        fake.path(),
        RecordingInstaller::new(BUNDLE, InstallOutcome::Done),
        Duration::from_millis(1),
    );
    h.pump_checked_and_state();
    assert_eq!(fake.wait_for("Ping", 1).len(), 1);
    assert_eq!(h.item(MenuId::HelperAction), None);
    assert!(h.profile_enabled());
    assert_eq!(
        h.ctl().helper_row().unwrap().status,
        format!("Installed, version {}", app_version())
    );
    h.shutdown();
}

/// CF-version-mismatch (AC 4): another `Pong` version, or a refused `Hello`, shows
/// `Update Helper…` and disables Connect.
#[test]
fn version_mismatch_offers_update() {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    fake.set_version(Version {
        major: 0,
        minor: 0,
        patch: 1,
    });
    let mut h = harness(
        fake.path(),
        RecordingInstaller::new(BUNDLE, InstallOutcome::Done),
        Duration::from_millis(1),
    );
    h.pump_until(|m| matches!(m, UiMsg::State(_)));
    h.drain_quiet();
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((true, "Update Helper…".to_owned()))
    );
    assert!(!h.profile_enabled());
    h.shutdown();

    let old = FakeHelper::start(Some(TunnelState::Idle {}));
    old.refuse_hello();
    let mut h = harness(
        old.path(),
        RecordingInstaller::new(BUNDLE, InstallOutcome::Done),
        Duration::from_millis(1),
    );
    h.pump_checked();
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((true, "Update Helper…".to_owned()))
    );
    assert_eq!(
        h.ctl().helper_row().unwrap().status,
        format!("Outdated (unknown, app {})", app_version())
    );
    h.shutdown();
}

/// AC 1 + CF-install-argv (AC 2) + CF-install-enables-connect (AC 2, D12): no Helper → the
/// install status and item; `Install Helper…` runs exactly the fixed argv once; after `Done`
/// the check finds the Helper and the nudged subscription brings `Connect` up well before its
/// 60 s backoff.
#[test]
fn install_from_missing_to_connect() {
    let (dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let at = socket.clone();
    let started: Arc<Mutex<Option<FakeHelper>>> = Arc::default();
    let slot = Arc::clone(&started);
    installer.on_run(move || {
        *slot.lock().unwrap() = Some(FakeHelper::start_at(&at, Some(TunnelState::Idle {})));
    });
    let mut h = harness(&socket, installer, Duration::from_secs(60));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    h.pump_checked();
    assert_eq!(h.status(), "Install the Helper to connect");
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((true, "Install Helper…".to_owned()))
    );
    assert!(!h.profile_enabled());
    h.handle(menu(MenuId::HelperAction));
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((false, "Installing…".to_owned()))
    );
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    assert_eq!(
        h.installer.runs(),
        [vec![
            "/usr/bin/osascript".to_owned(),
            "-e".to_owned(),
            install_text()
        ]]
    );
    h.pump_until(|m| matches!(m, UiMsg::State(_)));
    h.drain_quiet();
    assert_eq!(h.item(MenuId::HelperAction), None);
    assert!(h.profile_enabled());
    assert_eq!(h.installer.runs().len(), 1);
    h.shutdown();
    drop(dir);
}

/// Task 043 T17 (AC 6, round 2 F2), task 045.02 T25: with no Helper the popover's `Install
/// Helper…` (the card's action since task 045.02) sends the click that runs the install once.
#[test]
fn popover_install_row_runs_install() {
    let (dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let mut h = harness(&socket, installer, Duration::from_secs(60));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    h.pump_checked();
    let view = h.ctl.as_ref().unwrap().view(Instant::now());
    let popover = ocui_core::popover::PopoverModel::of(&view);
    assert_eq!(popover.status, "Install the Helper to connect");
    // Task 045.02 T25 (ruling Q5): the action is the card's, in the switch's place; no row.
    assert!(!popover.actions.iter().any(|r| r.label == "Install Helper…"));
    let action = popover.action.expect("Install Helper… card action");
    assert_eq!(action.label, "Install Helper…");
    assert!(action.enabled && action.closes);
    h.handle(UiMsg::Menu(action.target.unwrap().to_string()));
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    assert_eq!(
        h.installer.runs(),
        [vec![
            "/usr/bin/osascript".to_owned(),
            "-e".to_owned(),
            install_text()
        ]]
    );
    h.shutdown();
    drop(dir);
}

/// CF-remove-runs-uninstall (AC 5): Settings `Remove…` runs `uninstall.sh` with no uid and sends
/// the Helper no `KillSwitchOff` (the uninstall script releases the kill switch after bootout;
/// task 029 round 2, sec F1).
#[test]
fn remove_runs_uninstall_without_kill_switch_off() {
    let fake = Arc::new(FakeHelper::start(Some(TunnelState::Idle {})));
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let seen: Arc<Mutex<Vec<usize>>> = Arc::default();
    let (f, s) = (Arc::clone(&fake), Arc::clone(&seen));
    installer.on_run(move || s.lock().unwrap().push(f.of_kind("KillSwitchOff").len()));
    let mut h = harness(fake.path(), installer, Duration::from_millis(1));
    h.pump_checked();
    h.handle(UiMsg::HelperRequest(HelperOp::Remove));
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    assert_eq!(*seen.lock().unwrap(), [0]);
    let runs = h.installer.runs();
    assert_eq!(runs.len(), 1);
    assert!(
        runs[0][2].starts_with(
            "do shell script \"/bin/bash '/Applications/My App.app/Contents/Resources/helper/uninstall.sh'\""
        ),
        "{}",
        runs[0][2]
    );
    h.drain_quiet();
    assert_eq!(fake.of_kind("KillSwitchOff").len(), 0);
    h.shutdown();
}

/// Sec F1 (round 2, the reviewer's probe): a Remove of every outcome sends no `KillSwitchOff`,
/// so one that is cancelled, refused or fails leaves the kill switch as it was.
#[test]
fn rev_remove_not_done_keeps_kill_switch() {
    use ocui_core::helper_setup::Refusal;
    for outcome in [
        InstallOutcome::Cancelled,
        InstallOutcome::Refused(Refusal::NotBundled),
        InstallOutcome::Refused(Refusal::OutsideBundle),
        InstallOutcome::Refused(Refusal::OsascriptUnpinned),
        InstallOutcome::Failed(FailCode(2)),
        InstallOutcome::Done,
    ] {
        let fake = Arc::new(FakeHelper::start(Some(TunnelState::Idle {})));
        let installer = RecordingInstaller::new(BUNDLE, outcome);
        let mut h = harness(fake.path(), installer, Duration::from_millis(1));
        h.pump_checked();
        h.handle(UiMsg::HelperRequest(HelperOp::Remove));
        h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
        h.drain_quiet();
        assert_eq!(fake.of_kind("KillSwitchOff").len(), 0, "{outcome:?}");
        h.shutdown();
    }
}

/// CF-tray-and-settings-once (§13 concurrency): the tray click and the Settings request sent at
/// once from two threads (a barrier) while the installer holds → one run.
#[test]
fn tray_and_settings_at_once_run_once() {
    let (dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Cancelled);
    installer.hold();
    let mut h = harness(&socket, installer, Duration::from_secs(60));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    h.pump_checked();
    let barrier = Arc::new(Barrier::new(2));
    let senders: Vec<_> = [
        menu(MenuId::HelperAction),
        UiMsg::HelperRequest(HelperOp::Install),
    ]
    .into_iter()
    .map(|msg| {
        let (tx, b) = (h.tx.clone(), Arc::clone(&barrier));
        std::thread::spawn(move || {
            b.wait();
            tx.send(msg).unwrap();
        })
    })
    .collect();
    for t in senders {
        t.join().unwrap();
    }
    h.pump_until(|m| matches!(m, UiMsg::Menu(_) | UiMsg::HelperRequest(_)));
    h.pump_until(|m| matches!(m, UiMsg::Menu(_) | UiMsg::HelperRequest(_)));
    h.installer.wait_runs(1);
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 1);
    h.installer.release();
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 1);
    // Cancelled: nothing changed, no note.
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((true, "Install Helper…".to_owned()))
    );
    assert_eq!(h.item(MenuId::HelperNote), None);
    h.shutdown();
    drop(dir);
}

/// CF-stalled-installer (§13 UI thread) and CF-quit-while-installing: with the installer held,
/// each `handle` returns at once, the menu shows `Installing…`, and Quit exits without waiting.
#[test]
fn stalled_installer_keeps_the_ui_responsive() {
    let (dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    installer.hold();
    let mut h = harness(&socket, installer, Duration::from_secs(60));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    h.pump_checked();
    let t = Instant::now();
    h.handle(menu(MenuId::HelperAction));
    h.installer.wait_runs(1);
    h.handle(UiMsg::Tick);
    h.handle(menu(MenuId::ViewLogs));
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((false, "Installing…".to_owned()))
    );
    let t = Instant::now();
    assert_eq!(h.handle(menu(MenuId::Quit)), Control::Exit(0));
    assert!(t.elapsed() < Duration::from_secs(2));
    h.installer.release();
    h.shutdown();
    drop(dir);
}

/// CF-fail-no-stderr (AC 6): a failed install shows `Helper install failed (exit 3)`; the log
/// line carries the op, the outcome and the code only.
#[test]
fn failure_shows_the_code_only() {
    let logs = ocui_test_support::capture_logs();
    let (dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Failed(FailCode(3)));
    let mut h = harness(&socket, installer, Duration::from_secs(60));
    h.pump_until(|m| matches!(m, UiMsg::HelperDown));
    h.pump_checked();
    h.handle(menu(MenuId::HelperAction));
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    h.pump_checked();
    assert_eq!(
        h.item(MenuId::HelperNote),
        Some((false, "Helper install failed (exit 3)".to_owned()))
    );
    assert_eq!(
        h.ctl().helper_row().unwrap().note.as_deref(),
        Some("Helper install failed (exit 3)")
    );
    // A later failure of another kind, a refusal: the note's code is -1.
    h.installer.set_outcome(InstallOutcome::Refused(
        ocui_core::helper_setup::Refusal::OutsideBundle,
    ));
    h.handle(menu(MenuId::HelperAction));
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    assert_eq!(
        h.item(MenuId::HelperNote),
        Some((false, "Helper install failed (exit -1)".to_owned()))
    );
    h.shutdown();
    let text = logs.text();
    assert!(
        text.contains("event=\"helper_op\" op=\"install\" outcome=\"failed\" code=3"),
        "{text}"
    );
    assert!(
        text.contains("outcome=\"refused\" reason=\"outside_bundle\""),
        "{text}"
    );
    assert!(!text.contains("/Applications"), "{text}");
    assert!(!text.contains("/Users"), "{text}");
    drop(dir);
}

// ---- Task 029.01 UF-*: the in-app uninstall through the controller. ----

use agent::ui::controller::WindowWish;
use ocui_core::uninstall::{ConfirmMsg, UninstallPlan};

fn connected() -> TunnelState {
    TunnelState::Connected {
        profile_id: id(),
        ip: "10.0.0.2".parse().unwrap(),
        since: wall_now(),
    }
}

/// Opens the confirmation from Settings and checks the window wish.
fn open_confirm(h: &mut H) {
    h.handle(UiMsg::UninstallOpen);
    assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::Show);
    assert!(h.ctl().uninstall_view().is_some());
}

/// UF `uninstall_confirmed_runs_the_script_then_quits_with_the_plan` (AC1, §13.1): Confirm
/// runs `uninstall.sh` (no uid) through the admin prompt; `Done` quits with the plan.
#[test]
fn uninstall_confirmed_runs_the_script_then_quits_with_the_plan() {
    for remove_data in [false, true] {
        let fake = FakeHelper::start(Some(TunnelState::Idle {}));
        let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
        let mut h = harness(fake.path(), installer, Duration::from_millis(1));
        h.pump_checked();
        open_confirm(&mut h);
        if remove_data {
            h.handle(UiMsg::Uninstall(ConfirmMsg::ToggleRemoveData));
            assert!(h.ctl().uninstall_view().unwrap().remove_data);
        }
        assert_eq!(
            h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm)),
            Control::Continue
        );
        assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::Close);
        assert!(h.ctl().uninstall_view().is_none());
        let control = h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
        assert_eq!(control, Control::Exit(0));
        let runs = h.installer.runs();
        assert_eq!(runs.len(), 1);
        assert!(
            runs[0][2].starts_with(
                "do shell script \"/bin/bash '/Applications/My App.app/Contents/Resources/helper/uninstall.sh'\" with prompt"
            ),
            "{}",
            runs[0][2]
        );
        assert_eq!(
            h.ctl().take_finish_plan(),
            Some(UninstallPlan { remove_data })
        );
        // UF `finish_exit_releases_nothing_twice` (§9b 037): the plan is taken once.
        assert_eq!(h.ctl().take_finish_plan(), None);
        h.shutdown();
    }
}

/// UF `uninstall_disconnects_a_running_tunnel_before_the_prompt` (AC1, D3): with a connected
/// Tunnel, `Disconnect {}` reaches the Helper before the admin prompt runs; an idle Tunnel gets
/// no Disconnect.
#[test]
fn uninstall_disconnects_a_running_tunnel_before_the_prompt() {
    let fake = Arc::new(FakeHelper::start(Some(connected())));
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Cancelled);
    let seen: Arc<Mutex<Vec<usize>>> = Arc::default();
    let (f, s) = (Arc::clone(&fake), Arc::clone(&seen));
    installer.on_run(move || s.lock().unwrap().push(f.of_kind("Disconnect").len()));
    let mut h = harness(fake.path(), installer, Duration::from_millis(1));
    h.pump_checked_and_state();
    open_confirm(&mut h);
    h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    assert_eq!(*seen.lock().unwrap(), [1], "Disconnect sent before the run");
    h.shutdown();

    let fake = Arc::new(FakeHelper::start(Some(TunnelState::Idle {})));
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Cancelled);
    let mut h = harness(fake.path(), installer, Duration::from_millis(1));
    h.pump_checked_and_state();
    open_confirm(&mut h);
    h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    h.drain_quiet();
    assert_eq!(fake.of_kind("Disconnect").len(), 0);
    h.shutdown();
}

/// UF `cancel_at_the_confirmation_removes_nothing` (AC2, §13.3).
#[test]
fn cancel_at_the_confirmation_removes_nothing() {
    let fake = FakeHelper::start(Some(connected()));
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let mut h = harness(fake.path(), installer, Duration::from_millis(1));
    h.pump_checked_and_state();
    open_confirm(&mut h);
    h.handle(UiMsg::Uninstall(ConfirmMsg::ToggleRemoveData));
    assert_eq!(
        h.handle(UiMsg::Uninstall(ConfirmMsg::Cancel)),
        Control::Continue
    );
    assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::Close);
    assert!(h.ctl().uninstall_view().is_none());
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 0);
    assert_eq!(fake.of_kind("Disconnect").len(), 0);
    assert_eq!(h.ctl().take_finish_plan(), None);
    assert!(h.ctl().helper_row().unwrap().uninstall_enabled);
    // A message after the window closed does nothing.
    h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 0);
    h.shutdown();
}

/// UF `cancel_at_the_admin_prompt_keeps_the_app` (AC2, §13.3), UF `failed_script_…` (§13.4)
/// and UF `login_item_untouched_unless_done` (D17): every outcome but `Done` keeps the app
/// running with no plan; only `Failed` and `Refused` show a note.
#[test]
fn not_done_outcomes_keep_the_app_and_leave_no_plan() {
    use ocui_core::helper_setup::Refusal;
    let rows = [
        (InstallOutcome::Cancelled, None),
        (
            InstallOutcome::Failed(FailCode(3)),
            Some("Uninstall failed (exit 3)"),
        ),
        (
            InstallOutcome::Refused(Refusal::NotBundled),
            Some("Uninstall failed (exit -1)"),
        ),
    ];
    for (outcome, note) in rows {
        let (_dir, socket) = absent_socket();
        let installer = RecordingInstaller::new(BUNDLE, outcome);
        let mut h = harness(&socket, installer, Duration::from_millis(1));
        h.pump_checked();
        open_confirm(&mut h);
        h.handle(UiMsg::Uninstall(ConfirmMsg::ToggleRemoveData));
        h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
        let control = h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
        assert_eq!(control, Control::Continue, "{outcome:?}");
        assert_eq!(h.ctl().take_finish_plan(), None, "{outcome:?}");
        let row = h.ctl().helper_row().unwrap();
        assert_eq!(row.note.as_deref(), note, "{outcome:?}");
        assert!(row.uninstall_enabled, "{outcome:?}");
        // The popover's note row carries the same text.
        let item = h.item(MenuId::HelperNote).map(|(_, l)| l);
        assert_eq!(item.as_deref(), note, "{outcome:?}");
        h.shutdown();
    }
}

/// UF `uninstall_running_disables_the_button_and_a_second_click` (§13.8) and UF
/// `held_prompt_keeps_the_ui_responsive` (§4c UI thread): while the held prompt runs, `handle`
/// returned, the row and the tray item show `Uninstalling…` disabled, a second open or confirm
/// does nothing and the installer ran once.
#[test]
fn uninstall_running_disables_the_button_and_a_second_click() {
    let (_dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Cancelled);
    installer.hold();
    let mut h = harness(&socket, Arc::clone(&installer), Duration::from_millis(1));
    h.pump_checked();
    open_confirm(&mut h);
    h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
    assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::Close);
    installer.wait_runs(1);
    let row = h.ctl().helper_row().unwrap();
    assert!(!row.uninstall_enabled);
    assert_eq!(row.status, "Uninstalling…");
    assert_eq!(
        h.item(MenuId::HelperAction),
        Some((false, "Uninstalling…".to_owned()))
    );
    h.handle(UiMsg::UninstallOpen);
    assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::None);
    assert!(h.ctl().uninstall_view().is_none());
    h.handle(UiMsg::HelperRequest(HelperOp::Uninstall));
    h.handle(UiMsg::HelperRequest(HelperOp::Remove));
    installer.release();
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 1);
    h.shutdown();
}

/// Task 029.01: Settings can't start `Uninstall` without its confirmation, and a Remove that
/// runs keeps the confirmation closed.
#[test]
fn uninstall_needs_its_confirmation() {
    let (_dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Cancelled);
    installer.hold();
    let mut h = harness(&socket, Arc::clone(&installer), Duration::from_millis(1));
    h.pump_checked();
    h.handle(UiMsg::HelperRequest(HelperOp::Uninstall));
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 0);
    h.handle(menu(MenuId::HelperAction));
    installer.wait_runs(1);
    h.handle(UiMsg::UninstallOpen);
    assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::None);
    installer.release();
    h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    h.shutdown();
}

/// UF `confirmation_window_failed_closes_it`.
#[test]
fn confirmation_window_failed_closes_it() {
    let (_dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let mut h = harness(&socket, installer, Duration::from_millis(1));
    h.pump_checked();
    open_confirm(&mut h);
    h.ctl().uninstall_window_failed();
    assert!(h.ctl().uninstall_view().is_none());
    h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
    h.drain_quiet();
    assert_eq!(h.installer.runs().len(), 0);
    h.shutdown();
}

/// UF: a Quit while the confirmation is open closes it and runs nothing.
#[test]
fn quit_closes_the_confirmation() {
    let (_dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let mut h = harness(&socket, installer, Duration::from_millis(1));
    h.pump_checked();
    open_confirm(&mut h);
    assert_eq!(h.handle(menu(MenuId::Quit)), Control::Exit(0));
    assert_eq!(h.ctl().take_uninstall_wish(), WindowWish::Close);
    assert!(h.ctl().uninstall_view().is_none());
    assert_eq!(h.ctl().take_finish_plan(), None);
    h.shutdown();
}

/// UF `finish_exit_releases_nothing_twice` (§9b 037, round 2 F2): the uninstall's
/// `Control::Exit` removes the control socket this Agent bound; the later `shutdown` removes
/// nothing more (a socket another Agent bound at that path meanwhile stays), and the plan is
/// taken once.
#[test]
fn finish_exit_releases_nothing_twice() {
    let (_dir, socket) = absent_socket();
    let installer = RecordingInstaller::new(BUNDLE, InstallOutcome::Done);
    let mut h = harness(&socket, installer, Duration::from_millis(1));
    h.pump_checked();
    let data = tempfile::tempdir_in("/tmp").unwrap();
    std::fs::set_permissions(
        data.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    h.ctl().start_control_socket(Some(data.path()));
    let sock = data.path().join(ocui_core::control::CONTROL_SOCKET_NAME);
    assert!(sock.exists(), "bound");
    open_confirm(&mut h);
    h.handle(UiMsg::Uninstall(ConfirmMsg::Confirm));
    let control = h.pump_until(|m| matches!(m, UiMsg::HelperOpDone(..)));
    assert_eq!(control, Control::Exit(0));
    assert!(!sock.exists(), "removed at the uninstall's Exit");
    // Another Agent's socket at the same path after this one's Exit.
    let other = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    assert_eq!(
        h.ctl().take_finish_plan(),
        Some(UninstallPlan { remove_data: false })
    );
    assert_eq!(h.ctl().take_finish_plan(), None);
    h.shutdown();
    assert!(sock.exists(), "shutdown removed nothing twice");
    drop(other);
}
