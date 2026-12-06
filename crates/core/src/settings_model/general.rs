//! The Settings window's General section (task 021): the `Open at login` toggle over the
//! app's login item.
//!
//! [`LoginItemModel`] sends a register call only for (`NotRegistered` or `NotFound`) in
//! [`AppLocation::Applications`], an unregister call only for `Enabled` or `RequiresApproval`, each
//! with nothing in flight. A click while a register or unregister runs, or while a re-read runs
//! with the switch enabled, is kept as one queued intent (the last click wins) and sent when that
//! call's result comes, if the same rule allows it for the status read back; while it waits the
//! switch shows the click. `on_show` re-reads the status when nothing is in flight. It applies only results that
//! carry its own [`WindowEpoch`] and its in-flight job; every other result is ignored. After each
//! result the toggle shows the status macOS reported, not the click; a register whose read-back is
//! `NotRegistered` / `NotFound`, or an unregister whose read-back is `Enabled` /
//! `RequiresApproval`, also shows the not-applied error.

use crate::login_item::{
    AppLocation, LoginItemError, LoginItemJob, LoginItemRequest, LoginItemResult, LoginItemStatus,
    UnknownStatus, WindowEpoch,
};

use super::text;

/// What the window knows of the status (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// The first read has not answered yet.
    Reading,
    /// macOS reported this status, with the app at this location.
    Known(LoginItemStatus, AppLocation),
    /// macOS reported a value outside the known four.
    Unknown(UnknownStatus),
}

/// The call a click to `on` sends from `status` at `location`: `Register` only for
/// (`NotRegistered` | `NotFound`, `Applications`), `Unregister` only for `Enabled` |
/// `RequiresApproval`; every other pair `None`.
const fn job_for(status: LoginItemStatus, location: AppLocation, on: bool) -> Option<LoginItemJob> {
    match (status, location, on) {
        (
            LoginItemStatus::NotRegistered | LoginItemStatus::NotFound,
            AppLocation::Applications,
            true,
        ) => Some(LoginItemJob::Register),
        (LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval, _, false) => {
            Some(LoginItemJob::Unregister)
        }
        (
            LoginItemStatus::NotRegistered | LoginItemStatus::NotFound,
            AppLocation::Elsewhere | AppLocation::NotBundled,
            true,
        )
        | (LoginItemStatus::NotRegistered | LoginItemStatus::NotFound, _, false)
        | (LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval, _, true) => None,
    }
}

/// Whether a successful `job` left the status unchanged: a register read back as
/// `NotRegistered` / `NotFound`, an unregister read back as `Enabled` / `RequiresApproval`.
const fn not_applied(job: LoginItemJob, status: LoginItemStatus) -> bool {
    match (job, status) {
        (LoginItemJob::Register, LoginItemStatus::NotRegistered | LoginItemStatus::NotFound)
        | (
            LoginItemJob::Unregister,
            LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval,
        ) => true,
        (LoginItemJob::Register, LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval)
        | (LoginItemJob::Unregister, LoginItemStatus::NotRegistered | LoginItemStatus::NotFound)
        | (LoginItemJob::Read | LoginItemJob::OpenLoginItems, _) => false,
    }
}

/// The row's error (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowError {
    /// The register / unregister call failed.
    Call(LoginItemError),
    /// The call succeeded but macOS still reports this status.
    NotApplied {
        job: LoginItemJob,
        status: LoginItemStatus,
    },
}

/// What the General section draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneralView {
    /// The toggle is checked.
    pub checked: bool,
    /// The toggle can be clicked.
    pub enabled: bool,
    /// The note under it.
    pub note: Option<&'static str>,
    /// `Open Login Items…` is shown.
    pub open_login_items: bool,
    /// The inline error.
    pub error: Option<String>,
}

/// The General section's state. See the module docs.
#[derive(Debug)]
pub struct LoginItemModel {
    epoch: WindowEpoch,
    read: Read,
    in_flight: Option<LoginItemJob>,
    wanted: Option<bool>,
    error: Option<RowError>,
}

impl LoginItemModel {
    /// A model for a new window and its first request (`Read`).
    #[must_use]
    pub fn new() -> (Self, LoginItemRequest) {
        let epoch = WindowEpoch::next();
        (
            Self {
                epoch,
                read: Read::Reading,
                in_flight: Some(LoginItemJob::Read),
                wanted: None,
                error: None,
            },
            LoginItemRequest {
                epoch,
                job: LoginItemJob::Read,
            },
        )
    }

    const fn request(&self, job: LoginItemJob) -> LoginItemRequest {
        LoginItemRequest {
            epoch: self.epoch,
            job,
        }
    }

    /// The call a click to `on` sends from the known status ([`job_for`]), or `None`.
    fn call_for(&mut self, on: bool) -> Option<LoginItemRequest> {
        let Read::Known(status, location) = self.read else {
            return None;
        };
        let job = job_for(status, location, on)?;
        self.error = None;
        self.in_flight = Some(job);
        Some(self.request(job))
    }

