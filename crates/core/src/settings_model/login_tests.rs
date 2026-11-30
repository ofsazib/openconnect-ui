//! Task 021 T4–T13: the General section (Open at login) of the Settings view model, driven
//! message by message.

use super::*;
use crate::login_item::{
    LoginItemError, LoginItemJob, LoginItemRequest, LoginItemResult, LoginItemStatus,
    UnknownStatus, WindowEpoch,
};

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

fn done(
    req: LoginItemRequest,
    call: Result<(), LoginItemError>,
    status: Result<LoginItemStatus, UnknownStatus>,
) -> SettingsMsg {
    SettingsMsg::LoginItemDone(LoginItemResult {
        epoch: req.epoch,
        job: req.job,
        call,
        status,
    })
}

/// A window whose first read answered `status`, and its epoch.
fn read_as(status: Result<LoginItemStatus, UnknownStatus>) -> (SettingsState, WindowEpoch) {
    let (mut s, read) = fresh();
    assert!(s.update(done(read, Ok(()), status)).is_empty());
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
                enabled: false,
                note: Some("Available in the installed app only"),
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

/// T5: checking registers; the checkbox then shows the read-back, not the click.
#[test]
fn check_registers_and_shows_read_back() {
    for (read_back, checked) in [(S::NotRegistered, false), (S::Enabled, true)] {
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
        assert_eq!(v.error, None);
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

/// T9: `NotFound`, an unknown status and the first read refuse a toggle.
#[test]
fn not_found_disables_toggle() {
    let (mut s, _) = fresh();
    for on in [true, false] {
        assert!(
            s.update(SettingsMsg::SetOpenAtLogin(on)).is_empty(),
            "reading"
        );
    }
    for status in [Ok(S::NotFound), Err(UnknownStatus(-1))] {
        let (mut s, _) = read_as(status);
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

    // A queued click after a read-back of NotFound sends nothing.
    let (mut s, epoch) = known(S::NotRegistered);
    let reg = one(
        s.update(SettingsMsg::SetOpenAtLogin(true)),
        epoch,
        J::Register,
    );
    assert!(s.update(SettingsMsg::SetOpenAtLogin(false)).is_empty());
    assert!(s.update(done(reg, Ok(()), Ok(S::NotFound))).is_empty());
    assert!(!s.view().general.enabled);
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
