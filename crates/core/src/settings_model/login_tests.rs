//! Task 021 T4–T13: the General section (Open at login) of the Settings view model, driven
//! message by message.

use super::*;
use crate::login_item::{
    AppLocation, LoginItemError, LoginItemJob, LoginItemRequest, LoginItemResult, LoginItemStatus,
    UnknownStatus, WindowEpoch,
};

use AppLocation as L;
use LoginItemJob as J;
use LoginItemStatus as S;

/// The login-item requests of `effects`; any other effect fails the test.
fn reqs(effects: Vec<SettingsEffect>) -> Vec<LoginItemRequest> {
    effects
        .into_iter()
        .map(|e| match e {
            SettingsEffect::LoginItem(r) => r,
            other => panic!("unexpected effect {other:?}"),
        })
        .collect()
}

fn jobs(effects: Vec<SettingsEffect>) -> Vec<LoginItemJob> {
    reqs(effects).into_iter().map(|r| r.job).collect()
}

/// A new window: the state and its login-item `Read` request.
fn fresh() -> (SettingsState, LoginItemRequest) {
    let (s, fx) = SettingsState::new(Vec::new(), None);
    let read = fx
        .into_iter()
        .find_map(|e| match e {
            SettingsEffect::LoginItem(r) => Some(r),
            _ => None,
        })
        .unwrap();
    (s, read)
}

/// A result for `req` with the app in /Applications.
fn done(
    req: LoginItemRequest,
    call: Result<(), LoginItemError>,
    status: Result<LoginItemStatus, UnknownStatus>,
) -> SettingsMsg {
    done_at(req, call, status, L::Applications)
}

fn done_at(
    req: LoginItemRequest,
    call: Result<(), LoginItemError>,
    status: Result<LoginItemStatus, UnknownStatus>,
    location: AppLocation,
) -> SettingsMsg {
    SettingsMsg::LoginItemDone(LoginItemResult {
        epoch: req.epoch,
        job: req.job,
        call,
        status,
        location,
    })
}

/// A window whose first read answered `status` (app in /Applications), and its epoch.
fn read_as(status: Result<LoginItemStatus, UnknownStatus>) -> (SettingsState, WindowEpoch) {
    read_at(status, L::Applications)
}

/// A window whose first read answered `status` at `location`, and its epoch.
fn read_at(
    status: Result<LoginItemStatus, UnknownStatus>,
    location: AppLocation,
) -> (SettingsState, WindowEpoch) {
    let (mut s, read) = fresh();
    assert!(s.update(done_at(read, Ok(()), status, location)).is_empty());
    (s, read.epoch)
}

fn known(status: LoginItemStatus) -> (SettingsState, WindowEpoch) {
    read_as(Ok(status))
}

/// One request of `effects` with job `job` and the window's epoch.
fn one(effects: Vec<SettingsEffect>, epoch: WindowEpoch, job: LoginItemJob) -> LoginItemRequest {
    let r = reqs(effects);
    assert_eq!(r, vec![LoginItemRequest { epoch, job }]);
    r[0]
}

/// T13: a new window asks for the Profiles (`Load`) and the login item's status (`Read`).
#[test]
fn new_reads_login_item() {
    let (_, fx) = SettingsState::new(Vec::new(), None);
    assert_eq!(fx.len(), 2, "{fx:?}");
    assert!(matches!(&fx[0], SettingsEffect::Run(j) if matches!(**j, Job::Load)));
    assert!(matches!(
        fx[1],
        SettingsEffect::LoginItem(LoginItemRequest { job: J::Read, .. })
    ));
    // Each window takes its own epoch.
    let (_, a) = fresh();
    let (_, b) = fresh();
    assert_ne!(a.epoch, b.epoch);
}

/// T4: each read-back maps to exactly the UI of the task's §2.
#[test]
fn general_view_per_status() {
    let (s, _) = fresh();
    assert_eq!(
        s.view().general,
        GeneralView {
            checked: false,
            enabled: false,
            note: None,
            open_login_items: false,
            error: None,
        },
        "reading"
    );
    let rows: [(Result<S, UnknownStatus>, GeneralView); 5] = [
        (
            Ok(S::Enabled),
            GeneralView {
                checked: true,
                enabled: true,
                note: None,
                open_login_items: false,
                error: None,
            },
        ),
        (
            Ok(S::NotRegistered),
            GeneralView {
                checked: false,
                enabled: true,
                note: None,
                open_login_items: false,
                error: None,
            },
        ),
        (
            Ok(S::RequiresApproval),
            GeneralView {
                checked: true,
                enabled: true,
                note: Some("Needs approval in System Settings > Login Items"),
                open_login_items: true,
                error: None,
            },
        ),
        (
            Ok(S::NotFound),
            GeneralView {
                checked: false,
                enabled: true,
                note: None,
                open_login_items: false,
                error: None,
            },
        ),
        (
            Err(UnknownStatus(7)),
            GeneralView {
                checked: false,
                enabled: false,
                note: None,
                open_login_items: false,
                error: Some("Open at login status not recognised (code 7)".to_owned()),
            },
        ),
    ];
    for (status, want) in rows {
        let (s, _) = read_as(status);
        assert_eq!(s.view().general, want, "{status:?}");
    }
}

