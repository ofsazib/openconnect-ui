//! Task 011 T40–T46: the controller with the Settings window's state, its real worker thread, a
//! Profile store in a temp dir, a recording credential store and the fake Helper, driven message
//! by message on the test thread. Task 021 T22–T27 add the login-item worker over a fake login
//! item.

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

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use agent::ui::controller::{Control, Controller, ControllerDeps, Desktop, WindowWish, wall_now};
use agent::ui::settings_view;
use fake_helper::FakeHelper;
use login_fake::FakeLoginItem;
use ocui_core::credentials::CredentialError;
use ocui_core::ipc::{Reply, TunnelState};
use ocui_core::profile::ProfileId;
use ocui_core::settings_model::{
    ImportEdit, ImportMsg, PasswordBuffer, PromptChoice, Secret, Selected, SettingsMsg, Text,
};
use ocui_core::ui_model::{MenuId, QuitChoice};
use recording::{Gate, Recording, RepoProbe, TempRepo, call};

const PW: &str = "PLANTED-pw-011";
const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Default)]
struct FakeDesktop {
    asked: Arc<Mutex<usize>>,
    /// The file the picker answers with (task 033) and how often it was shown.
    chosen: Arc<Mutex<Option<PathBuf>>>,
    choose_calls: Arc<Mutex<usize>>,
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
        QuitChoice::Cancel
    }
    fn open_folder(&self, _: &Path) -> bool {
        true
    }
    fn choose_xml_file(&self) -> Option<PathBuf> {
        *self.choose_calls.lock().unwrap() += 1;
        self.chosen.lock().unwrap().clone()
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
    /// The Profile store's folder.
    dir: PathBuf,
}

/// A controller over a repo seeded with `seed` (name, username) and the fake Helper (Idle).
fn harness(seed: &[(&str, &str)]) -> (H, Vec<ProfileId>) {
    harness_with(seed, FakeLoginItem::new(0))
}

/// [`harness`] with this fake login item.
fn harness_with(seed: &[(&str, &str)], login: Arc<FakeLoginItem>) -> (H, Vec<ProfileId>) {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let mut repo = TempRepo::new();
    let ids = seed.iter().map(|(n, u)| repo.seed(n, u)).collect();
    let profiles = repo.store.list().to_vec();
    let probe = Arc::clone(&repo.probe);
    let dir = repo.dir.path().to_path_buf();
    let creds = Recording::new();
    let (tx, rx) = mpsc::channel();
    let desktop = FakeDesktop::default();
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
        login_item: login,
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
    let mut h = H {
        ctl: Some(ctl),
        rx,
        desktop,
        creds,
        probe,
        fake,
        dir,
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
    fn settings(&mut self, msg: SettingsMsg) -> Control {
        self.handle(UiMsg::Settings(msg))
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
    /// Feeds messages until the window has no job in flight.
    fn settle(&mut self) {
        while self
            .ctl()
            .settings()
            .is_some_and(ocui_core::settings_model::SettingsState::is_busy)
        {
            self.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
        }
    }
    fn open(&mut self) {
        assert_eq!(
            self.handle(UiMsg::Menu("settings".into())),
            Control::Continue
        );
        assert_eq!(self.ctl().take_window_wish(), WindowWish::Show);
        self.settle();
    }
    fn menu_item(&mut self, id: MenuId) -> Option<(bool, bool, String)> {
        self.ctl()
            .view(Instant::now())
            .item(id)
            .map(|(e, c, l)| (e, c, l.to_owned()))
    }
    fn shutdown(&mut self) {
        let _ = self.ctl.take().unwrap().shutdown();
    }
}

/// T40 (AC1): `Settings…` opens one window; choosing it again focuses the same one.
#[test]
fn settings_click_opens_one_window() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    assert_eq!(
        h.menu_item(MenuId::Settings),
        Some((true, false, "Settings…".into()))
    );
    h.open();
    assert_eq!(
        h.probe.take_log(),
        Vec::<String>::new(),
        "Load writes nothing"
    );
    *edit(h.ctl().settings_form().unwrap().name) = "Typed".into();
    h.handle(UiMsg::Menu("settings".into()));
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    assert!(!h.ctl().settings().unwrap().is_busy(), "no second Load");
    assert_eq!(h.ctl().settings().unwrap().form().fields.name, "Typed");
    h.shutdown();
}

/// T41 (§13-1, AC3): `+` → fill → Save writes the store and the menu shows the Profile.
#[test]
fn add_fill_save_refreshes_menu() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    h.settings(SettingsMsg::Add);
    {
        let f = h.ctl().settings_form().unwrap();
        *edit(f.name) = "Lab".into();
        *edit(f.server) = "lab.example.com".into();
        *edit(f.username) = "carol".into();
    }
    h.settings(SettingsMsg::SetRemember(true));
    typed(h.ctl().settings_form().unwrap().password).insert_text(PW, 0);
    h.creds.take_log();
    h.settings(SettingsMsg::Save);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert_eq!(h.probe.take_log(), ["add"]);
    let view = h.ctl().view(Instant::now());
    let lab = view
        .items
        .iter()
        .find_map(|i| match i {
            ocui_core::ui_model::ItemSpec::Item {
                id: MenuId::Profile(p),
                label,
                ..
            } if label == "Lab" => Some(*p),
            _ => None,
        })
        .expect("the menu lists the new Profile");
    let log = h.creds.take_log();
    assert_eq!(log[0], call("set", lab, Some("carol")));
    let sv = h.ctl().settings_view().unwrap();
    assert_eq!(sv.selected, Some(Selected::Existing(lab)));
    // Task 042: a stored password is the `In Keychain` row (no placeholder).
    assert_eq!(
        sv.password_row,
        ocui_core::settings_model::SecretRow::InKeychain
    );
    h.shutdown();
}

