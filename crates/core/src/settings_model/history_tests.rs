//! Task 027 T50–T57: the Settings window's History tab.

#![allow(
    clippy::assert_is_empty,
    reason = "test code: effect lists checked empty"
)]

use super::*;
use crate::history::{EndKind, GiveUpKind, HistoryError, SessionRecord};
use crate::profile::ProfileFields;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const GONE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa9";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(name: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(P1), fields)
}

fn rec(p: &str, started_at: u64, ended_at: u64, end: EndKind) -> SessionRecord {
    SessionRecord {
        profile_id: id(p),
        started_at,
        ended_at,
        bytes_in: 12_400_000,
        bytes_out: 999,
        end,
    }
}

/// The history requests of `effects`; any other effect fails the test.
fn reqs(effects: Vec<SettingsEffect>) -> Vec<HistoryRequest> {
    effects
        .into_iter()
        .map(|e| match e {
            SettingsEffect::History(r) => r,
            other => panic!("unexpected effect {other:?}"),
        })
        .collect()
}

fn one(effects: Vec<SettingsEffect>) -> HistoryRequest {
    let r = reqs(effects);
    assert_eq!(r.len(), 1, "{r:?}");
    r[0]
}

/// A loaded, idle window over Work (P1).
fn loaded() -> SettingsState {
    let (mut s, _) = SettingsState::new(vec![profile("Work")], None);
    let fx = s.update(SettingsMsg::Worker(JobResult {
        list: vec![profile("Work")],
        read_only: None,
        outcome: Outcome::Loaded,
    }));
    assert_eq!(fx.len(), 1);
    s.update(SettingsMsg::Worker(JobResult {
        list: vec![profile("Work")],
        read_only: None,
        outcome: Outcome::Status {
            totp: TotpStatus::NotStored,
            id: id(P1),
            status: PasswordStatus::NotStored,
        },
    }));
    assert!(!s.is_busy());
    s
}

fn done(req: HistoryRequest, outcome: HistoryOutcome) -> SettingsMsg {
    SettingsMsg::History(HistoryMsg::Done(HistoryResult {
        epoch: req.epoch,
        job: req.job,
        outcome,
    }))
}

fn three() -> HistoryOutcome {
    HistoryOutcome::Loaded {
        records: vec![
            (rec(P1, 0, 10, EndKind::Disconnected), 0),
            (rec(GONE, 0, 30, EndKind::Dropped), 0),
            (
                rec(
                    P1,
                    0,
                    20,
                    EndKind::GaveUp {
                        reason: GiveUpKind::AuthFailed,
                    },
                ),
                3600,
            ),
        ],
        skipped: 0,
    }
}

/// A window on the History tab with three records loaded.
fn with_rows() -> (SettingsState, HistoryRequest) {
    let mut s = loaded();
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    assert!(s.update(done(req, three())).is_empty());
    (s, req)
}

/// T50 (AC5, §13 l.5): selecting History loads; Profiles doesn't; re-selecting reloads.
#[test]
fn selecting_history_loads() {
    let mut s = loaded();
    assert_eq!(s.view().history.tab, SettingsTab::Profiles);
    assert!(s.update(SettingsMsg::Tab(SettingsTab::Profiles)).is_empty());
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    assert_eq!(req.job, HistoryJob::Load);
    assert_eq!(s.view().history.tab, SettingsTab::History);
    // A second select while the load runs sends nothing.
    assert!(s.update(SettingsMsg::Tab(SettingsTab::History)).is_empty());
    s.update(done(req, three()));
    assert!(s.update(SettingsMsg::Tab(SettingsTab::Profiles)).is_empty());
    let again = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    assert_eq!(again, req, "same window, same job");
}

