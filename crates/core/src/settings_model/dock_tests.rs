//! Task 046 T20–T26: the Show in Dock toggle, and the window kept, focused and revealing the
//! Profile after a save or a duplicate.

use super::*;
use crate::profile::{Field, FieldError, ProfileFields, Reason};
use crate::settings::{AppSettings, SettingsLoadError};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const P3: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa3";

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

fn worker(list: Vec<Profile>, outcome: Outcome) -> SettingsMsg {
    SettingsMsg::Worker(JobResult {
        list,
        read_only: None,
        outcome,
    })
}

/// A window over Work and Home, loaded, `Home` selected and its status read.
fn ready() -> SettingsState {
    let (mut s, _) = SettingsState::new(list(), None);
    s.update(worker(list(), Outcome::Loaded));
    s.update(worker(
        list(),
        Outcome::Status {
            id: id(P2),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        },
    ));
    assert!(!s.is_busy());
    s
}

fn saved(i: &str) -> Outcome {
    Outcome::Saved {
        id: id(i),
        status: PasswordStatus::NotStored,
        keychain: KeychainOutcome::Done,
        totp: TotpSave {
            status: TotpStatus::NotStored,
            failed: None,
        },
    }
}

fn snap(settings: AppSettings, read_only: Option<SettingsLoadError>) -> SettingsMsg {
    SettingsMsg::App(Box::new(AppSnapshot::of(settings, read_only)))
}

fn has_focus(fx: &[SettingsEffect]) -> bool {
    matches!(fx.first(), Some(SettingsEffect::FocusWindow))
}

fn has_close(fx: &[SettingsEffect]) -> bool {
    fx.iter().any(|e| matches!(e, SettingsEffect::CloseWindow))
}

fn dock_job(fx: &[SettingsEffect]) -> Option<AppJob> {
    match fx {
        [] => None,
        [SettingsEffect::App(j)] => Some(j.clone()),
        other => panic!("unexpected {other:?}"),
    }
}

/// T20: the toggle's view and jobs over the snapshot, read-only and in-flight states.
#[test]
fn dock_section_table() {
    let mut s = ready();
    // No snapshot yet: checked (the default), disabled, no job.
    let v = s.view().dock;
    assert_eq!(
        v,
        DockView {
            checked: true,
            enabled: false,
            error: None
        }
    );
    assert_eq!(dock_job(&s.update(SettingsMsg::SetShowInDock(false))), None);
    // Writable, stored on.
    s.update(snap(AppSettings::default(), None));
    assert_eq!(
        s.view().dock,
        DockView {
            checked: true,
            enabled: true,
            error: None
        }
    );
    // Same value → nothing.
    assert_eq!(dock_job(&s.update(SettingsMsg::SetShowInDock(true))), None);
    // Other value → one job; a second click while it runs → nothing.
    let job = dock_job(&s.update(SettingsMsg::SetShowInDock(false))).unwrap();
    let AppJob::SetShowInDock { seq, on: false } = job else {
        panic!("{job:?}")
    };
    assert!(!s.view().dock.enabled, "in flight");
    assert_eq!(dock_job(&s.update(SettingsMsg::SetShowInDock(true))), None);
    // A snapshot answering another job keeps it in flight.
    let mut other = AppSnapshot::of(AppSettings::default(), None);
    other.answered = Some(AppSeq::next());
    s.update(SettingsMsg::App(Box::new(other)));
    assert!(!s.view().dock.enabled);
    // The answer ends it and shows the stored value.
    let mut answer = AppSnapshot::of(AppSettings::default().with_show_in_dock(false), None);
    answer.answered = Some(seq);
    s.update(SettingsMsg::App(Box::new(answer)));
    assert_eq!(
        s.view().dock,
        DockView {
            checked: false,
            enabled: true,
            error: None
        }
    );
    // A failed write: the stored value stays, with the inline error.
    let mut failed = AppSnapshot::of(AppSettings::default().with_show_in_dock(false), None);
    failed.error = Some(AppJobError::Io(std::io::ErrorKind::PermissionDenied));
    s.update(SettingsMsg::App(Box::new(failed)));
    let v = s.view().dock;
    assert!(!v.checked && v.enabled);
    assert_eq!(
        v.error.as_deref(),
        Some("Settings not saved: cannot write settings.toml: permission denied")
    );
    // Read-only: disabled, checked (the default), the read error.
    let e = SettingsLoadError::WrongType {
        key: crate::settings::SettingsKey::ShowInDock,
    };
    s.update(snap(AppSettings::default(), Some(e)));
    let v = s.view().dock;
    assert!(v.checked && !v.enabled);
    assert_eq!(
        v.error.as_deref(),
        Some("Settings not changed: settings.toml: field `show_in_dock`: wrong type")
    );
    assert_eq!(dock_job(&s.update(SettingsMsg::SetShowInDock(false))), None);
}

/// T21: `SetShowInDock` passes the busy and read-only filters and no other, like
/// `SetConnectOnLaunch`; it ends a running recording.
#[test]
fn set_show_in_dock_filters() {
    for on in [true, false] {
        let m = SettingsMsg::SetShowInDock(on);
        let c = SettingsMsg::SetConnectOnLaunch(on);
        assert!(busy_passes(&m));
        assert!(read_only_passes(&m));
        assert!(!prompt_passes(&m));
        assert!(!sheet_passes(&m));
        assert!(!confirm_passes(&m));
        for f in [
            busy_passes,
            read_only_passes,
            prompt_passes,
            sheet_passes,
            confirm_passes,
            ends_recording,
        ] {
            assert_eq!(f(&m), f(&c));
        }
        assert!(ends_recording(&m));
    }
}