/// T42 (§8): a Profile deleted in Settings is gone from the menu first; a stale click on it
/// sends nothing.
#[test]
fn deleted_profile_click_does_nothing() {
    let (mut h, ids) = harness(&[("Work", "alice"), ("Home", "bob")]);
    let work = ids[0];
    h.open();
    h.settings(SettingsMsg::Select(work));
    h.settle();
    h.settings(SettingsMsg::DeleteClicked);
    h.settings(SettingsMsg::Answer(PromptChoice::Confirm));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert_eq!(h.menu_item(MenuId::Profile(work)), None);
    let status = h.ctl().view(Instant::now()).status;
    assert_eq!(
        h.handle(UiMsg::Menu(format!("profile:{work}"))),
        Control::Continue
    );
    assert_eq!(h.ctl().view(Instant::now()).status, status);
    assert!(h.fake.of_kind("Connect").is_empty());
    assert_eq!(
        h.creds.take_log().last().unwrap(),
        &call("delete_all", work, None)
    );
    h.shutdown();
}

/// A text field as the window edits it; panics when the state doesn't allow the edit.
fn edit(t: Text<'_>) -> &mut String {
    match t {
        Text::Edit(b) => b,
        Text::Show(_) => panic!("the field is not editable"),
    }
}

/// The password field as the window edits it; panics when the state doesn't allow the edit.
fn typed(s: Secret<'_>) -> &mut PasswordBuffer {
    match s {
        Secret::Edit(b) => b,
        Secret::Show(_) => panic!("the password field is not editable"),
    }
}

/// Runs one egui frame of the window from the controller's state; returns how long it took.
fn frame(ctx: &egui::Context, h: &mut H) -> Duration {
    let start = Instant::now();
    let view = h.ctl().settings_view().unwrap();
    let mut form = h.ctl().settings_form();
    ctx.run_ui(egui::RawInput::default(), |ui| {
        if let Some(form) = form.take() {
            let _ = settings_view::draw(ui, &view, form);
        }
    })
    .drop_without_applying_deltas();
    start.elapsed()
}

/// T43 (§13-11): a stalled store write and a stalled Keychain call don't stop the controller
/// or the window's frames.
#[test]
fn stalled_store_and_keychain_keep_frames() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    let ctx = egui::Context::default();
    // Task 045: the window's theme (fonts and text styles), as `tray` installs it.
    agent::ui::theme::install(&ctx);
    for (stall_repo, label) in [(true, "store"), (false, "keychain")] {
        let gate = Gate::closed();
        if stall_repo {
            *h.probe.gate.lock().unwrap() = Some(Arc::clone(&gate));
        } else {
            h.creds.stall("set", Arc::clone(&gate));
        }
        *edit(h.ctl().settings_form().unwrap().name) = format!("Work {label}");
        h.settings(SettingsMsg::SetRemember(true));
        typed(h.ctl().settings_form().unwrap().password).insert_text("pw", 0);
        h.settings(SettingsMsg::Save);
        gate.wait_entered();
        for _ in 0..20 {
            assert_eq!(h.handle(UiMsg::Tick), Control::Continue);
            assert!(frame(&ctx, &mut h) < Duration::from_secs(1), "{label}");
        }
        assert!(h.ctl().settings().unwrap().is_busy(), "{label}");
        gate.open();
        h.settle();
        *h.probe.gate.lock().unwrap() = None;
    }
    h.shutdown();
}

