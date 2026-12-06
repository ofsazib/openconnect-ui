//! Task 042: the sidebar's sections, the `In Keychain` / `Change` / `Cancel` secret rows, the
//! Profile header and the empty state.

#![allow(
    clippy::assert_is_empty,
    reason = "test code: effect lists checked empty"
)]

use super::*;
use crate::history::{EndKind, SessionRecord};
use crate::profile::{ProfileFields, Protocol};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn work() -> Vec<Profile> {
    vec![profile(P1, "Work"), profile(P2, "Home")]
}

fn result(outcome: Outcome) -> SettingsMsg {
    SettingsMsg::Worker(JobResult {
        list: work(),
        read_only: None,
        outcome,
    })
}

/// An idle window over Work (P1) with these statuses.
fn opened(status: PasswordStatus, totp: TotpStatus) -> SettingsState {
    let (mut s, _) = SettingsState::new(work(), None);
    s.update(result(Outcome::Loaded));
    // `Loaded` selects the first row by name: "Home" (P2); switch to P1.
    s.update(result(Outcome::Status {
        id: id(P2),
        status: PasswordStatus::NotStored,
        totp: TotpStatus::NotStored,
    }));
    s.update(SettingsMsg::Select(id(P1)));
    s.update(result(Outcome::Status {
        id: id(P1),
        status,
        totp,
    }));
    assert!(!s.is_busy());
    s
}

fn stored() -> SettingsState {
    opened(PasswordStatus::Stored, TotpStatus::Stored)
}

fn buffer(s: &SettingsState, kind: SecretKind) -> String {
    match kind {
        SecretKind::Password => s.form().password.as_str().to_owned(),
        SecretKind::Totp => s.form().totp.as_str().to_owned(),
    }
}

fn row(s: &SettingsState, kind: SecretKind) -> SecretRow {
    match kind {
        SecretKind::Password => s.view().password_row,
        SecretKind::Totp => s.view().totp_row,
    }
}

fn change_enabled(s: &SettingsState, kind: SecretKind) -> bool {
    match kind {
        SecretKind::Password => s.view().change_password,
        SecretKind::Totp => s.view().change_totp,
    }
}

fn type_secret(s: &mut SettingsState, kind: SecretKind, text: &str) {
    let e = s.edit();
    let secret = match kind {
        SecretKind::Password => e.password,
        SecretKind::Totp => e.totp,
    };
    let Secret::Edit(b) = secret else {
        panic!("{kind:?} not editable")
    };
    b.insert_text(text, 0);
}

const KINDS: [SecretKind; 2] = [SecretKind::Password, SecretKind::Totp];
const FIELD: SecretRow = SecretRow::Field { cancel: false };
const CHANGING: SecretRow = SecretRow::Field { cancel: true };

/// AC 1, §13 line 1: each sidebar item selects its section; only History asks for a Load.
#[test]
fn sidebar_sections_select() {
    assert_eq!(
        text::SECTIONS.map(|(_, l)| l),
        ["Profiles", "Trusted", "History", "General"]
    );
    for (tab, label) in text::SECTIONS {
        let mut s = stored();
        let fx = s.update(SettingsMsg::Tab(tab));
        assert_eq!(s.view().history.tab, tab, "{label}");
        let loads = fx
            .iter()
            .any(|e| matches!(e, SettingsEffect::History(r) if r.job == HistoryJob::Load));
        assert_eq!(loads, tab == SettingsTab::History, "{label}");
        assert_eq!(fx.len(), usize::from(loads), "{label}");
    }
}

