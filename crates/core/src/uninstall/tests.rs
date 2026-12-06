//! Task 029.01 UN-*: the confirmation model and the post-quit steps.

use std::sync::Mutex;

use secrecy::SecretString;

use super::*;
use crate::credentials::{MemoryCredentialStore, Password, SessionCookie};
use crate::profile::{ProfileId, Username};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

/// The event log every fake writes to.
#[derive(Default)]
struct Log(Mutex<Vec<&'static str>>);

impl Log {
    fn push(&self, e: &'static str) {
        self.0.lock().unwrap().push(e);
    }
    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

struct Store<'a> {
    log: &'a Log,
    inner: MemoryCredentialStore,
    fail: Option<CredentialError>,
}

impl CredentialStore for Store<'_> {
    fn get(&self, i: ProfileId, u: &Username) -> Result<Password, CredentialError> {
        self.inner.get(i, u)
    }
    fn set(&self, i: ProfileId, u: &Username, p: &Password) -> Result<(), CredentialError> {
        self.inner.set(i, u, p)
    }
    fn delete(&self, i: ProfileId, u: &Username) -> Result<(), CredentialError> {
        self.inner.delete(i, u)
    }
    fn has_password(&self, i: ProfileId, u: &Username) -> Result<bool, CredentialError> {
        self.inner.has_password(i, u)
    }
    fn delete_all_for_profile(&self, i: ProfileId) -> Result<usize, CredentialError> {
        self.inner.delete_all_for_profile(i)
    }
    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        self.log.push("Keychain");
        match self.fail {
            Some(e) => Err(e),
            None => self.inner.delete_all_items(),
        }
    }
    fn get_cookie(&self, i: ProfileId) -> Result<SessionCookie, CredentialError> {
        self.inner.get_cookie(i)
    }
    fn set_cookie(&self, i: ProfileId, c: &SessionCookie) -> Result<(), CredentialError> {
        self.inner.set_cookie(i, c)
    }
    fn delete_cookie(&self, i: ProfileId) -> Result<(), CredentialError> {
        self.inner.delete_cookie(i)
    }
    fn get_totp(&self, i: ProfileId) -> Result<crate::totp::TotpSecret, CredentialError> {
        self.inner.get_totp(i)
    }
    fn set_totp(&self, i: ProfileId, s: &crate::totp::TotpSecret) -> Result<(), CredentialError> {
        self.inner.set_totp(i, s)
    }
    fn delete_totp(&self, i: ProfileId) -> Result<(), CredentialError> {
        self.inner.delete_totp(i)
    }
    fn has_totp(&self, i: ProfileId) -> Result<bool, CredentialError> {
        self.inner.has_totp(i)
    }
}

struct Remover<'a> {
    log: &'a Log,
    dir_fail: Option<RemoveError>,
    trash_fail: Option<TrashError>,
}

impl AppRemover for Remover<'_> {
    fn remove_user_dir(&self, dir: UserDir) -> Result<(), RemoveError> {
        self.log.push(match dir {
            UserDir::AppSupport => "AppSupport",
            UserDir::Logs => "Logs",
        });
        self.dir_fail.map_or(Ok(()), Err)
    }
    fn trash_app(&self) -> Result<(), TrashError> {
        self.log.push("Trash");
        self.trash_fail.map_or(Ok(()), Err)
    }
}

struct Login<'a> {
    log: &'a Log,
    status: isize,
    fail: Option<LoginItemError>,
}

impl LoginItem for Login<'_> {
    fn status(&self) -> isize {
        self.status
    }
    fn register(&self) -> Result<(), LoginItemError> {
        self.log.push("Register");
        Ok(())
    }
    fn unregister(&self) -> Result<(), LoginItemError> {
        self.log.push("LoginItem");
        self.fail.map_or(Ok(()), Err)
    }
    fn open_login_items(&self) {}
    fn location(&self) -> crate::login_item::AppLocation {
        crate::login_item::AppLocation::Applications
    }
}

fn store(log: &Log) -> Store<'_> {
    Store {
        log,
        inner: MemoryCredentialStore::default(),
        fail: None,
    }
}

fn remover(log: &Log) -> Remover<'_> {
    Remover {
        log,
        dir_fail: None,
        trash_fail: None,
    }
}

fn login(log: &Log, status: isize) -> Login<'_> {
    Login {
        log,
        status,
        fail: None,
    }
}

const ENABLED: isize = 1;
const NOT_REGISTERED: isize = 0;

fn ends(r: &FinishReport) -> Vec<String> {
    r.steps.iter().map(|(_, e)| e.text()).collect()
}

#[test]
fn confirm_model_table() {
    let mut m = ConfirmModel::new();
    assert!(!m.remove_data());
    assert_eq!(ConfirmModel::default(), m);
    assert_eq!(m.update(ConfirmMsg::ToggleRemoveData), None);
    assert!(m.remove_data());
    assert_eq!(m.update(ConfirmMsg::ToggleRemoveData), None);
    assert!(!m.remove_data());
    assert_eq!(m.update(ConfirmMsg::Cancel), Some(ConfirmEffect::Close));
    assert_eq!(
        m.update(ConfirmMsg::Confirm),
        Some(ConfirmEffect::Run(UninstallPlan { remove_data: false }))
    );
    m.update(ConfirmMsg::ToggleRemoveData);
    assert_eq!(
        m.update(ConfirmMsg::Confirm),
        Some(ConfirmEffect::Run(UninstallPlan { remove_data: true }))
    );
    assert_eq!(
        m.view(true),
        ConfirmView {
            remove_data: true,
            translocated: true
        }
    );
}