/// T44 (§13-13): Quit with the window open and unsaved edits exits without a prompt or a save.
#[test]
fn quit_with_window_open() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    *edit(h.ctl().settings_form().unwrap().name) = "Unsaved".into();
    h.settings(SettingsMsg::SetRemember(true));
    typed(h.ctl().settings_form().unwrap().password).insert_text(PW, 0);
    assert_eq!(h.handle(UiMsg::Menu("quit".into())), Control::Exit(0));
    assert_eq!(*h.desktop.asked.lock().unwrap(), 0);
    assert!(h.ctl().settings().is_none());
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Close);
    h.shutdown();
    assert_eq!(h.probe.take_log(), Vec::<String>::new());
    assert!(!h.creds.take_log().iter().any(|c| c.starts_with("set(")));
}

/// T45 (§13-10, AC11): the typed password and the username are in no log line, through add,
/// Save, a `Locked` set, a username move and Forget.
#[test]
fn no_password_in_logs() {
    let logs = ocui_test_support::capture_logs();
    let (mut h, ids) = harness(&[("Work", "planteduser")]);
    let work = ids[0];
    h.open();
    h.creds.fail("set", CredentialError::Locked);
    h.settings(SettingsMsg::SetRemember(true));
    typed(h.ctl().settings_form().unwrap().password).insert_text(PW, 0);
    h.settings(SettingsMsg::Save);
    h.settle();
    h.creds.heal();
    *edit(h.ctl().settings_form().unwrap().username) = "planteduser2".into();
    h.settings(SettingsMsg::SetRemember(true));
    typed(h.ctl().settings_form().unwrap().password).insert_text(PW, 0);
    h.settings(SettingsMsg::Save);
    h.settle();
    h.settings(SettingsMsg::ForgetClicked);
    h.settings(SettingsMsg::Answer(PromptChoice::Confirm));
    h.settle();
    let state_dbg = format!("{:?}", h.ctl().settings().unwrap());
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("settings_saved"), "{text}");
    assert!(text.contains("settings_keychain_failed"), "{text}");
    assert!(text.contains("settings_forgot"), "{text}");
    assert!(text.contains(&work.to_string()), "{text}");
    for planted in [PW, "planteduser"] {
        assert!(!text.contains(planted), "{planted} in {text}");
        assert!(!state_dbg.contains(planted), "{planted} in {state_dbg}");
    }
}

/// T46 (§2, AC5): the active Profile shows the note and can't be deleted.
#[test]
fn active_profile_note_and_delete() {
    let (mut h, ids) = harness(&[("Work", "alice")]);
    let work = ids[0];
    h.open();
    h.fake.publish(&Reply::StateChanged {
        state: TunnelState::Connected {
            profile_id: work,
            ip: "10.0.0.1".parse().unwrap(),
            since: wall_now(),
        },
    });
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Connected { .. })));
    let v = h.ctl().settings_view().unwrap();
    assert_eq!(v.note, Some("Changes apply on next connect"));
    assert!(!v.delete);
    assert_eq!(v.delete_tooltip, Some("Disconnect first"));
    assert!(v.rows.iter().any(|r| r.id == work && r.active));
    h.shutdown();
}

// ---- Task 033: the import sheet through the controller ----

const SECRET: &str = "PLANTED-SECRET-033";

fn import_msg(h: &mut H, msg: ImportMsg) -> Control {
    h.settings(SettingsMsg::Import(msg))
}

/// The sheet's paste box and username field as the window edits them.
fn sheet_edit(h: &mut H) -> (&mut PasswordBuffer, &mut String) {
    let form = h.ctl().settings_form().unwrap();
    let ImportEdit { paste, username } = form.import.expect("sheet open");
    match (paste, username) {
        (Secret::Edit(p), Text::Edit(u)) => (p, u),
        _ => panic!("the sheet is not editable"),
    }
}

fn sheet_view(h: &mut H) -> ocui_core::settings_model::ImportView {
    h.ctl().settings_view().unwrap().sheet.expect("sheet open")
}

