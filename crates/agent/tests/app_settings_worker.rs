//! Task 022 T18–T20, T19b, T27, task 024 T7, T29 and task 046 T17–T19: the Settings worker's app-settings rules ([`AppCore`]) against a
//! real `ProfileStore` and a real `settings.toml` in temp dirs, and the worker thread.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/recording.rs"]
mod recording;

use std::fs;
use std::io;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use agent::runtime::settings_worker::{
    AppCore, ProfileRepo, SettingsRepo, SettingsStoreRepo, SettingsWorker, WORKER_THREAD,
    WorkerCore,
};
use agent::runtime::{UiMsg, UiSink};
use ocui_core::profile::ProfileId;
use ocui_core::settings::{
    AppSettings, FILE_NAME, SettingsLoadError, SettingsStore, SettingsStoreError,
};
use ocui_core::settings_model::{AppJob, AppJobError, AppSeq, AppSnapshot, Job, Outcome};
use ocui_core::ui_model::{ItemSpec, ProfileEntry, UiModel};
use recording::{Gate, Recording, TempRepo};

const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";

struct Setup {
    repo: TempRepo,
    work: ProfileId,
    home: ProfileId,
    dir: tempfile::TempDir,
    app: AppCore,
}

fn setup_with(file: Option<&str>) -> Setup {
    let mut repo = TempRepo::new();
    let work = repo.seed("Work", "u");
    let home = repo.seed("Home", "h");
    let dir = tempfile::tempdir().unwrap();
    if let Some(text) = file {
        fs::write(dir.path().join(FILE_NAME), text).unwrap();
    }
    let app = AppCore::new(Box::new(SettingsStoreRepo(SettingsStore::open(dir.path()))));
    Setup {
        repo,
        work,
        home,
        dir,
        app,
    }
}

fn setup() -> Setup {
    setup_with(None)
}

fn file_settings(dir: &std::path::Path) -> AppSettings {
    let store = SettingsStore::open(dir);
    assert_eq!(store.load_error(), None);
    store.get()
}

fn bytes(dir: &std::path::Path) -> Vec<u8> {
    fs::read(dir.join(FILE_NAME)).unwrap_or_default()
}

fn set_default(id: ProfileId) -> (AppSeq, AppJob) {
    let seq = AppSeq::next();
    (seq, AppJob::SetDefault { seq, id })
}

fn set_on(on: bool) -> (AppSeq, AppJob) {
    let seq = AppSeq::next();
    (seq, AppJob::SetConnectOnLaunch { seq, on })
}

/// T18 (G5): `SetDefault` of a listed Profile writes it; the refusals leave the file as it was.
#[test]
fn set_default_and_refusals() {
    let mut s = setup();
    let list = s.repo.list();
    let (seq, job) = set_on(true);
    let snap = s.app.run(job, &list);
    assert_eq!(snap.answered, Some(seq));
    assert_eq!(snap.error, Some(AppJobError::NoDefault));
    assert!(!s.dir.path().join(FILE_NAME).exists());

    let (seq, job) = set_default(s.work);
    let snap = s.app.run(job, &list);
    assert_eq!(
        snap,
        AppSnapshot {
            answered: Some(seq),
            ..AppSnapshot::of(AppSettings::new(s.work, false), None)
        }
    );
    assert_eq!(file_settings(s.dir.path()), AppSettings::new(s.work, false));

    let (_, job) = set_on(true);
    assert_eq!(s.app.run(job, &list).error, None);
    assert_eq!(file_settings(s.dir.path()), AppSettings::new(s.work, true));

    // D5: another default keeps the flag.
    let (_, job) = set_default(s.home);
    s.app.run(job, &list);
    assert_eq!(file_settings(s.dir.path()), AppSettings::new(s.home, true));

    let before = bytes(s.dir.path());
    let (seq, job) = set_default(ProfileId::parse(UNKNOWN).unwrap());
    let snap = s.app.run(job, &list);
    assert_eq!(snap.answered, Some(seq));
    assert_eq!(snap.error, Some(AppJobError::UnknownProfile));
    assert_eq!(bytes(s.dir.path()), before);

    let (_, job) = set_on(false);
    assert_eq!(s.app.run(job, &list).error, None);
    assert_eq!(file_settings(s.dir.path()), AppSettings::new(s.home, false));
}

