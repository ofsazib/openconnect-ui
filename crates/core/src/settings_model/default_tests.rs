//! Task 022 T16, T17: `Make Default`, the `★` row and Connect on launch in the Settings view
//! model.

use super::*;
use crate::profile::ProfileFields;
use crate::settings::{AppSettings, SettingsLoadError};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn list() -> Vec<Profile> {
    vec![profile(P1, "Work"), profile(P2, "Home")]
}

/// A window over Work and Home, loaded, `Home` (first by name) selected and its status read.
fn ready() -> SettingsState {
    let (mut s, _) = SettingsState::new(list(), None);
    let fx = s.update(SettingsMsg::Worker(JobResult {
        list: list(),
        read_only: None,
        outcome: Outcome::Loaded,
    }));
    assert_eq!(fx.len(), 1);
    s.update(SettingsMsg::Worker(JobResult {
        list: list(),
        read_only: None,
        outcome: Outcome::Status {
            id: id(P2),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        },
    }));
    assert!(!s.is_busy());
    s
}

fn snap(settings: AppSettings) -> SettingsMsg {
    SettingsMsg::App(Box::new(AppSnapshot::of(settings, None)))
}

fn select(s: &mut SettingsState, i: &str) {
    s.update(SettingsMsg::Select(id(i)));
    s.update(SettingsMsg::Worker(JobResult {
        list: list(),
        read_only: None,
        outcome: Outcome::Status {
            id: id(i),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        },
    }));
}

fn app_jobs(effects: Vec<SettingsEffect>) -> Vec<AppJob> {
    effects
        .into_iter()
        .map(|e| match e {
            SettingsEffect::App(j) => j,
            other => panic!("unexpected effect {other:?}"),
        })
        .collect()
}

fn stars(s: &SettingsState) -> Vec<ProfileId> {
    s.view()
        .rows
        .iter()
        .filter(|r| r.default)
        .map(|r| r.id)
        .collect()
}

/// T16: `Make Default` sends `SetDefault`; after the snapshot exactly one row is the default and
/// its `Make Default` is disabled.
#[test]
fn make_default_sets_one_star() {
    let mut s = ready();
    s.update(snap(AppSettings::default()));
    assert_eq!(stars(&s), Vec::<ProfileId>::new());
    select(&mut s, P1);
    assert!(s.view().make_default);
    let jobs = app_jobs(s.update(SettingsMsg::MakeDefault));
    let [AppJob::SetDefault { seq, id: got }] = jobs.as_slice() else {
        panic!("{jobs:?}");
    };
    assert_eq!(*got, id(P1));
    // In flight: no second job, the button disabled.
    assert!(!s.view().make_default);
    assert!(s.update(SettingsMsg::MakeDefault).is_empty());
    // A snapshot that answers another job leaves the job in flight.
    s.update(snap(AppSettings::default()));
    assert!(!s.view().make_default);
    s.update(SettingsMsg::App(Box::new(AppSnapshot {
        answered: Some(*seq),
        ..AppSnapshot::of(AppSettings::new(id(P1), false), None)
    })));
    assert_eq!(stars(&s), [id(P1)]);
    assert!(!s.view().make_default, "the default's own button");
    select(&mut s, P2);
    assert!(s.view().make_default);
}

/// T16: `Make Default` is disabled for a new Profile, while busy, with a prompt or the sheet
/// open, and while `settings.toml` is read-only.
#[test]
fn make_default_refused_states() {
    let mut s = ready();
    s.update(snap(AppSettings::default()));
    s.update(SettingsMsg::Add);
    assert!(!s.view().make_default, "new");
    assert!(s.update(SettingsMsg::MakeDefault).is_empty());

    let mut s = ready();
    s.update(snap(AppSettings::default()));
    s.update(SettingsMsg::Select(id(P1)));
    assert!(s.is_busy());
    assert!(!s.view().make_default, "busy");
    assert!(s.update(SettingsMsg::MakeDefault).is_empty());

    let mut s = ready();
    s.update(snap(AppSettings::default()));
    s.update(SettingsMsg::DeleteClicked);
    assert!(s.prompt().is_some());
    assert!(!s.view().make_default, "prompt");
    assert!(s.update(SettingsMsg::MakeDefault).is_empty());

    let mut s = ready();
    s.update(snap(AppSettings::default()));
    s.update(SettingsMsg::OpenImport);
    assert!(s.import_sheet().is_some());
    assert!(!s.view().make_default, "sheet");
    assert!(s.update(SettingsMsg::MakeDefault).is_empty());

    let mut s = ready();
    s.update(SettingsMsg::App(Box::new(AppSnapshot::of(
        AppSettings::default(),
        Some(SettingsLoadError::Syntax),
    ))));
    assert!(!s.view().make_default, "read-only");
    assert!(s.update(SettingsMsg::MakeDefault).is_empty());
    assert_eq!(
        s.view().launch.error.as_deref(),
        Some("Settings not changed: settings.toml: TOML syntax error")
    );

    let s = ready();
    assert!(!s.view().make_default, "no snapshot yet");
}