/// T65 (AC5, §9b, §13 flow) and T67: Import… → picker → preview → uncheck one → Import writes
/// exactly the checked (renamed); the menu lists them; Cancel writes nothing; a cancelled
/// picker sends no job.
#[test]
fn import_flow_through_controller() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    let dir = tempfile::tempdir().unwrap();
    let xml = dir.path().join("p.xml");
    std::fs::write(
        &xml,
        "<AnyConnectProfile><ServerList>\
         <HostEntry><HostName>Work</HostName><HostAddress>w.example.com</HostAddress></HostEntry>\
         <HostEntry><HostName>Lab</HostName><HostAddress>l.example.com</HostAddress></HostEntry>\
         <HostEntry><HostName>Skip</HostName><HostAddress>s.example.com</HostAddress></HostEntry>\
         </ServerList></AnyConnectProfile>",
    )
    .unwrap();
    h.open();
    h.settings(SettingsMsg::OpenImport);
    // T67: a cancelled picker sends nothing.
    import_msg(&mut h, ImportMsg::ChooseFile);
    assert_eq!(*h.desktop.choose_calls.lock().unwrap(), 1);
    assert!(!sheet_view(&mut h).reading);
    *h.desktop.chosen.lock().unwrap() = Some(xml);
    import_msg(&mut h, ImportMsg::ChooseFile);
    assert_eq!(*h.desktop.choose_calls.lock().unwrap(), 2);
    assert!(sheet_view(&mut h).reading);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    let v = sheet_view(&mut h);
    let names: Vec<_> = v.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Work (imported)", "Lab", "Skip"]);
    import_msg(&mut h, ImportMsg::Toggle(2, false));
    sheet_edit(&mut h).1.push_str("bob");
    h.creds.take_log();
    h.probe.take_log();
    import_msg(&mut h, ImportMsg::Import);
    h.settle();
    assert_eq!(h.probe.take_log(), ["add_many(2)"]);
    assert_eq!(
        h.creds.take_log(),
        Vec::<String>::new(),
        "no password, no pin"
    );
    let sv = h.ctl().settings_view().unwrap();
    assert!(sv.sheet.is_none());
    assert_eq!(sv.banner.as_deref(), Some("Imported 2 Profiles"));
    let labels: Vec<String> = h
        .ctl()
        .view(Instant::now())
        .items
        .iter()
        .filter_map(|i| match i {
            ocui_core::ui_model::ItemSpec::Item {
                id: MenuId::Profile(_),
                label,
                ..
            } => Some(label.clone()),
            _ => None,
        })
        .collect();
    for want in ["Work", "Work (imported)", "Lab"] {
        assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
    }
    assert!(!labels.iter().any(|l| l == "Skip"));
    // Cancel after a preview writes nothing.
    h.settings(SettingsMsg::OpenImport);
    import_msg(&mut h, ImportMsg::ChooseFile);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    import_msg(&mut h, ImportMsg::Cancel);
    assert!(h.ctl().settings_view().unwrap().sheet.is_none());
    assert_eq!(h.probe.take_log(), Vec::<String>::new());
    h.shutdown();
}

/// T66 (§13 hostile shapes through the app): a billion-laughs file is refused with its message
/// and nothing written; a pasted secret reaches no stored file, view or log.
#[test]
fn hostile_inputs_through_controller() {
    // Started before the controller, so the worker thread logs into it too.
    let logs = ocui_test_support::capture_logs();
    let (mut h, _) = harness(&[("Work", "alice")]);
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/tests/fixtures/import");
    *h.desktop.chosen.lock().unwrap() =
        Some(PathBuf::from(format!("{fixtures}/billion_laughs.xml")));
    h.open();
    h.settings(SettingsMsg::OpenImport);
    import_msg(&mut h, ImportMsg::ChooseFile);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    let v = sheet_view(&mut h);
    assert!(v.status.unwrap().starts_with("This file has a DTD"));
    assert!(v.rows.is_empty());
    assert_eq!(h.probe.take_log(), Vec::<String>::new(), "nothing written");
    let line = format!(
        "openconnect --cookie={SECRET} -C {SECRET} --token-secret {SECRET} -u carol lab.example.com"
    );
    sheet_edit(&mut h).0.insert_text(&line, 0);
    import_msg(&mut h, ImportMsg::Read);
    assert!(sheet_edit(&mut h).0.is_empty(), "the paste box is cleared");
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    let v = sheet_view(&mut h);
    assert_eq!(v.rows.len(), 1);
    let shown = format!(
        "{:?} {:?}",
        v.rows
            .iter()
            .map(|r| (&r.name, &r.server, &r.username, &r.auth_group))
            .collect::<Vec<_>>(),
        v.not_imported
            .iter()
            .map(|r| (&r.item, &r.reason))
            .collect::<Vec<_>>()
    );
    assert!(!shown.contains(SECRET), "{shown}");
    assert!(shown.contains("--cookie"));
    let before = std::fs::read(h.dir.join("profiles.toml")).unwrap();
    import_msg(&mut h, ImportMsg::Import);
    h.settle();
    assert!(h.ctl().settings_view().unwrap().sheet.is_none());
    let stored = std::fs::read_to_string(h.dir.join("profiles.toml")).unwrap();
    assert!(stored.contains("carol") && stored.contains("lab.example.com"));
    assert!(!stored.contains(SECRET));
    assert_ne!(stored.as_bytes(), before.as_slice());
    h.shutdown();
    let text = logs.text();
    assert!(text.contains("import_saved"), "{text}");
    assert!(text.contains("refused=\"dtd\""), "{text}");
    assert!(!text.contains(SECRET));
}