/// AC 4, §13 line 5: a stored secret is `In Keychain`; Change → empty field; Cancel → `In
/// Keychain` with nothing typed kept; `NotStored` / `Unknown` show the field and ignore Change.
#[test]
fn secret_row_in_keychain_change_cancel() {
    for kind in KINDS {
        let mut s = stored();
        assert_eq!(row(&s, kind), SecretRow::InKeychain, "{kind:?}");
        assert!(change_enabled(&s, kind), "{kind:?}");
        s.update(SettingsMsg::ChangeSecret(kind));
        assert_eq!(row(&s, kind), CHANGING, "{kind:?}");
        assert_eq!(buffer(&s, kind), "", "{kind:?}");
        type_secret(&mut s, kind, "x");
        assert!(s.is_dirty(), "{kind:?}");
        s.update(SettingsMsg::CancelChange(kind));
        assert_eq!(row(&s, kind), SecretRow::InKeychain, "{kind:?}");
        assert_eq!(buffer(&s, kind), "", "{kind:?}");
        assert!(!s.is_dirty(), "{kind:?}");
        // Cancel again: nothing to cancel, nothing changes.
        s.update(SettingsMsg::CancelChange(kind));
        assert_eq!(row(&s, kind), SecretRow::InKeychain, "{kind:?}");
        for (pw, totp) in [
            (PasswordStatus::NotStored, TotpStatus::NotStored),
            (PasswordStatus::Unknown, TotpStatus::Unknown),
        ] {
            let mut s = opened(pw, totp);
            assert_eq!(row(&s, kind), FIELD, "{kind:?} {pw:?}");
            assert!(!change_enabled(&s, kind), "{kind:?} {pw:?}");
            s.update(SettingsMsg::ChangeSecret(kind));
            assert_eq!(row(&s, kind), FIELD, "{kind:?} {pw:?}");
        }
    }
    // The two rows are independent.
    let mut s = stored();
    s.update(SettingsMsg::ChangeSecret(SecretKind::Password));
    assert_eq!(s.view().totp_row, SecretRow::InKeychain);
}

/// AC 4 class: every site that clears a typed secret also ends its Change.
#[test]
fn secret_change_resets_where_buffer_clears() {
    type Step = fn(&mut SettingsState);
    let steps: [(&str, Step, &[SecretKind]); 9] = [
        ("Revert", |s| drop(s.update(SettingsMsg::Revert)), &KINDS),
        (
            "Select other",
            |s| {
                s.update(SettingsMsg::Select(id(P2)));
                s.update(SettingsMsg::Answer(PromptChoice::Discard));
                s.update(result(Outcome::Status {
                    id: id(P2),
                    status: PasswordStatus::Stored,
                    totp: TotpStatus::Stored,
                }));
            },
            &KINDS,
        ),
        (
            "Add",
            |s| {
                s.update(SettingsMsg::Add);
                s.update(SettingsMsg::Answer(PromptChoice::Discard));
            },
            &KINDS,
        ),
        (
            "Duplicate",
            |s| {
                s.update(SettingsMsg::Duplicate);
                s.update(SettingsMsg::Answer(PromptChoice::Discard));
                s.update(result(Outcome::Duplicated(id(P2))));
            },
            &KINDS,
        ),
        (
            "SetAuth(Sso)",
            |s| {
                drop(s.update(SettingsMsg::SetAuth(Auth::Sso)));
                drop(s.update(SettingsMsg::SetAuth(Auth::Password)));
            },
            &KINDS,
        ),
        (
            "SetRemember(false)",
            |s| drop(s.update(SettingsMsg::SetRemember(false))),
            &[SecretKind::Password],
        ),
        (
            "Save result",
            |s| {
                s.update(SettingsMsg::Save);
                s.update(result(Outcome::Saved {
                    id: id(P1),
                    status: PasswordStatus::Stored,
                    keychain: KeychainOutcome::Done,
                    totp: TotpSave {
                        status: TotpStatus::Stored,
                        failed: None,
                    },
                }));
            },
            &KINDS,
        ),
        (
            "Save refused",
            |s| {
                s.update(SettingsMsg::Save);
                s.update(result(Outcome::SaveRefused(StoreError::Encode)));
            },
            &KINDS,
        ),
        (
            "Forget result",
            |s| {
                s.update(SettingsMsg::ForgetClicked);
                s.update(SettingsMsg::Answer(PromptChoice::Confirm));
                s.update(result(Outcome::Forgot {
                    id: id(P1),
                    result: Ok(()),
                    status: PasswordStatus::NotStored,
                    totp: TotpStatus::Stored,
                }));
            },
            &[SecretKind::Password],
        ),
    ];
    for (name, step, kinds) in steps {
        for &kind in kinds {
            let mut s = stored();
            s.update(SettingsMsg::ChangeSecret(kind));
            type_secret(&mut s, kind, "Q");
            assert_eq!(row(&s, kind), CHANGING, "{name} {kind:?}");
            step(&mut s);
            assert!(
                s.view().prompt.is_none(),
                "{name} {kind:?}: prompt left open"
            );
            assert_ne!(row(&s, kind), CHANGING, "{name} {kind:?}: Change not ended");
            assert_eq!(buffer(&s, kind), "", "{name} {kind:?}");
        }
    }
}