/// T17: Connect on launch is enabled only with a Default Profile, and names it.
#[test]
fn connect_on_launch_enabled_only_with_default() {
    let mut s = ready();
    s.update(snap(AppSettings::default()));
    let v = s.view().launch;
    assert_eq!(
        v,
        LaunchView {
            checked: false,
            enabled: false,
            text: None,
            error: None
        }
    );
    assert!(s.update(SettingsMsg::SetConnectOnLaunch(true)).is_empty());

    s.update(snap(AppSettings::new(id(P1), false)));
    let v = s.view().launch;
    assert!(v.enabled && !v.checked);
    assert_eq!(v.text.as_deref(), Some("Connects Work when the app starts"));
    let jobs = app_jobs(s.update(SettingsMsg::SetConnectOnLaunch(true)));
    let [AppJob::SetConnectOnLaunch { seq, on: true }] = jobs.as_slice() else {
        panic!("{jobs:?}");
    };
    assert!(!s.view().launch.enabled, "in flight");
    s.update(SettingsMsg::App(Box::new(AppSnapshot {
        answered: Some(*seq),
        ..AppSnapshot::of(AppSettings::new(id(P1), true), None)
    })));
    let v = s.view().launch;
    assert!(v.enabled && v.checked);
    // Setting it to its value sends nothing.
    assert!(s.update(SettingsMsg::SetConnectOnLaunch(true)).is_empty());

    // A dangling id is unset: disabled, no text, no star.
    s.update(snap(AppSettings::new(
        id("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9"),
        true,
    )));
    let v = s.view().launch;
    assert!(!v.enabled && !v.checked && v.text.is_none());
    assert_eq!(stars(&s), Vec::<ProfileId>::new());

    // Read-only settings: disabled with the error.
    s.update(SettingsMsg::App(Box::new(AppSnapshot::of(
        AppSettings::default(),
        Some(SettingsLoadError::TooLarge),
    ))));
    assert!(!s.view().launch.enabled);
    assert!(s.update(SettingsMsg::SetConnectOnLaunch(true)).is_empty());
}

/// A failed write shows its error; the next good snapshot clears it.
#[test]
fn write_error_is_shown() {
    let mut s = ready();
    s.update(SettingsMsg::App(Box::new(AppSnapshot {
        error: Some(AppJobError::Io(std::io::ErrorKind::PermissionDenied)),
        ..AppSnapshot::of(AppSettings::new(id(P1), false), None)
    })));
    assert_eq!(
        s.view().launch.error.as_deref(),
        Some("Settings not saved: cannot write settings.toml: permission denied")
    );
    s.update(snap(AppSettings::new(id(P1), false)));
    assert_eq!(s.view().launch.error, None);
}

/// G4: `App` passes every filter; `SetConnectOnLaunch` passes busy and read-only; `MakeDefault`
/// passes none.
#[test]
fn new_messages_in_the_filters() {
    let app = snap(AppSettings::default());
    for f in [busy_passes, read_only_passes, prompt_passes, sheet_passes] {
        assert!(f(&app));
        assert!(!f(&SettingsMsg::MakeDefault));
    }
    assert!(busy_passes(&SettingsMsg::SetConnectOnLaunch(true)));
    assert!(read_only_passes(&SettingsMsg::SetConnectOnLaunch(true)));
    assert!(!prompt_passes(&SettingsMsg::SetConnectOnLaunch(true)));
    assert!(!sheet_passes(&SettingsMsg::SetConnectOnLaunch(true)));
}