/// T62 (general.md UI thread): a stalled worker leaves the sheet responsive.
#[test]
fn stalled_worker_keeps_sheet_responsive() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    h.settings(SettingsMsg::OpenImport);
    let gate = Gate::closed();
    *h.probe.list_gate.lock().unwrap() = Some(Arc::clone(&gate));
    sheet_edit(&mut h)
        .0
        .insert_text("openconnect vpn.example.com", 0);
    let start = Instant::now();
    import_msg(&mut h, ImportMsg::Read);
    gate.wait_entered();
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(sheet_view(&mut h).reading);
    let ctx = egui::Context::default();
    // Task 045: the window's theme (fonts and text styles), as `tray` installs it.
    agent::ui::theme::install(&ctx);
    for _ in 0..5 {
        assert!(frame(&ctx, &mut h) < Duration::from_secs(1));
    }
    import_msg(&mut h, ImportMsg::Cancel);
    assert!(h.ctl().settings_view().unwrap().sheet.is_none());
    gate.open();
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert!(h.ctl().settings_view().unwrap().sheet.is_none());
    h.shutdown();
}
// ---- Task 021: Open at login ----

impl H {
    fn general(&mut self) -> ocui_core::settings_model::GeneralView {
        self.ctl().settings_view().unwrap().general
    }
    /// Feeds messages until the General section matches `pred`.
    fn wait_general(&mut self, pred: impl Fn(&ocui_core::settings_model::GeneralView) -> bool) {
        while !pred(&self.general()) {
            self.pump_until(|m| matches!(m, UiMsg::LoginItemDone(_)));
        }
    }
    fn login_done(&mut self) {
        self.pump_until(|m| matches!(m, UiMsg::LoginItemDone(_)));
    }
}

/// T27 (AC6): the Agent starts with no window (menu bar only) and makes no login-item call.
#[test]
fn start_opens_no_window() {
    let login = FakeLoginItem::new(1);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    assert_eq!(h.ctl().take_window_wish(), WindowWish::None);
    assert!(h.ctl().settings().is_none());
    assert!(h.ctl().settings_view().is_none());
    h.shutdown();
    assert!(login.names().is_empty(), "{:?}", login.names());
}

/// T21 (AC1, AC5): check → register, uncheck → unregister, each followed by the read-back; a
/// register error shows inline and the checkbox reverts.
#[test]
fn check_and_uncheck_call_the_login_item() {
    let login = FakeLoginItem::new(0);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.enabled);
    assert!(!h.general().checked);
    h.settings(SettingsMsg::SetOpenAtLogin(true));
    h.login_done();
    assert!(h.general().checked);
    h.settings(SettingsMsg::SetOpenAtLogin(false));
    h.login_done();
    assert!(!h.general().checked);
    login.fail_register(ocui_core::login_item::LoginItemError::LaunchDeniedByUser);
    h.settings(SettingsMsg::SetOpenAtLogin(true));
    h.login_done();
    let g = h.general();
    assert!(!g.checked, "reverted to the read-back");
    assert_eq!(
        g.error.as_deref(),
        Some("Open at login was not changed: denied in System Settings > Login Items")
    );
    assert_eq!(
        login.names(),
        [
            "status",
            "register",
            "status",
            "unregister",
            "status",
            "register",
            "status"
        ]
    );
    h.shutdown();
}