/// T18: a read-only `settings.toml` refuses every app job, the bytes unchanged.
#[test]
fn read_only_file_refuses_app_jobs() {
    let text = "schema_version = 1\nzz_test_key = 1\n";
    let mut s = setup_with(Some(text));
    let list = s.repo.list();
    for job in [set_default(s.work).1, set_on(false).1, set_on(true).1] {
        let snap = s.app.run(job.clone(), &list);
        assert_eq!(snap.error, Some(AppJobError::ReadOnly), "{job:?}");
        assert_eq!(
            snap.read_only,
            Some(SettingsLoadError::UnknownKey {
                key: Some("zz_test_key".to_owned())
            })
        );
    }
    assert_eq!(bytes(s.dir.path()), text.as_bytes());
}

/// T19 (AC3): deleting the Default Profile clears both settings; deleting another changes
/// nothing.
#[test]
fn delete_default_clears_both() {
    let mut s = setup();
    let list = s.repo.list();
    s.app.run(set_default(s.work).1, &list);
    s.app.run(set_on(true).1, &list);
    let creds = Recording::new();
    let mut core = WorkerCore::new();

    let before = bytes(s.dir.path());
    let r = core.run(Job::Delete(s.home), &mut s.repo, creds.as_ref());
    assert!(matches!(r.outcome, Outcome::Deleted { .. }));
    assert_eq!(s.app.after_job(&r), None);
    assert_eq!(bytes(s.dir.path()), before);

    let r = core.run(Job::Delete(s.work), &mut s.repo, creds.as_ref());
    let snap = s.app.after_job(&r).unwrap();
    assert_eq!(snap, AppSnapshot::of(AppSettings::default(), None));
    assert_eq!(
        fs::read_to_string(s.dir.path().join(FILE_NAME)).unwrap(),
        "schema_version = 4\nconnect_on_launch = false\ntrusted_ssids = []\ndisconnect_on_trusted = false\nshow_in_dock = true\n"
    );
}

/// A fake repo whose saves fail with `Io(Other)`, over fixed settings.
struct FailingRepo(AppSettings);

impl SettingsRepo for FailingRepo {
    fn reload(&mut self) -> Result<(), SettingsLoadError> {
        Ok(())
    }
    fn get(&self) -> AppSettings {
        self.0.clone()
    }
    fn read_only(&self) -> Option<SettingsLoadError> {
        None
    }
    fn save(&mut self, _: AppSettings) -> Result<(), SettingsStoreError> {
        Err(SettingsStoreError::Io(io::ErrorKind::Other))
    }
}

/// T19b (F4): with `settings.toml` read-only or its write failing, deleting the Default Profile
/// still deletes it; the file keeps its bytes; the menu shows no `★` (the id dangles).
#[test]
fn delete_default_settings_read_only() {
    let mut repo = TempRepo::new();
    let work = repo.seed("Work", "u");
    let text = format!("schema_version = 1\ndefault_profile = \"{work}\"\nzz_test_key = 1\n");
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), &text).unwrap();
    let mut app = AppCore::new(Box::new(SettingsStoreRepo(SettingsStore::open(dir.path()))));
    let creds = Recording::new();
    let r = WorkerCore::new().run(Job::Delete(work), &mut repo, creds.as_ref());
    assert!(matches!(r.outcome, Outcome::Deleted { id, .. } if id == work));
    assert_eq!(repo.list().len(), 0);
    assert_eq!(app.after_job(&r), None, "read-only: nothing to clear");
    assert_eq!(bytes(dir.path()), text.as_bytes());

    // A write that fails: the error is reported, the menu marks nothing.
    let mut repo = TempRepo::new();
    let work = repo.seed("Work", "u");
    let mut app = AppCore::new(Box::new(FailingRepo(AppSettings::new(work, true))));
    let r = WorkerCore::new().run(Job::Delete(work), &mut repo, creds.as_ref());
    let snap = app.after_job(&r).unwrap();
    assert_eq!(snap.error, Some(AppJobError::Io(io::ErrorKind::Other)));
    assert_eq!(snap.answered, None);
    let mut model = UiModel::new(
        repo.list().iter().map(ProfileEntry::of).collect(),
        false,
        std::time::Instant::now(),
    );
    model.set_default(snap.settings.default_profile());
    let starred = model
        .view(std::time::Instant::now())
        .items
        .iter()
        .filter(|i| matches!(i, ItemSpec::Item { label, .. } if label.contains('★')))
        .count();
    assert_eq!(starred, 0);
}