#[test]
fn finish_order_with_and_without_data() {
    let log = Log::default();
    let r = finish(
        UninstallPlan { remove_data: true },
        Some(&store(&log)),
        &remover(&log),
        &login(&log, ENABLED),
    );
    assert_eq!(
        log.take(),
        ["Keychain", "AppSupport", "Logs", "LoginItem", "Trash"]
    );
    assert_eq!(ends(&r), ["done"; 5]);
    let r = finish(
        UninstallPlan { remove_data: false },
        Some(&store(&log)),
        &remover(&log),
        &login(&log, ENABLED),
    );
    assert_eq!(log.take(), ["LoginItem", "Trash"]);
    assert_eq!(ends(&r), ["skipped", "skipped", "skipped", "done", "done"]);
    assert_eq!(
        r.steps.iter().map(|(s, _)| s.name()).collect::<Vec<_>>(),
        ["keychain", "app_support", "logs", "login_item", "trash"]
    );
}

#[test]
fn finish_runs_every_step_after_a_failure() {
    let log = Log::default();
    let mut s = store(&log);
    s.fail = Some(CredentialError::Other(-25_300));
    let mut rm = remover(&log);
    rm.dir_fail = Some(RemoveError::Io);
    rm.trash_fail = Some(TrashError::Os(-1));
    let r = finish(
        UninstallPlan { remove_data: true },
        Some(&s),
        &rm,
        &login(&log, ENABLED),
    );
    assert_eq!(
        log.take(),
        ["Keychain", "AppSupport", "Logs", "LoginItem", "Trash"]
    );
    assert_eq!(
        ends(&r),
        ["failed:os", "failed:io", "failed:io", "done", "failed:os"]
    );
    // No store at all: the keychain step fails, the rest still run.
    let r = finish(
        UninstallPlan { remove_data: true },
        None,
        &remover(&log),
        &login(&log, ENABLED),
    );
    assert_eq!(r.end(Step::Keychain), Some(StepEnd::Failed("unavailable")));
    assert_eq!(log.take(), ["AppSupport", "Logs", "LoginItem", "Trash"]);
}

#[test]
fn finish_unregisters_the_login_item() {
    let log = Log::default();
    // (raw status, unregister error, expected end, unregister called)
    let rows: [(isize, Option<LoginItemError>, StepEnd, bool); 7] = [
        (ENABLED, None, StepEnd::Done, true),
        (2, None, StepEnd::Done, true),
        (NOT_REGISTERED, None, StepEnd::Skipped, false),
        (3, None, StepEnd::Skipped, false),
        (99, None, StepEnd::Done, true),
        (
            ENABLED,
            Some(LoginItemError::JobNotFound),
            StepEnd::Failed("job_not_found"),
            true,
        ),
        (
            ENABLED,
            Some(LoginItemError::Other(7)),
            StepEnd::Failed("other"),
            true,
        ),
    ];
    for (status, fail, want, called) in rows {
        let l = Login {
            log: &log,
            status,
            fail,
        };
        let r = finish(
            UninstallPlan { remove_data: false },
            None,
            &remover(&log),
            &l,
        );
        assert_eq!(r.end(Step::LoginItem), Some(want), "status {status}");
        let want_log: &[&str] = if called {
            &["LoginItem", "Trash"]
        } else {
            &["Trash"]
        };
        assert_eq!(log.take(), want_log, "status {status}");
    }
}

#[test]
fn trash_error_kinds() {
    let log = Log::default();
    for (e, kind) in [
        (TrashError::NotBundled, "not_bundled"),
        (TrashError::Translocated, "translocated"),
        (TrashError::Os(4), "os"),
    ] {
        let mut rm = remover(&log);
        rm.trash_fail = Some(e);
        let r = finish(
            UninstallPlan { remove_data: false },
            None,
            &rm,
            &login(&log, NOT_REGISTERED),
        );
        assert_eq!(r.end(Step::Trash), Some(StepEnd::Failed(kind)));
        assert_eq!(StepEnd::Failed(kind).text(), format!("failed:{kind}"));
    }
}

#[test]
fn memory_store_delete_all_items() {
    let s = MemoryCredentialStore::default();
    let u = Username::try_from("alice").unwrap();
    let pw = || Password::parse(SecretString::from("pw-029-01".to_owned())).unwrap();
    s.set(ProfileId::parse(P1).unwrap(), &u, &pw()).unwrap();
    s.set(ProfileId::parse(P2).unwrap(), &u, &pw()).unwrap();
    s.set_cookie(
        ProfileId::parse(P1).unwrap(),
        &SessionCookie::from_bytes(b"cookie-029-01").unwrap(),
    )
    .unwrap();
    assert_eq!(s.delete_all_items(), Ok(3));
    assert_eq!(s.delete_all_items(), Ok(0));
    assert_eq!(
        s.get(ProfileId::parse(P1).unwrap(), &u).err(),
        Some(CredentialError::NotFound)
    );
}

#[test]
fn texts_are_the_task_doc_strings() {
    assert_eq!(
        text::REMOVE_DATA,
        "Also remove my settings, logs and saved passwords"
    );
    assert_eq!(text::DISCONNECT, "The VPN disconnects first.");
    assert_eq!(
        text::TRANSLOCATED,
        "This copy runs from a temporary location: move OpenConnect UI to the Trash yourself."
    );
    assert_eq!(text::ACTION, "Uninstall OpenConnect UI…");
}