/// T22 (§8, §13-4): a second click while the register is really running is queued, then sent
/// after it; the calls never overlap and the final read-back is shown.
#[test]
fn quick_double_toggle_is_serialized() {
    let login = FakeLoginItem::gated(0);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.enabled);
    h.settings(SettingsMsg::SetOpenAtLogin(true));
    login.wait_entered(1);
    h.settings(SettingsMsg::SetOpenAtLogin(false));
    assert_eq!(login.names(), ["status", "register"]);
    assert!(
        !h.general().checked,
        "shows the last click while the call runs"
    );
    login.open_gate();
    h.login_done();
    h.login_done();
    let g = h.general();
    assert!(!g.checked && g.enabled && g.error.is_none(), "{g:?}");
    assert_eq!(
        login.names(),
        ["status", "register", "status", "unregister", "status"]
    );
    assert_eq!(login.max_running(), 1);
    h.shutdown();
}

/// T23 (§13-5 UI thread): while a register is held, the controller keeps answering and a
/// Profile selection round-trips through the Settings worker.
#[test]
fn stalled_login_item_keeps_settings_responsive() {
    let login = FakeLoginItem::gated(0);
    let (mut h, ids) = harness_with(&[("Work", "alice"), ("Home", "bob")], login.clone());
    h.open();
    h.wait_general(|g| g.enabled);
    h.settings(SettingsMsg::SetOpenAtLogin(true));
    login.wait_entered(1);
    let other = ids
        .iter()
        .copied()
        .find(|id| h.ctl().settings_view().unwrap().selected != Some(Selected::Existing(*id)))
        .unwrap();
    h.settings(SettingsMsg::Select(other));
    h.settle();
    assert_eq!(
        h.ctl().settings_view().unwrap().selected,
        Some(Selected::Existing(other))
    );
    assert_eq!(login.names(), ["status", "register"], "still held");
    login.open_gate();
    h.login_done();
    assert!(h.general().checked);
    h.shutdown();
}

/// T24 (§8, §4c): the item removed in System Settings shows unchecked on the next open.
#[test]
fn removed_in_system_settings_unchecked_on_next_open() {
    let login = FakeLoginItem::new(1);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.enabled);
    assert!(h.general().checked);
    h.settings(SettingsMsg::CloseRequested);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Close);
    login.set_raw(0);
    h.open();
    h.wait_general(|g| g.enabled);
    assert!(!h.general().checked);
    h.shutdown();
}

/// T25 (G3): a register of a closed window ends after a new window opened: the new window ignores
/// its result and shows its own read.
#[test]
fn closed_window_result_ignored_by_the_next() {
    let login = FakeLoginItem::gated(0);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.enabled);
    h.settings(SettingsMsg::SetOpenAtLogin(true));
    login.wait_entered(1);
    h.settings(SettingsMsg::CloseRequested);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Close);
    h.open();
    assert!(!h.general().enabled, "reading");
    login.open_gate();
    h.login_done();
    assert!(!h.general().enabled, "the old window's result is ignored");
    h.login_done();
    let g = h.general();
    assert!(g.enabled && g.checked, "{g:?}");
    assert_eq!(login.names(), ["status", "register", "status", "status"]);
    h.shutdown();
}

/// T26 (AC3): approval pending: `Open Login Items…` opens System Settings through the worker.
#[test]
fn open_login_items_calls_the_os() {
    let login = FakeLoginItem::new(2);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.open_login_items);
    let g = h.general();
    assert!(g.checked && g.enabled);
    assert_eq!(
        g.note,
        Some("Needs approval in System Settings > Login Items")
    );
    h.settings(SettingsMsg::OpenLoginItems);
    h.shutdown();
    assert_eq!(login.names(), ["status", "open"]);
}

// ---- Task 042: the appearance ----

/// AC 5 (controller): an appearance reaches the controller and changes what it reports; the
/// same appearance again changes nothing.
#[test]
fn appearance_change_reaches_controller() {
    use ocui_core::theme::Appearance;
    let (mut h, _) = harness(&[("Work", "alice")]);
    assert_eq!(h.ctl().appearance(), Appearance::Light);
    assert_eq!(
        h.handle(UiMsg::Appearance(Appearance::Dark)),
        Control::Continue
    );
    assert_eq!(h.ctl().appearance(), Appearance::Dark);
    assert!(
        !h.ctl().on_appearance(Appearance::Dark),
        "same again: no change"
    );
    assert!(h.ctl().on_appearance(Appearance::Light));
    assert_eq!(h.ctl().take_window_wish(), WindowWish::None);
    h.shutdown();
}