/// T20 (AC5, D4): a dangling id is left by `Load`, cleared by the next Profile save; with
/// `profiles.toml` read-only nothing is written.
#[test]
fn dangling_cleared_on_next_save() {
    let text =
        format!("schema_version = 1\ndefault_profile = \"{UNKNOWN}\"\nconnect_on_launch = true\n");
    let mut s = setup_with(Some(&text));
    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let r = core.run(Job::Load, &mut s.repo, creds.as_ref());
    let snap = s.app.after_job(&r).unwrap();
    assert_eq!(
        snap.settings.default_profile(),
        Some(ProfileId::parse(UNKNOWN).unwrap())
    );
    assert_eq!(bytes(s.dir.path()), text.as_bytes());

    let r = core.run(Job::Duplicate(s.work), &mut s.repo, creds.as_ref());
    assert!(matches!(r.outcome, Outcome::Duplicated(_)));
    let snap = s.app.after_job(&r).unwrap();
    assert_eq!(snap.settings, AppSettings::default());
    assert_eq!(file_settings(s.dir.path()), AppSettings::default());

    // profiles.toml read-only: the list is empty, nothing is cleared.
    let mut s = setup_with(Some(&format!(
        "schema_version = 1\ndefault_profile = \"{UNKNOWN}\"\n"
    )));
    fs::write(s.repo.dir.path().join("profiles.toml"), "garbage = = 1").unwrap();
    let _ = s.repo.store.reload();
    let before = bytes(s.dir.path());
    let r = core.run(Job::Delete(s.work), &mut s.repo, creds.as_ref());
    assert!(r.read_only.is_some());
    assert_eq!(s.app.after_job(&r), None);
    assert_eq!(bytes(s.dir.path()), before);
}

/// A settings repo whose `save` waits on a gate and records its thread.
struct GatedRepo {
    gate: Arc<Gate>,
    thread: Arc<Mutex<Option<String>>>,
}

impl SettingsRepo for GatedRepo {
    fn reload(&mut self) -> Result<(), SettingsLoadError> {
        Ok(())
    }
    fn get(&self) -> AppSettings {
        AppSettings::default()
    }
    fn read_only(&self) -> Option<SettingsLoadError> {
        None
    }
    fn save(&mut self, _: AppSettings) -> Result<(), SettingsStoreError> {
        *self.thread.lock().unwrap() = std::thread::current().name().map(str::to_owned);
        self.gate.pass();
        Ok(())
    }
}

struct ChanSink(Mutex<mpsc::Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

/// T27: an app job runs on the worker thread; the sender doesn't wait for a stalled save.
#[test]
fn app_job_runs_on_worker_and_ui_stays_responsive() {
    let mut repo = TempRepo::new();
    let work = repo.seed("Work", "u");
    let gate = Gate::closed();
    let thread = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel();
    let worker = SettingsWorker::spawn(
        Box::new(repo),
        Box::new(GatedRepo {
            gate: Arc::clone(&gate),
            thread: Arc::clone(&thread),
        }),
        Recording::new(),
        Arc::new(ChanSink(Mutex::new(tx))),
    )
    .unwrap();
    let (seq, job) = set_default(work);
    assert!(worker.send_app(job));
    gate.wait_entered();
    // The save is stalled; the caller's thread is free and queues more.
    assert!(worker.send(Job::Load));
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    gate.open();
    let msg = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let UiMsg::AppSettingsDone(snap) = msg else {
        panic!("{msg:?}")
    };
    assert_eq!(snap.answered, Some(seq));
    assert_eq!(thread.lock().unwrap().as_deref(), Some(WORKER_THREAD));
    // The Load ran after it, in order.
    let msg = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(msg, UiMsg::SettingsDone(_)), "{msg:?}");
    let _ = worker.finish();
}

