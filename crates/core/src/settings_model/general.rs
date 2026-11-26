//! The Settings window's General section (task 021): the `Open at login` checkbox over the
//! app's login item.
//!
//! [`LoginItemModel`] sends a register or unregister call only for a known, toggleable status
//! (`Enabled`, `NotRegistered`, `RequiresApproval`) with nothing in flight; a click while a call
//! runs is kept as one queued intent (the last click wins) and sent when that call's result
//! comes, if it differs from the status read back. It applies only results that carry its own
//! [`WindowEpoch`] and its in-flight job; every other result is ignored. After each result the
//! checkbox shows the status macOS reported, not the click.

use crate::login_item::{
    LoginItemError, LoginItemJob, LoginItemRequest, LoginItemResult, LoginItemStatus,
    UnknownStatus, WindowEpoch,
};

use super::text;

/// What the window knows of the status (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// The first read has not answered yet.
    Reading,
    /// macOS reported this status.
    Known(LoginItemStatus),
    /// macOS reported a value outside the known four.
    Unknown(UnknownStatus),
}

impl Read {
    /// The status, when it is one a click may change: `Enabled`, `NotRegistered`,
    /// `RequiresApproval`. `None` for every other state.
    const fn toggleable(self) -> Option<LoginItemStatus> {
        match self {
            Self::Known(
                s @ (LoginItemStatus::Enabled
                | LoginItemStatus::NotRegistered
                | LoginItemStatus::RequiresApproval),
            ) => Some(s),
            Self::Known(LoginItemStatus::NotFound) | Self::Reading | Self::Unknown(_) => None,
        }
    }
}

/// What the General section draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneralView {
    /// The checkbox is checked.
    pub checked: bool,
    /// The checkbox can be clicked.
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
    error: Option<LoginItemError>,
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

    /// The call that moves `status` to `on`, or `None` when it is already there.
    fn call_for(&mut self, status: LoginItemStatus, on: bool) -> Option<LoginItemRequest> {
        if on == status.is_on() {
            return None;
        }
        let job = if on {
            LoginItemJob::Register
        } else {
            LoginItemJob::Unregister
        };
        self.error = None;
        self.in_flight = Some(job);
        Some(self.request(job))
    }

    /// The checkbox was set to `on`: the call to send, if any (see the module docs).
    pub fn on_set(&mut self, on: bool) -> Option<LoginItemRequest> {
        let status = self.read.toggleable()?;
        match self.in_flight {
            None => self.call_for(status, on),
            Some(LoginItemJob::Register | LoginItemJob::Unregister) => {
                self.wanted = Some(on);
                None
            }
            Some(LoginItemJob::Read | LoginItemJob::OpenLoginItems) => None,
        }
    }

    /// `Open Login Items…`: a request only while approval is pending.
    #[must_use]
    pub fn on_open_login_items(&self) -> Option<LoginItemRequest> {
        match self.read {
            Read::Known(LoginItemStatus::RequiresApproval) => {
                Some(self.request(LoginItemJob::OpenLoginItems))
            }
            Read::Known(
                LoginItemStatus::Enabled
                | LoginItemStatus::NotRegistered
                | LoginItemStatus::NotFound,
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
            Ok(s) => Read::Known(s),
            Err(u) => Read::Unknown(u),
        };
        if let Err(e) = r.call {
            self.error = Some(e);
            self.wanted = None;
            return None;
        }
        self.error = None;
        let wanted = self.wanted.take()?;
        let status = self.read.toggleable()?;
        self.call_for(status, wanted)
    }

    /// What the section draws (the plan's status → view table).
    #[must_use]
    pub fn view(&self) -> GeneralView {
        let error = self.error.map(text::login_item_error_text);
        let base = match self.read {
            Read::Reading => GeneralView {
                checked: false,
                enabled: false,
                note: None,
                open_login_items: false,
                error: None,
            },
            Read::Known(s) => GeneralView {
                checked: s.is_on(),
                enabled: s != LoginItemStatus::NotFound,
                note: match s {
                    LoginItemStatus::RequiresApproval => Some(text::NEEDS_APPROVAL),
                    LoginItemStatus::NotFound => Some(text::INSTALLED_ONLY),
                    LoginItemStatus::Enabled | LoginItemStatus::NotRegistered => None,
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
            Some(LoginItemJob::Read | LoginItemJob::OpenLoginItems) | None => base,
        }
    }
}