/// T5: checking registers; the checkbox then shows the read-back, not the click (a read-back
/// still off also shows the not-applied error, task 021.01).
#[test]
fn check_registers_and_shows_read_back() {
    for (read_back, checked, error) in [
        (
            S::NotRegistered,
            false,
            Some("macOS did not register OpenConnect UI (status: not registered)"),
        ),
        (S::Enabled, true, None),
    ] {
        let (mut s, epoch) = known(S::NotRegistered);
        let req = one(
            s.update(SettingsMsg::SetOpenAtLogin(true)),
            epoch,
            J::Register,
        );
        assert!(s.view().general.checked, "in flight: the click's intent");
        assert!(s.update(done(req, Ok(()), Ok(read_back))).is_empty());
        let v = s.view().general;
        assert_eq!(v.checked, checked, "{read_back:?}");
        assert_eq!(v.error.as_deref(), error);
    }
}

/// T6: unchecking unregisters; the read-back wins.
#[test]
fn uncheck_unregisters_and_shows_read_back() {
    for (read_back, checked) in [(S::Enabled, true), (S::NotRegistered, false)] {
        let (mut s, epoch) = known(S::Enabled);
        let req = one(
            s.update(SettingsMsg::SetOpenAtLogin(false)),
            epoch,
            J::Unregister,
        );
        assert!(!s.view().general.checked);
        assert!(s.update(done(req, Ok(()), Ok(read_back))).is_empty());
        assert_eq!(s.view().general.checked, checked, "{read_back:?}");
    }
    // Requires approval counts as on: unchecking unregisters.
    let (mut s, epoch) = known(S::RequiresApproval);
    one(
        s.update(SettingsMsg::SetOpenAtLogin(false)),
        epoch,
        J::Unregister,
    );
}

/// A click equal to the shown status sends nothing.
#[test]
fn same_value_sends_nothing() {
    for (status, on) in [
        (S::Enabled, true),
        (S::NotRegistered, false),
        (S::RequiresApproval, true),
    ] {
        let (mut s, _) = known(status);
        assert!(
            s.update(SettingsMsg::SetOpenAtLogin(on)).is_empty(),
            "{status:?}"
        );
    }
}

/// T7: a failed call shows inline and the checkbox reverts to the read-back; the next good call
/// clears the error.
#[test]
fn register_error_inline_and_reverts() {
    let rows = [
        (
            LoginItemError::LaunchDeniedByUser,
            "Open at login was not changed: denied in System Settings > Login Items",
        ),
        (
            LoginItemError::InvalidSignature,
            "Open at login was not changed: the app's code signature is not valid",
        ),
        (
            LoginItemError::Other(5),
            "Open at login was not changed (error 5)",
        ),
        (
            LoginItemError::AlreadyRegistered,
            "Open at login was not changed (error 12)",
        ),
        (
            LoginItemError::JobNotFound,
            "Open at login was not changed (error 6)",
        ),
    ];
    for (e, text) in rows {
        let (mut s, epoch) = known(S::NotRegistered);
        let req = one(
            s.update(SettingsMsg::SetOpenAtLogin(true)),
            epoch,
            J::Register,
        );
        assert!(s.update(done(req, Err(e), Ok(S::NotRegistered))).is_empty());
        let v = s.view().general;
        assert!(!v.checked, "reverted");
        assert!(v.enabled);
        assert_eq!(v.error.as_deref(), Some(text), "{e:?}");
        // The next call clears it at once; its success keeps it clear.
        let req = one(
            s.update(SettingsMsg::SetOpenAtLogin(true)),
            epoch,
            J::Register,
        );
        assert_eq!(s.view().general.error, None);
        s.update(done(req, Ok(()), Ok(S::Enabled)));
        assert_eq!(s.view().general.error, None);
        assert!(s.view().general.checked);
    }
}