fn ssid(t: &str) -> ocui_core::trust::Ssid {
    ocui_core::trust::Ssid::parse(t).unwrap()
}

fn add(t: &str) -> AppJob {
    AppJob::AddTrusted {
        seq: AppSeq::next(),
        ssid: ssid(t),
    }
}

fn remove(t: &str) -> AppJob {
    AppJob::RemoveTrusted {
        seq: AppSeq::next(),
        ssid: ssid(t),
    }
}

fn names(s: &AppSettings) -> Vec<ocui_core::trust::Ssid> {
    s.trusted().iter().cloned().collect()
}

/// Task 023 T29: `AddTrusted`, `RemoveTrusted`, `SetDisconnectOnTrusted`; refusals write
/// nothing; a removal of an absent name writes nothing; a read-only file refuses each.
#[test]
fn trusted_jobs() {
    let mut s = setup();
    let list = s.repo.list();
    assert_eq!(s.app.run(add("Home"), &list).error, None);
    assert_eq!(names(&file_settings(s.dir.path())), [ssid("Home")]);
    let before = bytes(s.dir.path());
    assert_eq!(
        s.app.run(add("Home"), &list).error,
        Some(AppJobError::Duplicate)
    );
    assert_eq!(bytes(s.dir.path()), before);
    let before = bytes(s.dir.path());
    assert_eq!(s.app.run(remove("absent"), &list).error, None);
    assert_eq!(bytes(s.dir.path()), before);
    let job = AppJob::SetDisconnectOnTrusted {
        seq: AppSeq::next(),
        on: true,
    };
    assert_eq!(s.app.run(job, &list).error, None);
    assert!(file_settings(s.dir.path()).disconnect_on_trusted());
    assert_eq!(s.app.run(remove("Home"), &list).error, None);
    assert!(file_settings(s.dir.path()).trusted().is_empty());

    // 50 names: the 50th add works, the 51st is refused with nothing written.
    for i in 0..50 {
        assert_eq!(s.app.run(add(&format!("n{i}")), &list).error, None, "{i}");
    }
    let before = bytes(s.dir.path());
    assert_eq!(
        s.app.run(add("n50"), &list).error,
        Some(AppJobError::ListFull)
    );
    assert_eq!(bytes(s.dir.path()), before);

    // Read-only: every trusted job is refused.
    let mut s = setup_with(Some("schema_version = 1\nzz_test_key = 1\n"));
    let list = s.repo.list();
    for job in [
        add("Home"),
        remove("Home"),
        AppJob::SetDisconnectOnTrusted {
            seq: AppSeq::next(),
            on: true,
        },
    ] {
        assert_eq!(
            s.app.run(job.clone(), &list).error,
            Some(AppJobError::ReadOnly),
            "{job:?}"
        );
    }
}

/// Task 023 T28 (§9b, 022 sibling): clearing a dangling Default Profile, `SetDefault` and
/// `SetConnectOnLaunch` keep the trusted networks and `disconnect_on_trusted`.
#[test]
fn dangling_default_keeps_trusted() {
    let mut s = setup();
    let list = s.repo.list();
    s.app.run(add("Home"), &list);
    s.app.run(
        AppJob::SetDisconnectOnTrusted {
            seq: AppSeq::next(),
            on: true,
        },
        &list,
    );
    s.app.run(set_default(s.work).1, &list);
    s.app.run(set_on(true).1, &list);
    let stored = file_settings(s.dir.path());
    assert_eq!(names(&stored), [ssid("Home")]);
    assert!(stored.disconnect_on_trusted());
    assert!(stored.connect_on_launch());

    let creds = Recording::new();
    let mut core = WorkerCore::new();
    let r = core.run(Job::Delete(s.work), &mut s.repo, creds.as_ref());
    let snap = s.app.after_job(&r).unwrap();
    assert_eq!(snap.settings.default_profile(), None);
    let stored = file_settings(s.dir.path());
    assert_eq!(stored.default_profile(), None);
    assert!(!stored.connect_on_launch());
    assert_eq!(names(&stored), [ssid("Home")]);
    assert!(stored.disconnect_on_trusted());

    // An app job over a dangling default (written by hand) also keeps them.
    let mut s = setup_with(Some(&format!(
        "schema_version = 2\ndefault_profile = \"{UNKNOWN}\"\nconnect_on_launch = true\ntrusted_ssids = [\"Home\"]\ndisconnect_on_trusted = true\n"
    )));
    let list = s.repo.list();
    s.app.run(set_on(false).1, &list);
    let stored = file_settings(s.dir.path());
    assert_eq!(names(&stored), [ssid("Home")]);
    assert!(stored.disconnect_on_trusted());
}