/// §13 line 3, §8: an appearance change while the import sheet or the unsaved-changes prompt
/// is open leaves it open.
#[test]
fn appearance_change_keeps_sheet_prompt_confirm() {
    use ocui_core::theme::Appearance;
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    // The import sheet.
    h.settings(SettingsMsg::OpenImport);
    assert!(h.ctl().settings_view().unwrap().sheet.is_some());
    h.handle(UiMsg::Appearance(Appearance::Dark));
    assert!(h.ctl().settings_view().unwrap().sheet.is_some());
    import_msg(&mut h, ImportMsg::Cancel);
    // The unsaved-changes prompt.
    edit(h.ctl().settings_form().unwrap().name).push('x');
    h.settings(SettingsMsg::CloseRequested);
    assert!(h.ctl().settings_view().unwrap().prompt.is_some());
    h.handle(UiMsg::Appearance(Appearance::Light));
    assert!(h.ctl().settings_view().unwrap().prompt.is_some());
    // The Clear History confirm can't open here (no data directory: `Clear History` stays
    // disabled); the `Appearance` arm reads no Settings state, so it is the same path, and
    // `settings_view::tests::sheet_rethemes_and_stays` draws the confirm through a change.
    assert_eq!(h.ctl().appearance(), Appearance::Light);
    h.shutdown();
}

/// Task 046 T30 (AC4): `+` → fill → Save: the window stays open (a `Show` wish brings it
/// forward), the new Profile is the selection and the Profiles tab is shown.
#[test]
fn add_save_keeps_window_and_selects() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    h.settings(SettingsMsg::Add);
    {
        let f = h.ctl().settings_form().unwrap();
        *edit(f.name) = "Lab".into();
        *edit(f.server) = "lab.example.com".into();
        *edit(f.username) = "carol".into();
    }
    assert_eq!(h.ctl().take_window_wish(), WindowWish::None);
    h.settings(SettingsMsg::Save);
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    assert!(h.ctl().settings().is_some(), "the window state is kept");
    let sv = h.ctl().settings_view().unwrap();
    let lab = sv
        .rows
        .iter()
        .find(|r| r.name == "Lab")
        .expect("the list shows the new Profile")
        .id;
    assert_eq!(sv.selected, Some(Selected::Existing(lab)));
    assert_eq!(
        sv.history.tab,
        ocui_core::settings_model::SettingsTab::Profiles
    );
    assert_eq!(sv.reveal, Some((lab, 1)));
    h.shutdown();
}

/// Task 046 T31 (AC5): a Save refused by validation keeps the window and the form with its
/// error; no window wish, the selection stays the draft.
#[test]
fn refused_save_keeps_window() {
    let (mut h, _) = harness(&[("Work", "alice")]);
    h.open();
    h.settings(SettingsMsg::Add);
    *edit(h.ctl().settings_form().unwrap().name) = "Lab".into();
    assert_eq!(h.settings(SettingsMsg::Save), Control::Continue);
    assert_eq!(h.ctl().take_window_wish(), WindowWish::None);
    let sv = h.ctl().settings_view().unwrap();
    assert_eq!(sv.selected, Some(Selected::New));
    assert!(!sv.errors.is_empty(), "{:?}", sv.errors);
    assert_eq!(sv.reveal, None);
    assert_eq!(h.probe.take_log(), Vec::<String>::new(), "nothing written");
    h.shutdown();
}

/// Task 046 T33 (§8 toggle applies at once): `show_in_dock()` is on at start and follows each
/// app-settings snapshot.
#[test]
fn show_in_dock_follows_snapshot() {
    use ocui_core::settings::AppSettings;
    use ocui_core::settings_model::AppSnapshot;
    let (mut h, _) = harness(&[("Work", "alice")]);
    assert!(h.ctl().show_in_dock());
    for on in [false, true] {
        let snap = AppSnapshot::of(AppSettings::default().with_show_in_dock(on), None);
        h.handle(UiMsg::AppSettingsDone(Box::new(snap)));
        assert_eq!(h.ctl().show_in_dock(), on);
    }
    h.shutdown();
}

/// Task 021.01 AC5: an item removed in System Settings shows off when the open window is shown
/// again (`Settings…` while it is open).
#[test]
fn reopen_rereads_login_item() {
    let login = FakeLoginItem::new(1);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.checked);
    login.set_raw(0);
    h.open();
    h.wait_general(|g| !g.checked);
    assert!(h.general().enabled);
    assert_eq!(login.names(), ["status", "status"]);
    h.shutdown();
}