/// T8: `Open Login Items…` acts only while approval is pending.
#[test]
fn open_login_items_only_when_approval_pending() {
    let (mut s, epoch) = known(S::RequiresApproval);
    one(
        s.update(SettingsMsg::OpenLoginItems),
        epoch,
        J::OpenLoginItems,
    );
    let (mut s, _) = fresh();
    assert!(s.update(SettingsMsg::OpenLoginItems).is_empty(), "reading");
    for status in [
        Ok(S::Enabled),
        Ok(S::NotRegistered),
        Ok(S::NotFound),
        Err(UnknownStatus(4)),
    ] {
        let (mut s, _) = read_as(status);
        assert!(
            s.update(SettingsMsg::OpenLoginItems).is_empty(),
            "{status:?}"
        );
        assert!(!s.view().general.open_login_items);
    }
}

/// T9 (task 021.01): the first read, an unknown status, and a not-on status outside
/// /Applications refuse a toggle.
#[test]
fn outside_applications_or_unknown_disables_toggle() {
    let (mut s, _) = fresh();
    for on in [true, false] {
        assert!(
            s.update(SettingsMsg::SetOpenAtLogin(on)).is_empty(),
            "reading"
        );
    }
    for (status, location) in [
        (Ok(S::NotFound), L::Elsewhere),
        (Ok(S::NotFound), L::NotBundled),
        (Ok(S::NotRegistered), L::Elsewhere),
        (Ok(S::NotRegistered), L::NotBundled),
        (Err(UnknownStatus(-1)), L::Applications),
    ] {
        let (mut s, _) = read_at(status, location);
        let before = s.view().general;
        assert!(!before.enabled);
        for on in [true, false] {
            assert!(
                s.update(SettingsMsg::SetOpenAtLogin(on)).is_empty(),
                "{status:?}"
            );
        }
        assert_eq!(s.view().general, before);
    }
}

/// T10: a click while a call runs is queued (the last click wins) and sent after the result
/// when it differs from the read-back; an error drops it.
#[test]
fn double_toggle_coalesces() {
    // On, then off while the register runs.
    let (mut s, epoch) = known(S::NotRegistered);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(!s.view().general.checked, "shows the last click");
    let unreg = one(
        s.update(done(reg, Ok(()), Ok(S::Enabled))),
        epoch,
        J::Unregister,
    );
    assert!(!s.view().general.checked);
    assert!(
        s.update(done(unreg, Ok(()), Ok(S::NotRegistered)))
            .is_empty()
    );
    assert!(!s.view().general.checked);
    assert!(s.view().general.enabled);

    // On, off, on: the last click equals the read-back, so no second call.
    let (mut s, epoch) = known(S::NotRegistered);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(s.update(SettingsMsg::SetOpenAtLogin(true)).is_empty());
    assert!(s.update(done(reg, Ok(()), Ok(S::Enabled))).is_empty());
    assert!(s.view().general.checked);

    // A failed call drops the queued click.
    let (mut s, epoch) = known(S::NotRegistered);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(
        s.update(done(reg, Err(LoginItemError::Other(1)), Ok(S::Enabled)))
            .is_empty()
    );
    assert!(s.view().general.checked, "read-back");

    // A queued click after a not-applied read-back (NotFound) sends nothing.
    let (mut s, epoch) = known(S::NotRegistered);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(s.update(done(reg, Ok(()), Ok(S::NotFound))).is_empty());
    let v = s.view().general;
    assert!(v.enabled);
    assert!(!v.checked);
    assert_eq!(
        v.error.as_deref(),
        Some("macOS did not register OpenConnect UI (status: not found)")
    );
}

/// T11: a result of another window, of another job, or with nothing in flight changes nothing.
#[test]
fn stale_results_ignored() {
    let (mut s, epoch) = known(S::NotRegistered);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    let before = s.view();
    let other = LoginItemRequest {
        epoch: WindowEpoch::next(),
        job: J::Register,
    };
    for msg in [
        done(other, Ok(()), Ok(S::Enabled)),
        done(
            LoginItemRequest {
                epoch,
                job: J::Unregister,
            },
            Ok(()),
            Ok(S::Enabled),
        ),
        done(
            LoginItemRequest {
                epoch,
                job: J::Read,
            },
            Err(LoginItemError::Other(1)),
            Ok(S::NotFound),
        ),
    ] {
        assert!(s.update(msg).is_empty());
        assert_eq!(s.view(), before);
    }
    // Its own result applies once; a duplicate is then ignored.
    assert!(s.update(done(reg, Ok(()), Ok(S::Enabled))).is_empty());
    let after = s.view();
    assert!(after.general.checked);
    assert!(s.update(done(reg, Ok(()), Ok(S::NotRegistered))).is_empty());
    assert_eq!(s.view(), after);
}