/// Task 023 T17: the worker's save log carries the count, never a name.
#[test]
fn save_log_has_no_name() {
    let logs = ocui_test_support::capture_logs();
    let mut s = setup();
    let list = s.repo.list();
    s.app.run(add("PlantedHomeNet-7f3a"), &list);
    s.app.run(remove("PlantedHomeNet-7f3a"), &list);
    let text = logs.text();
    assert!(text.contains("trusted_count=1"), "{text}");
    assert!(!text.contains("PlantedHomeNet-7f3a"), "{text}");
}

fn hk(text: &str) -> ocui_core::hotkey::Shortcut {
    ocui_core::hotkey::Shortcut::parse(text).unwrap()
}

fn set_hotkey(text: Option<&str>) -> AppJob {
    AppJob::SetHotkey {
        seq: AppSeq::next(),
        shortcut: text.map(hk),
    }
}

/// Task 024 T29: `SetHotkey` saves and removes the shortcut; a read-only file refuses it; the
/// log line has `hotkey_set` and no combination.
#[test]
fn set_hotkey_job() {
    let logs = ocui_test_support::capture_logs();
    let mut s = setup();
    let list = s.repo.list();
    let job = set_hotkey(Some("ctrl+alt+cmd+KeyV"));
    let snap = s.app.run(job.clone(), &list);
    assert_eq!(snap.error, None);
    assert_eq!(snap.answered, Some(job.seq()));
    assert_eq!(snap.settings.hotkey(), Some(hk("ctrl+alt+cmd+KeyV")));
    let text = fs::read_to_string(s.dir.path().join(FILE_NAME)).unwrap();
    assert!(
        text.contains("toggle_hotkey = \"ctrl+alt+cmd+KeyV\"\n"),
        "{text}"
    );
    assert!(text.starts_with("schema_version = 4\n"));
    assert_eq!(s.app.run(set_hotkey(None), &list).error, None);
    let text = fs::read_to_string(s.dir.path().join(FILE_NAME)).unwrap();
    assert!(!text.contains("toggle_hotkey"), "{text}");
    let logs_text = logs.text();
    assert!(logs_text.contains("hotkey_set=true"), "{logs_text}");
    assert!(logs_text.contains("hotkey_set=false"), "{logs_text}");
    assert!(!logs_text.contains("KeyV"), "{logs_text}");

    let ro = "schema_version = 1\nzz_test_key = 1\n";
    let mut s = setup_with(Some(ro));
    let list = s.repo.list();
    let snap = s.app.run(set_hotkey(Some("ctrl+KeyK")), &list);
    assert_eq!(snap.error, Some(AppJobError::ReadOnly));
    assert_eq!(bytes(s.dir.path()), ro.as_bytes());
}

/// Task 024 T7 (§9b, P12): every other app job and the dangling-default clean-up keep the
/// stored shortcut.
#[test]
fn every_app_job_keeps_hotkey() {
    let stored = "ctrl+alt+cmd+KeyV";
    let mut s = setup();
    let list = s.repo.list();
    s.app.run(set_hotkey(Some(stored)), &list);
    let jobs = [
        set_default(s.work).1,
        set_on(true).1,
        set_on(false).1,
        add("Home"),
        remove("Home"),
        AppJob::SetDisconnectOnTrusted {
            seq: AppSeq::next(),
            on: true,
        },
    ];
    for job in jobs {
        assert_eq!(s.app.run(job.clone(), &list).error, None, "{job:?}");
        assert_eq!(
            file_settings(s.dir.path()).hotkey(),
            Some(hk(stored)),
            "{job:?}"
        );
    }
    // Deleting the Default Profile clears it and keeps the shortcut.
    let (mut core, creds) = (WorkerCore::new(), Recording::new());
    let r = core.run(Job::Delete(s.work), &mut s.repo, creds.as_ref());
    let snap = s.app.after_job(&r).unwrap();
    assert_eq!(snap.settings.default_profile(), None);
    assert_eq!(snap.settings.hotkey(), Some(hk(stored)));
    assert_eq!(file_settings(s.dir.path()).hotkey(), Some(hk(stored)));
}