/// A loaded History section with one record, so `Clear History` can open its confirm.
fn with_confirm(s: &mut SettingsState) {
    let fx = s.update(SettingsMsg::Tab(SettingsTab::History));
    let Some(SettingsEffect::History(req)) = fx.into_iter().next() else {
        panic!("no load")
    };
    s.update(SettingsMsg::History(HistoryMsg::Done(HistoryResult {
        epoch: req.epoch,
        job: req.job,
        outcome: HistoryOutcome::Loaded {
            records: vec![(
                SessionRecord {
                    profile_id: id(P1),
                    started_at: 0,
                    ended_at: 10,
                    bytes_in: 1,
                    bytes_out: 1,
                    end: EndKind::Disconnected,
                },
                0,
            )],
            skipped: 0,
        },
    })));
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    assert!(s.view().history.confirm.is_some());
}

/// Guard row 1: busy, read-only, prompt, sheet and confirm refuse both messages; both end a
/// running recording.
#[test]
fn change_messages_refused_by_filters() {
    type Setup = fn(&mut SettingsState);
    let states: [(&str, Setup); 5] = [
        ("busy", |s| {
            s.update(SettingsMsg::Select(id(P2)));
            assert!(s.is_busy());
        }),
        ("read-only", |s| {
            s.update(SettingsMsg::Worker(JobResult {
                list: work(),
                read_only: Some(ReadOnlyCause::Unavailable),
                outcome: Outcome::Loaded,
            }));
        }),
        ("prompt", |s| {
            s.update(SettingsMsg::DeleteClicked);
            assert!(s.view().prompt.is_some());
        }),
        ("sheet", |s| {
            s.update(SettingsMsg::OpenImport);
            assert!(s.view().sheet.is_some());
        }),
        ("confirm", with_confirm),
    ];
    for (name, setup) in states {
        for kind in KINDS {
            // Change refused.
            let mut s = stored();
            setup(&mut s);
            let before = s.view();
            s.update(SettingsMsg::ChangeSecret(kind));
            assert!(s.view() == before, "{name} {kind:?}: Change acted");
            assert_ne!(row(&s, kind), CHANGING, "{name} {kind:?}");
            // Cancel refused: a Change made before the state stays.
            let mut s = stored();
            s.update(SettingsMsg::ChangeSecret(kind));
            setup(&mut s);
            let dirty = s.is_dirty();
            let before = s.view();
            s.update(SettingsMsg::CancelChange(kind));
            assert!(s.view() == before, "{name} {kind:?}: Cancel acted");
            assert_eq!(s.is_dirty(), dirty, "{name} {kind:?}");
        }
    }
    // A recording ends at Change.
    let mut s = stored();
    s.update(SettingsMsg::App(Box::new(AppSnapshot::of(
        crate::settings::AppSettings::default(),
        None,
    ))));
    s.update(SettingsMsg::Hotkey(HotkeyMsg::Record));
    assert!(s.hotkey_recording());
    s.update(SettingsMsg::ChangeSecret(SecretKind::Password));
    assert!(!s.hotkey_recording());
}

/// Guard row 2: `Change` acts only on its closed allow-list; every other dimension refuses
/// and the button's enabled flag says the same.
#[test]
fn change_secret_allow_list() {
    type Setup = fn(&mut SettingsState);
    // (case, setup, acts for Password, acts for Totp)
    let cases: [(&str, PasswordStatus, TotpStatus, Setup, bool, bool); 6] = [
        (
            "stored, editable",
            PasswordStatus::Stored,
            TotpStatus::Stored,
            |_| {},
            true,
            true,
        ),
        (
            "not stored",
            PasswordStatus::NotStored,
            TotpStatus::NotStored,
            |_| {},
            false,
            false,
        ),
        (
            "unknown",
            PasswordStatus::Unknown,
            TotpStatus::Unknown,
            |_| {},
            false,
            false,
        ),
        (
            "sso",
            PasswordStatus::Stored,
            TotpStatus::Stored,
            |s| drop(s.update(SettingsMsg::SetAuth(Auth::Sso))),
            false,
            false,
        ),
        (
            "remember off",
            PasswordStatus::Stored,
            TotpStatus::Stored,
            |s| drop(s.update(SettingsMsg::SetRemember(false))),
            false,
            true,
        ),
        (
            "busy",
            PasswordStatus::Stored,
            TotpStatus::Stored,
            |s| drop(s.update(SettingsMsg::Select(id(P2)))),
            false,
            false,
        ),
    ];
    for (name, pw, totp, setup, acts_pw, acts_totp) in cases {
        for (kind, acts) in [
            (SecretKind::Password, acts_pw),
            (SecretKind::Totp, acts_totp),
        ] {
            let mut s = opened(pw, totp);
            setup(&mut s);
            assert_eq!(change_enabled(&s, kind), acts, "{name} {kind:?}");
            let before = s.view();
            s.update(SettingsMsg::ChangeSecret(kind));
            if acts {
                assert_eq!(row(&s, kind), CHANGING, "{name} {kind:?}");
            } else {
                assert!(s.view() == before, "{name} {kind:?}: acted");
            }
        }
    }
}