/// T12: the login-item messages pass a busy or read-only state; with a prompt open only
/// `LoginItemDone` passes.
#[test]
fn login_item_messages_filter_table() {
    // Busy: a new state waits for `Load`.
    let (mut s, read) = fresh();
    assert!(s.is_busy());
    assert!(
        s.update(done(read, Ok(()), Ok(S::RequiresApproval)))
            .is_empty()
    );
    assert!(
        s.view().general.open_login_items,
        "LoginItemDone passes busy"
    );
    assert_eq!(
        jobs(s.update(SettingsMsg::OpenLoginItems)),
        vec![J::OpenLoginItems]
    );
    assert_eq!(
        jobs(s.update(SettingsMsg::SetOpenAtLogin(false))),
        vec![J::Unregister]
    );

    // Read-only.
    let (mut s, read) = fresh();
    s.update(SettingsMsg::Worker(JobResult {
        list: Vec::new(),
        read_only: Some(ReadOnlyCause::Unavailable),
        outcome: Outcome::Loaded,
    }));
    assert!(
        s.update(done(read, Ok(()), Ok(S::RequiresApproval)))
            .is_empty()
    );
    assert!(s.view().banner.is_some(), "read-only");
    assert_eq!(
        jobs(s.update(SettingsMsg::OpenLoginItems)),
        vec![J::OpenLoginItems]
    );
    let unreg = reqs(s.update(SettingsMsg::SetOpenAtLogin(false)));
    assert_eq!(unreg.len(), 1);

    // A prompt open: the dirty editor's close prompt.
    let p = Profile::new(
        ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap(),
        crate::profile::ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "alice".into(),
            ..ProfileInput::default()
        })
        .unwrap(),
    );
    let (mut s, read) = fresh();
    s.update(SettingsMsg::Worker(JobResult {
        list: vec![p.clone()],
        read_only: None,
        outcome: Outcome::Loaded,
    }));
    s.update(SettingsMsg::Worker(JobResult {
        list: vec![p.clone()],
        read_only: None,
        outcome: Outcome::Status {
            totp: crate::settings_model::TotpStatus::NotStored,
            id: p.id(),
            status: PasswordStatus::NotStored,
        },
    }));
    s.update(SettingsMsg::SetRemember(true));
    assert!(s.update(SettingsMsg::CloseRequested).is_empty());
    assert!(s.prompt().is_some());
    assert!(
        s.update(done(read, Ok(()), Ok(S::RequiresApproval)))
            .is_empty()
    );
    assert!(
        s.view().general.open_login_items,
        "LoginItemDone passes a prompt"
    );
    assert!(s.update(SettingsMsg::OpenLoginItems).is_empty());
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(s.view().general.checked);
}

/// Task 021.01 repro (AC1 cause): the installed app in /Applications reads `notFound` before its
/// first registration; the toggle is enabled and checking it registers.
#[test]
fn not_found_in_applications_registers() {
    let (mut s, epoch) = known(S::NotFound);
    let view = s.view();
    assert!(view.general.enabled);
    assert_eq!(view.general.note, None);
    assert_eq!(
        jobs(s.update(SettingsMsg::SetOpenAtLogin(true))),
        [J::Register]
    );
    let reg = LoginItemRequest {
        epoch,
        job: J::Register,
    };
    assert!(s.update(done(reg, Ok(()), Ok(S::Enabled))).is_empty());
    assert!(s.view().general.checked);
}