fn set_dock(on: bool) -> AppJob {
    AppJob::SetShowInDock {
        seq: AppSeq::next(),
        on,
    }
}

/// Task 046 T17 (AC6): a wrong-typed `show_in_dock` refuses the file; the start-up snapshot uses
/// the default (on) and the error is logged with the key and no value.
#[test]
fn show_in_dock_wrong_type_uses_default_and_logs_no_value() {
    let logs = ocui_test_support::capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let text = "schema_version = 4\nshow_in_dock = \"Alice's Mac\"\n";
    fs::write(dir.path().join(FILE_NAME), text).unwrap();
    let opened = Ok(SettingsStore::open(dir.path()));
    agent::app_settings::log_outcome(&opened);
    let snap = agent::app_settings::start_snapshot(&opened);
    assert_eq!(
        snap.read_only,
        Some(SettingsLoadError::WrongType {
            key: ocui_core::settings::SettingsKey::ShowInDock
        })
    );
    assert!(snap.settings.show_in_dock());
    let logged = logs.text();
    assert!(logged.contains("app_settings_load_failed"), "{logged}");
    assert!(logged.contains("show_in_dock"), "{logged}");
    assert!(!logged.contains("Alice"), "{logged}");
    assert_eq!(bytes(dir.path()), text.as_bytes());
}

/// Task 046 T18: `SetShowInDock` writes the flag and answers its job; the loaded line carries
/// it; a read-only file refuses it with its bytes unchanged.
#[test]
fn set_show_in_dock_writes() {
    let mut s = setup();
    let list = s.repo.list();
    let job = set_dock(false);
    let snap = s.app.run(job.clone(), &list);
    assert_eq!(snap.error, None);
    assert_eq!(snap.answered, Some(job.seq()));
    assert!(!snap.settings.show_in_dock());
    let text = fs::read_to_string(s.dir.path().join(FILE_NAME)).unwrap();
    assert!(text.contains("show_in_dock = false\n"), "{text}");
    assert!(!file_settings(s.dir.path()).show_in_dock());
    let logs = ocui_test_support::capture_logs();
    agent::app_settings::log_outcome(&Ok(SettingsStore::open(s.dir.path())));
    assert!(
        logs.text().contains("show_in_dock=false"),
        "{}",
        logs.text()
    );

    let ro = "schema_version = 1\nzz_test_key = 1\n";
    let mut s = setup_with(Some(ro));
    let list = s.repo.list();
    let snap = s.app.run(set_dock(false), &list);
    assert_eq!(snap.error, Some(AppJobError::ReadOnly));
    assert_eq!(bytes(s.dir.path()), ro.as_bytes());
}

/// Task 046 T19 (§9b 021): every other app job and the dangling-default clean-up keep a stored
/// `show_in_dock = false`.
#[test]
fn other_jobs_keep_show_in_dock() {
    let mut s = setup();
    let list = s.repo.list();
    s.app.run(set_dock(false), &list);
    let jobs = [
        set_default(s.work).1,
        set_on(true).1,
        set_on(false).1,
        add("Home"),
        remove("Home"),
        AppJob::SetDisconnectOnTrusted {
            seq: AppSeq::next(),
            on: true,
        },
        set_hotkey(Some("ctrl+alt+cmd+KeyV")),
    ];
    for job in jobs {
        assert_eq!(s.app.run(job.clone(), &list).error, None, "{job:?}");
        assert!(!file_settings(s.dir.path()).show_in_dock(), "{job:?}");
    }
    let (mut core, creds) = (WorkerCore::new(), Recording::new());
    let r = core.run(Job::Delete(s.work), &mut s.repo, creds.as_ref());
    let snap = s.app.after_job(&r).unwrap();
    assert_eq!(snap.settings.default_profile(), None);
    assert!(!snap.settings.show_in_dock());
    assert!(!file_settings(s.dir.path()).show_in_dock());
}