    /// The toggle was set to `on`: the call to send, if any (see the module docs).
    pub fn on_set(&mut self, on: bool) -> Option<LoginItemRequest> {
        if !matches!(self.read, Read::Known(..)) {
            return None;
        }
        match self.in_flight {
            None => self.call_for(on),
            Some(LoginItemJob::Register | LoginItemJob::Unregister) => {
                self.wanted = Some(on);
                None
            }
            Some(LoginItemJob::Read) if self.toggleable() => {
                self.wanted = Some(on);
                None
            }
            Some(LoginItemJob::Read | LoginItemJob::OpenLoginItems) => None,
        }
    }

    /// Whether the known status lets the switch be clicked (the view's `enabled` with nothing in
    /// flight); `false` while `Reading` or `Unknown`.
    const fn toggleable(&self) -> bool {
        match self.read {
            Read::Known(s, location) => job_for(s, location, !s.is_on()).is_some(),
            Read::Reading | Read::Unknown(_) => false,
        }
    }

    /// The window was shown again: a `Read` request when nothing is in flight (an in-flight
    /// call's result carries a fresh status); `None` otherwise.
    pub fn on_show(&mut self) -> Option<LoginItemRequest> {
        if self.in_flight.is_some() {
            return None;
        }
        self.in_flight = Some(LoginItemJob::Read);
        Some(self.request(LoginItemJob::Read))
    }

    /// `Open Login Items…`: a request only while approval is pending.
    #[must_use]
    pub fn on_open_login_items(&self) -> Option<LoginItemRequest> {
        match self.read {
            Read::Known(LoginItemStatus::RequiresApproval, _) => {
                Some(self.request(LoginItemJob::OpenLoginItems))
            }
            Read::Known(
                LoginItemStatus::Enabled
                | LoginItemStatus::NotRegistered
                | LoginItemStatus::NotFound,
                _,
            )
            | Read::Reading
            | Read::Unknown(_) => None,
        }
    }

    /// A job's result: applied only when it carries this window's epoch and its in-flight job;
    /// returns the queued intent's call, if one follows.
    pub fn on_result(&mut self, r: LoginItemResult) -> Option<LoginItemRequest> {
        if r.epoch != self.epoch || Some(r.job) != self.in_flight {
            return None;
        }
        self.in_flight = None;
        self.read = match r.status {
            Ok(s) => Read::Known(s, r.location),
            Err(u) => Read::Unknown(u),
        };
        let error = match (r.call, r.status) {
            (Err(e), _) => Some(RowError::Call(e)),
            (Ok(()), Ok(status)) if not_applied(r.job, status) => {
                Some(RowError::NotApplied { job: r.job, status })
            }
            (Ok(()), _) => None,
        };
        if error.is_some() {
            self.error = error;
            self.wanted = None;
            return None;
        }
        self.error = None;
        let wanted = self.wanted.take()?;
        self.call_for(wanted)
    }

    /// What the section draws (the plan's status → view table).
    #[must_use]
    pub fn view(&self) -> GeneralView {
        let error = self.error.map(|e| match e {
            RowError::Call(e) => text::login_item_error_text(e),
            RowError::NotApplied { job, status } => text::login_item_not_applied_text(job, status),
        });
        let base = match self.read {
            Read::Reading => GeneralView {
                checked: false,
                enabled: false,
                note: None,
                open_login_items: false,
                error: None,
            },
            Read::Known(s, location) => GeneralView {
                checked: s.is_on(),
                enabled: self.toggleable(),
                note: match (s, location) {
                    (LoginItemStatus::RequiresApproval, _) => Some(text::NEEDS_APPROVAL),
                    (_, AppLocation::Elsewhere) => Some(text::MOVE_TO_APPLICATIONS),
                    (_, AppLocation::NotBundled) => Some(text::INSTALLED_ONLY),
                    (
                        LoginItemStatus::Enabled
                        | LoginItemStatus::NotRegistered
                        | LoginItemStatus::NotFound,
                        AppLocation::Applications,
                    ) => None,
                },
                open_login_items: s == LoginItemStatus::RequiresApproval,
                error,
            },
            Read::Unknown(u) => GeneralView {
                checked: false,
                enabled: false,
                note: None,
                open_login_items: false,
                error: Some(text::unknown_status_text(u)),
            },
        };
        match self.in_flight {
            Some(job @ (LoginItemJob::Register | LoginItemJob::Unregister)) => GeneralView {
                checked: self.wanted.unwrap_or(job == LoginItemJob::Register),
                enabled: true,
                error: None,
                ..base
            },
            Some(LoginItemJob::Read) => GeneralView {
                checked: self.wanted.unwrap_or(base.checked),
                ..base
            },
            Some(LoginItemJob::OpenLoginItems) | None => base,
        }
    }
}