/// T51 / T52 (AC5): rows newest first; a deleted Profile's label; a rename shows the new name;
/// the texts of each column.
#[test]
fn rows_newest_first_with_names() {
    let (mut s, _) = with_rows();
    let v = s.view().history;
    let names: Vec<&str> = v.rows.iter().map(|r| r.profile.as_str()).collect();
    assert_eq!(names, ["deleted Profile", "Work", "Work"]);
    let ends: Vec<&str> = v.rows.iter().map(|r| r.end.as_str()).collect();
    assert_eq!(
        ends,
        ["Dropped", "Gave up: authentication failed", "Disconnected"]
    );
    let r = &v.rows[1];
    assert_eq!(r.start, "1970-01-01 01:00");
    assert_eq!(r.duration, "20s");
    assert_eq!(r.bytes_in, "12.4 MB");
    assert_eq!(r.bytes_out, "999 B");
    assert_eq!(v.note, None);
    // A rename (a new list from the worker) shows the new name.
    s.update(SettingsMsg::Worker(JobResult {
        list: vec![profile("Office")],
        read_only: None,
        outcome: Outcome::Loaded,
    }));
    let names: Vec<String> = s
        .view()
        .history
        .rows
        .iter()
        .map(|r| r.profile.clone())
        .collect();
    assert_eq!(names, ["deleted Profile", "Office", "Office"]);
}

/// T54 (AC5): `Clear History` needs the confirm.
#[test]
fn clear_history_needs_confirm() {
    let (mut s, _) = with_rows();
    assert!(
        s.update(SettingsMsg::History(HistoryMsg::ClearClicked))
            .is_empty()
    );
    assert_eq!(
        s.view().history.confirm.as_deref(),
        Some("Clear all 3 sessions? This can't be undone.")
    );
    assert!(
        s.update(SettingsMsg::History(HistoryMsg::CancelClear))
            .is_empty()
    );
    assert_eq!(s.view().history.confirm, None);
    // `ConfirmClear` without the confirm open sends nothing.
    assert!(
        s.update(SettingsMsg::History(HistoryMsg::ConfirmClear))
            .is_empty()
    );
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    let req = one(s.update(SettingsMsg::History(HistoryMsg::ConfirmClear)));
    assert_eq!(req.job, HistoryJob::Clear);
    assert_eq!(s.view().history.confirm, None);
    s.update(done(req, HistoryOutcome::Cleared));
    let v = s.view().history;
    assert!(v.rows.is_empty());
    assert_eq!(v.empty_row, Some("No connections yet."));
    assert_eq!(v.note, None);
    assert!(!v.clear_enabled);
}

/// T55 (AC5): when `Clear History` is enabled.
#[test]
fn clear_enabled_states() {
    let mut s = loaded();
    assert!(!s.view().history.clear_enabled, "not loaded");
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    assert!(!s.view().history.clear_enabled, "loading");
    s.update(done(
        req,
        HistoryOutcome::Loaded {
            records: Vec::new(),
            skipped: 0,
        },
    ));
    assert!(!s.view().history.clear_enabled, "no rows");
    assert_eq!(s.view().history.empty_row, Some("No connections yet."));
    assert_eq!(s.view().history.note, None);
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    s.update(done(req, three()));
    assert!(s.view().history.clear_enabled, "rows");
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    assert!(!s.view().history.clear_enabled, "a job in flight");
    s.update(done(req, HistoryOutcome::Failed(HistoryError::TooLarge)));
    let v = s.view().history;
    assert!(v.clear_enabled, "a failed read can be cleared");
    assert_eq!(v.note, Some("History could not be read"));
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    assert_eq!(
        s.view().history.confirm.as_deref(),
        Some("Clear all sessions? This can't be undone.")
    );
    s.update(SettingsMsg::History(HistoryMsg::CancelClear));
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    s.update(done(req, HistoryOutcome::Unavailable));
    let v = s.view().history;
    assert!(!v.clear_enabled, "no data directory");
    assert_eq!(v.note, Some("History could not be read"));
    // `ClearClicked` on the Profiles tab opens nothing.
    let (mut s, _) = with_rows();
    s.update(SettingsMsg::Tab(SettingsTab::Profiles));
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    assert_eq!(s.view().history.confirm, None);
}