/// Task 021.01 AC2: the view over every (status, location) pair (the plan's View table).
#[test]
fn status_location_view_table() {
    const APPROVAL: Option<&str> = Some("Needs approval in System Settings > Login Items");
    const MOVE: Option<&str> = Some("Move OpenConnect UI to Applications to open it at login");
    const DEV: Option<&str> = Some("Available in the installed app only");
    type Row = (S, L, bool, bool, Option<&'static str>, bool);
    let rows: [Row; 12] = [
        (S::Enabled, L::Applications, true, true, None, false),
        (S::Enabled, L::Elsewhere, true, true, MOVE, false),
        (S::Enabled, L::NotBundled, true, true, DEV, false),
        (S::NotRegistered, L::Applications, false, true, None, false),
        (S::NotRegistered, L::Elsewhere, false, false, MOVE, false),
        (S::NotRegistered, L::NotBundled, false, false, DEV, false),
        (S::NotFound, L::Applications, false, true, None, false),
        (S::NotFound, L::Elsewhere, false, false, MOVE, false),
        (S::NotFound, L::NotBundled, false, false, DEV, false),
        (
            S::RequiresApproval,
            L::Applications,
            true,
            true,
            APPROVAL,
            true,
        ),
        (
            S::RequiresApproval,
            L::Elsewhere,
            true,
            true,
            APPROVAL,
            true,
        ),
        (
            S::RequiresApproval,
            L::NotBundled,
            true,
            true,
            APPROVAL,
            true,
        ),
    ];
    for (status, location, checked, enabled, note, open_login_items) in rows {
        let (s, _) = read_at(Ok(status), location);
        assert_eq!(
            s.view().general,
            GeneralView {
                checked,
                enabled,
                note,
                open_login_items,
                error: None,
            },
            "{status:?} {location:?}"
        );
    }
}

/// Task 021.01 AC2 and the turn-on rule's default: a click sends `Register` only for
/// (`NotRegistered` | `NotFound`, `Applications`), `Unregister` only for `Enabled` |
/// `RequiresApproval`; every other pair sends nothing.
#[test]
fn set_rule_table() {
    for status in [
        S::Enabled,
        S::NotRegistered,
        S::NotFound,
        S::RequiresApproval,
    ] {
        for location in [L::Applications, L::Elsewhere, L::NotBundled] {
            for on in [true, false] {
                let want: Vec<LoginItemJob> = match (status, location, on) {
                    (S::NotRegistered | S::NotFound, L::Applications, true) => vec![J::Register],
                    (S::Enabled | S::RequiresApproval, _, false) => vec![J::Unregister],
                    _ => vec![],
                };
                let (mut s, _) = read_at(Ok(status), location);
                assert_eq!(
                    jobs(s.update(SettingsMsg::SetOpenAtLogin(on))),
                    want,
                    "{status:?} {location:?} {on}"
                );
            }
        }
    }
}

/// Task 021.01 AC3: `Open Login Items…` sends its request while approval is pending, in every
/// location.
#[test]
fn approval_button_in_every_location() {
    for location in [L::Applications, L::Elsewhere, L::NotBundled] {
        let (mut s, epoch) = read_at(Ok(S::RequiresApproval), location);
        one(
            s.update(SettingsMsg::OpenLoginItems),
            epoch,
            J::OpenLoginItems,
        );
    }
}

/// Task 021.01 AC4: a register error from `NotFound` shows in the row; the switch shows the live
/// status and stays enabled.
#[test]
fn register_error_from_not_found() {
    for (e, text) in [
        (
            LoginItemError::Other(5),
            "Open at login was not changed (error 5)",
        ),
        (
            LoginItemError::InvalidSignature,
            "Open at login was not changed: the app's code signature is not valid",
        ),
    ] {
        let (mut s, epoch) = known(S::NotFound);
        let req = one(
            s.update(SettingsMsg::SetOpenAtLogin(true)),
            epoch,
            J::Register,
        );
        assert!(s.update(done(req, Err(e), Ok(S::NotFound))).is_empty());
        let v = s.view().general;
        assert_eq!(v.error.as_deref(), Some(text), "{e:?}");
        assert!(!v.checked);
        assert!(v.enabled);
    }
}

/// Task 021.01 AC4: an unregister error shows in the row; the switch shows the live status.
#[test]
fn unregister_error_keeps_live_status() {
    let (mut s, epoch) = known(S::Enabled);
    let req = one(
        s.update(SettingsMsg::SetOpenAtLogin(false)),
        epoch,
        J::Unregister,
    );
    assert!(
        s.update(done(
            req,
            Err(LoginItemError::LaunchDeniedByUser),
            Ok(S::Enabled)
        ))
        .is_empty()
    );
    let v = s.view().general;
    assert!(v.checked);
    assert_eq!(
        v.error.as_deref(),
        Some("Open at login was not changed: denied in System Settings > Login Items")
    );
}

/// Task 021.01 §8.2: a rapid double toggle from `NotFound`: one call in flight, the final live
/// status wins.
#[test]
fn double_toggle_from_not_found() {
    let (mut s, epoch) = known(S::NotFound);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(s.update(SettingsMsg::SetOpenAtLogin(true)).is_empty());
    assert!(s.update(done(reg, Ok(()), Ok(S::Enabled))).is_empty());
    assert!(s.view().general.checked);

    let (mut s, epoch) = known(S::NotFound);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    let unreg = one(
        s.update(done(reg, Ok(()), Ok(S::Enabled))),
        epoch,
        J::Unregister,
    );
    assert!(
        s.update(done(unreg, Ok(()), Ok(S::NotRegistered)))
            .is_empty()
    );
    let v = s.view().general;
    assert!(!v.checked);
    assert_eq!(v.error, None);
}

/// The F1 rows: (start, click, call result after `run`'s mapping, read-back, error).
type MismatchRow = (
    S,
    bool,
    Result<(), LoginItemError>,
    Result<S, UnknownStatus>,
    Option<String>,
);

fn mismatch_rows() -> [MismatchRow; 12] {
    use LoginItemError as E;
    const REG_FOUND: &str = "macOS did not register OpenConnect UI (status: not found)";
    const REG_NOT: &str = "macOS did not register OpenConnect UI (status: not registered)";
    const UNREG_ON: &str = "macOS did not remove OpenConnect UI from Login Items (status: enabled)";
    const UNREG_APPR: &str =
        "macOS did not remove OpenConnect UI from Login Items (status: needs approval)";
    [
        (
            S::NotFound,
            true,
            Ok(()),
            Ok(S::NotFound),
            Some(REG_FOUND.into()),
        ),
        (
            S::NotRegistered,
            true,
            Ok(()),
            Ok(S::NotRegistered),
            Some(REG_NOT.into()),
        ),
        (
            S::Enabled,
            false,
            Ok(()),
            Ok(S::Enabled),
            Some(UNREG_ON.into()),
        ),
        (
            S::RequiresApproval,
            false,
            Ok(()),
            Ok(S::RequiresApproval),
            Some(UNREG_APPR.into()),
        ),
        // `run` maps `AlreadyRegistered` / `JobNotFound` to `Ok`: the same rule applies.
        (
            S::NotRegistered,
            true,
            Ok(()),
            Ok(S::NotFound),
            Some(REG_FOUND.into()),
        ),
        (
            S::RequiresApproval,
            false,
            Ok(()),
            Ok(S::Enabled),
            Some(UNREG_ON.into()),
        ),
        // Applied: no error.
        (S::NotFound, true, Ok(()), Ok(S::Enabled), None),
        (S::NotFound, true, Ok(()), Ok(S::RequiresApproval), None),
        (S::Enabled, false, Ok(()), Ok(S::NotRegistered), None),
        (S::Enabled, false, Ok(()), Ok(S::NotFound), None),
        (
            S::NotFound,
            true,
            Ok(()),
            Err(UnknownStatus(9)),
            Some("Open at login status not recognised (code 9)".into()),
        ),
        // A call error keeps its own text.
        (
            S::NotFound,
            true,
            Err(E::Other(4)),
            Ok(S::NotFound),
            Some("Open at login was not changed (error 4)".into()),
        ),
    ]
}

/// Task 021.01 F1: a call that returns `Ok` but leaves the status unchanged shows the
/// not-applied error and drops the queued click; an applied call shows none.
#[test]
fn register_ok_but_not_registered_shows_error() {
    let rows = mismatch_rows();
    for (start, on, call, back, error) in rows {
        let (mut s, epoch) = known(start);
        let job = if on { J::Register } else { J::Unregister };
        let req = one(s.update(SettingsMsg::SetOpenAtLogin(on)), epoch, job);
        // A queued opposite click.
        assert!(s.update(SettingsMsg::SetOpenAtLogin(!on)).is_empty());
        let fx = s.update(done(req, call, back));
        let v = s.view().general;
        assert_eq!(v.error, error, "{start:?} {on} {back:?}");
        if error.is_some() {
            assert!(
                fx.is_empty(),
                "the queued click is dropped: {start:?} {back:?}"
            );
            if let Ok(b) = back {
                assert_eq!(v.checked, b.is_on(), "live status: {start:?} {back:?}");
            }
        } else {
            // Applied: the queued opposite click follows as the next call.
            assert_eq!(fx.len(), 1, "{start:?} {back:?}");
        }
    }
    // A Read never shows the not-applied error.
    for status in [
        S::Enabled,
        S::NotRegistered,
        S::NotFound,
        S::RequiresApproval,
    ] {
        let (s, _) = known(status);
        assert_eq!(s.view().general.error, None, "{status:?}");
    }
}

/// Task 021.01 F1: the not-applied error clears on the next re-read that is not a mismatch.
#[test]
fn mismatch_cleared_by_next_read() {
    let (mut s, epoch) = known(S::NotFound);
    let req = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    s.update(done(req, Ok(()), Ok(S::NotFound)));
    assert!(s.view().general.error.is_some());
    let read = one(s.update(SettingsMsg::Shown), epoch, J::Read);
    assert!(s.update(done(read, Ok(()), Ok(S::Enabled))).is_empty());
    let v = s.view().general;
    assert_eq!(v.error, None);
    assert!(v.checked);
}

/// Task 021.01 F1: the not-applied texts, job × status (closed table), with no path.
#[test]
fn not_applied_text_table() {
    let labels = [
        (S::Enabled, "enabled"),
        (S::NotRegistered, "not registered"),
        (S::RequiresApproval, "needs approval"),
        (S::NotFound, "not found"),
    ];
    for (status, label) in labels {
        let rows = [
            (
                J::Register,
                format!("macOS did not register OpenConnect UI (status: {label})"),
            ),
            (
                J::Unregister,
                format!("macOS did not remove OpenConnect UI from Login Items (status: {label})"),
            ),
            (
                J::Read,
                format!("Open at login status did not change (status: {label})"),
            ),
            (
                J::OpenLoginItems,
                format!("Open at login status did not change (status: {label})"),
            ),
        ];
        for (job, want) in rows {
            let got = text::login_item_not_applied_text(job, status);
            assert_eq!(got, want);
            assert!(!got.contains('/'), "{got}");
        }
    }
}

/// Task 021.01 AC5: `Shown` re-reads; an item removed in System Settings shows off.
#[test]
fn shown_rereads_status() {
    let (mut s, epoch) = known(S::Enabled);
    assert!(s.view().general.checked);
    let read = one(s.update(SettingsMsg::Shown), epoch, J::Read);
    assert!(
        s.update(done(read, Ok(()), Ok(S::NotRegistered)))
            .is_empty()
    );
    assert!(!s.view().general.checked);
    // An unknown status read back on a re-show keeps the unknown-status error.
    let read = one(s.update(SettingsMsg::Shown), epoch, J::Read);
    s.update(done(read, Ok(()), Err(UnknownStatus(8))));
    let v = s.view().general;
    assert!(!v.enabled);
    assert_eq!(
        v.error.as_deref(),
        Some("Open at login status not recognised (code 8)")
    );
}

/// Task 021.01 AC5: `Shown` sends nothing while a call is in flight; `Tab(General)` re-reads,
/// other tabs don't.
#[test]
fn shown_while_in_flight_sends_nothing() {
    let (mut s, _) = fresh();
    assert!(s.update(SettingsMsg::Shown).is_empty(), "reading");
    let (mut s, epoch) = known(S::NotRegistered);
    one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(
        s.update(SettingsMsg::Shown).is_empty(),
        "register in flight"
    );
    assert!(s.update(SettingsMsg::Tab(SettingsTab::General)).is_empty());

    let (mut s, epoch) = known(S::Enabled);
    for tab in [SettingsTab::Profiles, SettingsTab::Trusted] {
        assert!(s.update(SettingsMsg::Tab(tab)).is_empty(), "{tab:?}");
    }
    let read = one(
        s.update(SettingsMsg::Tab(SettingsTab::General)),
        epoch,
        J::Read,
    );
    assert_eq!(read.job, J::Read);
    // A second re-show while that read runs sends nothing.
    assert!(s.update(SettingsMsg::Shown).is_empty());
}

/// Task 021.01 §8.1: outside /Applications the row says to move the app; a dev run says
/// installed only.
#[test]
fn outside_applications_says_move() {
    let (mut s, _) = read_at(Ok(S::NotFound), L::Elsewhere);
    let v = s.view().general;
    assert_eq!(
        v.note,
        Some("Move OpenConnect UI to Applications to open it at login")
    );
    assert!(!v.enabled);
    assert!(s.update(SettingsMsg::SetOpenAtLogin(true)).is_empty());
    let (s, _) = read_at(Ok(S::NotFound), L::NotBundled);
    assert_eq!(
        s.view().general.note,
        Some("Available in the installed app only")
    );
}

/// The message that starts a re-read in [`click_during_reread_table`] (closed list).
#[derive(Clone, Copy)]
enum Trigger {
    Shown,
    TabGeneral,
}

/// One row of [`click_during_reread_table`]: the first read (status, location), the message that
/// starts the re-read, the clicks made while it runs, the switch's `checked` after them, the
/// re-read's answer and the job its result sends.
type RereadClickRow = (
    LoginItemStatus,
    AppLocation,
    Trigger,
    &'static [bool],
    bool,
    Result<LoginItemStatus, UnknownStatus>,
    Option<LoginItemJob>,
);

const SH: Trigger = Trigger::Shown;
const TG: Trigger = Trigger::TabGeneral;

#[rustfmt::skip]
const REREAD_CLICK_ROWS: [RereadClickRow; 18] = [
    // Review r1 F1: every (status, trigger) pair with the switch enabled keeps the click.
    (S::Enabled, L::Applications, SH, &[false], false, Ok(S::Enabled), Some(J::Unregister)),
    (S::Enabled, L::Applications, TG, &[false], false, Ok(S::Enabled), Some(J::Unregister)),
    (S::NotFound, L::Applications, SH, &[true], true, Ok(S::NotFound), Some(J::Register)),
    (S::NotFound, L::Applications, TG, &[true], true, Ok(S::NotFound), Some(J::Register)),
    (S::NotRegistered, L::Applications, SH, &[true], true, Ok(S::NotRegistered), Some(J::Register)),
    (S::NotRegistered, L::Applications, TG, &[true], true, Ok(S::NotRegistered), Some(J::Register)),
    (S::RequiresApproval, L::Applications, SH, &[false], false, Ok(S::RequiresApproval), Some(J::Unregister)),
    (S::RequiresApproval, L::Applications, TG, &[false], false, Ok(S::RequiresApproval), Some(J::Unregister)),
    // Turn-off is allowed in any location.
    (S::Enabled, L::Elsewhere, SH, &[false], false, Ok(S::Enabled), Some(J::Unregister)),
    (S::Enabled, L::NotBundled, TG, &[false], false, Ok(S::Enabled), Some(J::Unregister)),
    // The read-back decides: the click already holds, so nothing is sent.
    (S::Enabled, L::Applications, SH, &[false], false, Ok(S::NotRegistered), None),
    (S::NotFound, L::Applications, TG, &[true], true, Ok(S::Enabled), None),
    // Approval pending also reads as on: the click holds, nothing is sent.
    (S::NotRegistered, L::Applications, SH, &[true], true, Ok(S::RequiresApproval), None),
    // The last click wins.
    (S::Enabled, L::Applications, SH, &[false, true], true, Ok(S::Enabled), None),
    (S::NotFound, L::Applications, TG, &[true, false, true], true, Ok(S::NotFound), Some(J::Register)),
    // An unknown read-back drops the click.
    (S::Enabled, L::Applications, SH, &[false], false, Err(UnknownStatus(8)), None),
    // A disabled switch keeps no click, even if the re-read would allow it.
    (S::NotFound, L::Elsewhere, SH, &[true], false, Ok(S::NotFound), None),
    (S::NotRegistered, L::NotBundled, TG, &[true], false, Ok(S::NotRegistered), None),
];

/// Task 021.01 review r1 F1: a click on the enabled switch while a `Shown` / `Tab(General)`
/// re-read runs is kept and sent when the read answers; a disabled switch keeps none.
#[test]
fn click_during_reread_table() {
    for (i, (status, location, trigger, clicks, checked_while_reading, read_back, then)) in
        REREAD_CLICK_ROWS.into_iter().enumerate()
    {
        let (mut s, epoch) = read_at(Ok(status), location);
        let msg = match trigger {
            Trigger::Shown => SettingsMsg::Shown,
            Trigger::TabGeneral => SettingsMsg::Tab(SettingsTab::General),
        };
        let read = one(s.update(msg), epoch, J::Read);
        let enabled = s.view().general.enabled;
        for &on in clicks {
            assert!(
                s.update(SettingsMsg::SetOpenAtLogin(on)).is_empty(),
                "row {i}: a click while reading sends nothing yet"
            );
        }
        let v = s.view().general;
        assert_eq!(v.checked, checked_while_reading, "row {i}: checked");
        assert_eq!(v.enabled, enabled, "row {i}: enabled unchanged");
        // The read-back location is the first read's, except a disabled row, which reads back
        // /Applications to show the dropped click is not revived.
        let back = if enabled { location } else { L::Applications };
        let got = jobs(s.update(done_at(read, Ok(()), read_back, back)));
        assert_eq!(got, then.into_iter().collect::<Vec<_>>(), "row {i}: then");
    }
}

/// Review r1 F1, the reviewer's probe: Enabled, `Shown`, click off, read answers Enabled →
/// `[Unregister]`; its result is applied as a normal unregister.
#[test]
fn click_during_reread_not_lost() {
    let (mut s, epoch) = known(S::Enabled);
    let read = one(s.update(SettingsMsg::Shown), epoch, J::Read);
    assert!(s.view().general.enabled);
    let a = reqs(s.update(SettingsMsg::SetOpenAtLogin(false)));
    assert_eq!(a, Vec::new());
    assert!(!s.view().general.checked, "shows the click");
    let unreg = one(
        s.update(done(read, Ok(()), Ok(S::Enabled))),
        epoch,
        J::Unregister,
    );
    assert!(
        !s.view().general.checked,
        "shows the click while unregistering"
    );
    assert!(
        s.update(done(unreg, Ok(()), Ok(S::NotRegistered)))
            .is_empty()
    );
    let v = s.view().general;
    assert!(!v.checked);
    assert!(v.enabled);
    assert_eq!(v.error, None);
}

/// Review r1 F1: a stale result (another window's epoch) during the re-read keeps the queued
/// click; the window's own read result sends it.
#[test]
fn click_during_reread_survives_stale_result() {
    let (mut s, epoch) = known(S::NotFound);
    let read = one(s.update(SettingsMsg::Shown), epoch, J::Read);
    assert!(s.update(SettingsMsg::SetOpenAtLogin(true)).is_empty());
    let (_, other) = fresh();
    assert!(s.update(done(other, Ok(()), Ok(S::NotFound))).is_empty());
    assert!(s.view().general.checked, "click still shown");
    one(
        s.update(done(read, Ok(()), Ok(S::NotFound))),
        epoch,
        J::Register,
    );
}