/// Starts a new Profile, fills it and saves; returns the effects of `Save`.
fn add_and_save(s: &mut SettingsState) {
    s.update(SettingsMsg::Add);
    let e = s.edit();
    if let Text::Edit(b) = e.server {
        *b = "lab.example.com".into();
    }
    let e = s.edit();
    if let Text::Edit(b) = e.username {
        *b = "carol".into();
    }
    let fx = s.update(SettingsMsg::Save);
    assert!(
        matches!(fx.as_slice(), [SettingsEffect::Run(j)] if matches!(**j, Job::Save { .. })),
        "{fx:?}"
    );
}

fn with(p: &str, name: &str) -> Vec<Profile> {
    let mut l = list();
    l.push(profile(p, name));
    l
}

/// T22 (AC4): Save of a new Profile keeps the window, selects the Profile, shows the Profiles
/// tab (a tab chosen while busy is undone), focuses first and reveals it.
#[test]
fn save_new_keeps_window_selects_and_focuses() {
    let mut s = ready();
    assert_eq!(s.view().reveal, None);
    add_and_save(&mut s);
    assert!(s.update(SettingsMsg::Tab(SettingsTab::General)).is_empty());
    assert_eq!(s.view().history.tab, SettingsTab::General);
    let fx = s.update(worker(with(P3, "New Profile"), saved(P3)));
    assert!(has_focus(&fx), "{fx:?}");
    assert!(!has_close(&fx));
    let v = s.view();
    assert_eq!(v.selected, Some(Selected::Existing(id(P3))));
    assert_eq!(v.history.tab, SettingsTab::Profiles);
    assert_eq!(v.reveal, Some((id(P3), 1)));
    assert!(v.rows.iter().any(|r| r.id == id(P3) && r.selected));
}

/// T23 (AC4): Save of an edit keeps the selection, focuses and reveals; each save gives a new
/// number.
#[test]
fn save_edit_focuses_and_reveals() {
    let mut s = ready();
    for n in 1..=2 {
        let e = s.edit();
        if let Text::Edit(b) = e.name {
            *b = format!("Home {n}");
        }
        let fx = s.update(SettingsMsg::Save);
        assert_eq!(fx.len(), 1, "{fx:?}");
        let fx = s.update(worker(list(), saved(P2)));
        assert!(has_focus(&fx) && !has_close(&fx), "{fx:?}");
        assert_eq!(s.view().selected, Some(Selected::Existing(id(P2))));
        assert_eq!(s.view().reveal, Some((id(P2), n)));
    }
}

/// T24 (AC4): a duplicate selects the copy, focuses and reveals it.
#[test]
fn duplicate_selects_copy_and_focuses() {
    let mut s = ready();
    let fx = s.update(SettingsMsg::Duplicate);
    assert_eq!(fx.len(), 1);
    let fx = s.update(worker(with(P3, "Home copy"), Outcome::Duplicated(id(P3))));
    assert!(has_focus(&fx), "{fx:?}");
    assert!(
        matches!(&fx[1..], [SettingsEffect::Run(j)] if matches!(**j, Job::Status { id, .. } if id == self::id(P3))),
        "{fx:?}"
    );
    assert_eq!(s.view().selected, Some(Selected::Existing(id(P3))));
    assert_eq!(s.view().reveal, Some((id(P3), 1)));
}

/// T25 (AC5): a refused save keeps the form with its error and the selection; no focus, no
/// close, no reveal, the tab unchanged.
#[test]
fn refused_save_keeps_form_and_selection() {
    let mut s = ready();
    add_and_save(&mut s);
    s.update(SettingsMsg::Tab(SettingsTab::General));
    let refused = Outcome::SaveRefused(StoreError::Invalid(FieldError {
        field: Field::ServerUrl,
        reason: Reason::Whitespace,
    }));
    let fx = s.update(worker(list(), refused));
    assert!(fx.is_empty(), "{fx:?}");
    let v = s.view();
    assert_eq!(v.selected, Some(Selected::New));
    assert!(v.error(FormField::Server).is_some(), "{:?}", v.errors);
    assert_eq!(v.reveal, None);
    assert_eq!(v.history.tab, SettingsTab::General);
    assert_eq!(s.form().fields.server, "lab.example.com");
}

/// T26: Save from the unsaved-changes prompt of the close button closes, with no focus.
#[test]
fn save_from_unsaved_prompt_then_close() {
    let mut s = ready();
    let e = s.edit();
    if let Text::Edit(b) = e.name {
        *b = "Home 2".into();
    }
    assert!(s.update(SettingsMsg::CloseRequested).is_empty());
    assert_eq!(s.update(SettingsMsg::Answer(PromptChoice::Save)).len(), 1);
    let fx = s.update(worker(list(), saved(P2)));
    assert!(
        matches!(fx.as_slice(), [SettingsEffect::CloseWindow]),
        "{fx:?}"
    );
}