/// T56: a result of another window or of a job not in flight changes nothing.
#[test]
fn results_of_another_window_or_job_are_ignored() {
    let (mut s, old) = with_rows();
    let other = SettingsState::new(Vec::new(), None).0;
    let mut o = other;
    let theirs = one(o.update(SettingsMsg::Tab(SettingsTab::History)));
    assert_ne!(theirs.epoch, old.epoch);
    let before = s.view().history;
    s.update(done(
        theirs,
        HistoryOutcome::Loaded {
            records: Vec::new(),
            skipped: 0,
        },
    ));
    assert_eq!(s.view().history, before, "another window");
    // A Load result while a Clear is in flight.
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    let clear = one(s.update(SettingsMsg::History(HistoryMsg::ConfirmClear)));
    s.update(done(
        HistoryRequest {
            epoch: clear.epoch,
            job: HistoryJob::Load,
        },
        HistoryOutcome::Loaded {
            records: Vec::new(),
            skipped: 0,
        },
    ));
    assert_eq!(s.view().history.rows.len(), 3);
    // A result with nothing in flight.
    s.update(done(clear, HistoryOutcome::Cleared));
    s.update(done(clear, three()));
    assert!(s.view().history.rows.is_empty());
}

/// The new messages, one per kind.
fn new_msgs(epoch_of: HistoryRequest) -> Vec<(&'static str, SettingsMsg)> {
    vec![
        ("Tab(Profiles)", SettingsMsg::Tab(SettingsTab::Profiles)),
        ("Tab(History)", SettingsMsg::Tab(SettingsTab::History)),
        (
            "ClearClicked",
            SettingsMsg::History(HistoryMsg::ClearClicked),
        ),
        (
            "ConfirmClear",
            SettingsMsg::History(HistoryMsg::ConfirmClear),
        ),
        ("CancelClear", SettingsMsg::History(HistoryMsg::CancelClear)),
        ("Done", done(epoch_of, three())),
    ]
}

/// T57 (G5): each filter row × each new message (the module's table), and the confirm's
/// behaviour.
#[test]
fn filters_for_new_messages() {
    let req = with_rows().1;
    for (name, msg) in new_msgs(req) {
        let done = name == "Done";
        let clicks = matches!(name, "ConfirmClear" | "CancelClear");
        assert!(busy_passes(&msg), "busy × {name}");
        assert!(read_only_passes(&msg), "read-only × {name}");
        assert_eq!(prompt_passes(&msg), done, "prompt × {name}");
        assert_eq!(sheet_passes(&msg), done, "sheet × {name}");
        assert_eq!(confirm_passes(&msg), done || clicks, "confirm × {name}");
    }
    // The confirm's row for the window's other messages.
    for msg in [
        SettingsMsg::CloseRequested,
        SettingsMsg::Add,
        SettingsMsg::OpenImport,
        SettingsMsg::Save,
        SettingsMsg::Select(id(P1)),
        SettingsMsg::Answer(PromptChoice::Cancel),
        SettingsMsg::SetOpenAtLogin(true),
    ] {
        assert!(!confirm_passes(&msg), "{msg:?}");
    }
    for msg in [
        SettingsMsg::Active(None),
        SettingsMsg::Worker(JobResult {
            list: Vec::new(),
            read_only: None,
            outcome: Outcome::Loaded,
        }),
    ] {
        assert!(confirm_passes(&msg), "{msg:?}");
    }

    // Behaviour: with the confirm open the close button does nothing.
    let (mut s, _) = with_rows();
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    assert!(s.update(SettingsMsg::CloseRequested).is_empty());
    assert!(s.update(SettingsMsg::Tab(SettingsTab::Profiles)).is_empty());
    assert_eq!(s.view().history.tab, SettingsTab::History);
    assert!(s.view().history.confirm.is_some());

    // A Profile prompt open: a tab switch is ignored, a result is applied.
    let (mut s, _) = with_rows();
    s.update(SettingsMsg::Tab(SettingsTab::Profiles));
    let load = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    s.update(SettingsMsg::Tab(SettingsTab::Profiles));
    s.update(SettingsMsg::DeleteClicked);
    assert!(s.view().prompt.is_some());
    s.update(SettingsMsg::Tab(SettingsTab::History));
    assert_eq!(s.view().history.tab, SettingsTab::Profiles);
    s.update(done(
        load,
        HistoryOutcome::Loaded {
            records: Vec::new(),
            skipped: 0,
        },
    ));
    assert!(s.view().history.rows.is_empty());

    // Busy (the window's first load) and read-only: the tab works.
    let (mut s, _) = SettingsState::new(vec![profile("Work")], None);
    assert!(s.is_busy());
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    s.update(done(req, three()));
    assert_eq!(s.view().history.rows.len(), 3, "busy");
    let (mut s, _) = SettingsState::new(Vec::new(), None);
    s.update(SettingsMsg::Worker(JobResult {
        list: Vec::new(),
        read_only: Some(ReadOnlyCause::Unavailable),
        outcome: Outcome::Loaded,
    }));
    let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    s.update(done(req, three()));
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    let clear = one(s.update(SettingsMsg::History(HistoryMsg::ConfirmClear)));
    assert_eq!(clear.job, HistoryJob::Clear, "read-only");
}