/// §4c header: name, server and protocol as typed; none without a selection.
#[test]
fn header_follows_form() {
    let mut s = stored();
    let h = s.view().header.unwrap();
    assert_eq!(
        (h.name.as_str(), h.server.as_str(), h.protocol),
        ("Work", "https://vpn.example.com", Protocol::Anyconnect)
    );
    let Text::Edit(name) = s.edit().name else {
        panic!("name not editable")
    };
    name.push_str(" 2");
    s.update(SettingsMsg::SetProtocol(Protocol::Gp));
    let h = s.view().header.unwrap();
    assert_eq!((h.name.as_str(), h.protocol), ("Work 2", Protocol::Gp));
    // No selection: no header.
    let (s, _) = SettingsState::new(Vec::new(), None);
    assert!(s.view().header.is_none());
    // The header's Debug carries neither the name nor the server.
    let d = format!("{h:?}");
    assert!(!d.contains("Work") && !d.contains("vpn.example.com"), "{d}");
}

/// §13 line 6: the empty state only with no Profile and no selection.
#[test]
fn empty_state_only_without_profiles() {
    let (mut s, _) = SettingsState::new(Vec::new(), None);
    s.update(SettingsMsg::Worker(JobResult {
        list: Vec::new(),
        read_only: None,
        outcome: Outcome::Loaded,
    }));
    assert!(s.view().empty);
    s.update(SettingsMsg::Add);
    assert!(!s.view().empty, "a draft is being edited");
    assert!(!stored().view().empty);
}

/// Task 021.01 AC5: `Shown` passes every filter state (idle, busy, read-only, prompt, sheet,
/// History confirm) and re-reads the login item once its first read has answered.
#[test]
fn shown_accepted_in_every_state() {
    use crate::login_item::{AppLocation, LoginItemJob, LoginItemResult, LoginItemStatus};
    type Setup = fn(&mut SettingsState);
    let states: [(&str, Setup); 6] = [
        ("idle", |_| {}),
        ("busy", |s| {
            s.update(SettingsMsg::Select(id(P1)));
            assert!(s.is_busy());
        }),
        ("read-only", |s| {
            s.update(SettingsMsg::Worker(JobResult {
                list: work(),
                read_only: Some(ReadOnlyCause::Unavailable),
                outcome: Outcome::Loaded,
            }));
        }),
        ("prompt", |s| {
            s.update(SettingsMsg::DeleteClicked);
            assert!(s.view().prompt.is_some());
        }),
        ("sheet", |s| {
            s.update(SettingsMsg::OpenImport);
            assert!(s.view().sheet.is_some());
        }),
        ("confirm", with_confirm),
    ];
    for (name, setup) in states {
        let (mut s, fx) = SettingsState::new(work(), None);
        let read = fx
            .into_iter()
            .find_map(|e| match e {
                SettingsEffect::LoginItem(r) => Some(r),
                _ => None,
            })
            .unwrap();
        s.update(SettingsMsg::LoginItemDone(LoginItemResult {
            epoch: read.epoch,
            job: read.job,
            call: Ok(()),
            status: Ok(LoginItemStatus::Enabled),
            location: AppLocation::Applications,
        }));
        s.update(result(Outcome::Loaded));
        s.update(result(Outcome::Status {
            id: id(P2),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        }));
        setup(&mut s);
        let fx = s.update(SettingsMsg::Shown);
        assert!(
            matches!(
                fx.as_slice(),
                [SettingsEffect::LoginItem(r)] if r.job == LoginItemJob::Read && r.epoch == read.epoch
            ),
            "{name}: {fx:?}"
        );
    }
}