/// Task 021.01 AC3: while approval is pending, `Open Login Items…` reaches the login item.
#[test]
fn approval_button_opens_login_items() {
    let login = FakeLoginItem::new(2);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.open_login_items);
    h.settings(SettingsMsg::OpenLoginItems);
    h.shutdown();
    assert_eq!(login.names(), ["status", "open"]);
}

/// Task 021.01 repro through the controller: `notFound` in /Applications registers.
#[test]
fn not_found_in_applications_registers_through_controller() {
    let login = FakeLoginItem::new(3);
    let (mut h, _) = harness_with(&[("Work", "alice")], login.clone());
    h.open();
    h.wait_general(|g| g.enabled);
    assert!(!h.general().checked);
    h.settings(SettingsMsg::SetOpenAtLogin(true));
    h.login_done();
    assert!(h.general().checked);
    assert_eq!(login.names(), ["status", "register", "status"]);
    h.shutdown();
}

/// Task 045.02 T23 (AC 3, §8 Profile deleted, F6): the Failed card's `Edit Profile…` opens
/// Settings on that Profile (closed, open on another, dirty); after the Profile is deleted the
/// card offers a disabled `Try again` and Settings does not select it.
#[test]
fn edit_profile_opens_settings_on_profile() {
    let (mut h, ids) = harness(&[("Work", "alice"), ("Home", "bob")]);
    let (work, home) = (ids[0], ids[1]);
    h.fake.publish(&Reply::StateChanged {
        state: TunnelState::Exited {
            profile_id: work,
            reason: ocui_core::ipc::ExitReason::AuthFailed,
            at: wall_now(),
            was_connected: false,
        },
    });
    h.pump_until(|m| matches!(m, UiMsg::State(TunnelState::Exited { .. })));
    let pop = ocui_core::popover::PopoverModel::of(&h.ctl().view(Instant::now()));
    let action = pop.action.expect("Failed card action");
    assert_eq!(action.label, "Edit Profile…");
    assert!(action.enabled && action.closes);
    let target = action.target.unwrap();
    assert_eq!(target, MenuId::EditProfile(work));
    // Closed → opened on Work.
    h.handle(UiMsg::Menu(target.to_string()));
    assert_eq!(h.ctl().take_window_wish(), WindowWish::Show);
    h.settle();
    assert_eq!(
        h.ctl().settings_view().unwrap().selected,
        Some(Selected::Existing(work))
    );
    // Open on Home (clean) → Work.
    h.settings(SettingsMsg::Select(home));
    h.settle();
    h.handle(UiMsg::Menu(target.to_string()));
    h.settle();
    assert_eq!(
        h.ctl().settings_view().unwrap().selected,
        Some(Selected::Existing(work))
    );
    // Dirty → the unsaved prompt, the selection kept.
    h.settings(SettingsMsg::Select(home));
    h.settle();
    *edit(h.ctl().settings_form().unwrap().name) = "Typed".into();
    h.handle(UiMsg::Menu(target.to_string()));
    assert!(h.ctl().settings().unwrap().prompt().is_some());
    assert_eq!(
        h.ctl().settings_view().unwrap().selected,
        Some(Selected::Existing(home))
    );
    h.settings(SettingsMsg::Answer(PromptChoice::Discard));
    h.settle();
    // Work deleted while Failed: `Try again`, disabled; Settings no longer lists or selects it.
    h.settings(SettingsMsg::Select(work));
    h.settle();
    h.settings(SettingsMsg::DeleteClicked);
    h.settings(SettingsMsg::Answer(PromptChoice::Confirm));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    let pop = ocui_core::popover::PopoverModel::of(&h.ctl().view(Instant::now()));
    let action = pop.action.expect("Failed card action");
    assert_eq!(action.label, "Try again");
    assert!(!action.enabled);
    assert_eq!(action.target, None);
    assert_eq!(
        h.handle(UiMsg::Menu(format!("edit_profile:{work}"))),
        Control::Continue
    );
    h.handle(UiMsg::Menu("settings".into()));
    h.settle();
    let v = h.ctl().settings_view().unwrap();
    assert!(!v.rows.iter().any(|r| r.id == work));
    assert_ne!(v.selected, Some(Selected::Existing(work)));
    h.shutdown();
}