/// Task 045.03 (AC6, §13 State transitions): the table's empty row `No connections yet.` is set
/// only for a loaded history with no record (also after a clear); the note is `None` then, and
/// `History could not be read` for a failed or unavailable history.
#[test]
fn empty_row_only_when_loaded_empty() {
    type Case = (&'static str, Option<&'static str>, Option<&'static str>);
    let empty = || HistoryOutcome::Loaded {
        records: Vec::new(),
        skipped: 0,
    };
    let one_record = || HistoryOutcome::Loaded {
        records: vec![(rec(P1, 0, 10, EndKind::Disconnected), 0)],
        skipped: 0,
    };
    let mut cases: Vec<(Case, SettingsState)> = Vec::new();
    // NotLoaded.
    cases.push((("NotLoaded", None, None), loaded()));
    // Loading.
    let mut s = loaded();
    let _ = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
    cases.push((("Loading", None, None), s));
    // Loaded(0), Loaded(1), Failed, Unavailable.
    for (name, outcome, want_row, want_note) in [
        ("Loaded(0)", empty(), Some("No connections yet."), None),
        ("Loaded(1)", one_record(), None, None),
        (
            "Failed",
            HistoryOutcome::Failed(HistoryError::TooLarge),
            None,
            Some("History could not be read"),
        ),
        (
            "Unavailable",
            HistoryOutcome::Unavailable,
            None,
            Some("History could not be read"),
        ),
    ] {
        let mut s = loaded();
        let req = one(s.update(SettingsMsg::Tab(SettingsTab::History)));
        s.update(done(req, outcome));
        cases.push(((name, want_row, want_note), s));
    }
    // Cleared.
    let (mut s, _) = with_rows();
    s.update(SettingsMsg::History(HistoryMsg::ClearClicked));
    let req = one(s.update(SettingsMsg::History(HistoryMsg::ConfirmClear)));
    s.update(done(req, HistoryOutcome::Cleared));
    cases.push((("Cleared", Some("No connections yet."), None), s));
    assert_eq!(cases.len(), 7);
    for ((name, want_row, want_note), s) in cases {
        let v = s.view().history;
        assert_eq!(v.empty_row, want_row, "{name}: empty row");
        assert_eq!(v.note, want_note, "{name}: note");
        assert_eq!(
            v.empty_row.is_some(),
            v.rows.is_empty() && want_row.is_some(),
            "{name}"
        );
    }
}
