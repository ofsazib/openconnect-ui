//! The Settings window's Trusted networks section (task 023).
//!
//! [`TrustedSection`] holds the last [`AppSnapshot`] (the list and `disconnect_on_trusted`),
//! the Location authorization the Agent last reported, the typed name, the selection, its own
//! app job in flight and the inline error. Section table (closed; first matching row):
//!
//! | state | controls |
//! | --- | --- |
//! | no snapshot yet, `settings.toml` read-only, or a job of its own in flight | every control disabled |
//! | Location `Denied` / `Restricted` / `Unknown` | the note and `Open Privacy Settings…`; rows greyed; the field, `Add`, `Add current network` and `Remove` disabled; the toggle enabled |
//! | otherwise | all enabled; the field and `Add` disabled at 50 rows (tooltip); `Remove` only with a selection |
//!
//! `RequestLocation` is made only by `Add` to an empty list and by `AddCurrent`, each while the
//! authorization is `NotDetermined` or not yet known; `ReadCurrentSsid` only by `AddCurrent`;
//! `OpenPrivacySettings` only by the note's button. A name refused by `Ssid::parse` or by the
//! list (duplicate, 51st) is a field error and makes no job.

use crate::trust::{LocationAuth, MAX_TRUSTED, Ssid, SsidError, TrustedList, row_text};

use super::launch::{AppJob, AppJobError, AppSeq, AppSnapshot};
use super::{SettingsEffect, text};

/// A message of the section (closed list). `Debug` prints no typed text.
#[derive(Clone, PartialEq, Eq)]
pub enum TrustedMsg {
    /// The name field's text changed.
    Edit(String),
    /// `Add`.
    Add,
    /// `Add current network`.
    AddCurrent,
    /// A row was clicked (0-based).
    Select(usize),
    /// `Remove`.
    Remove,
    /// The toggle was set.
    SetDisconnect(bool),
    /// `Open Privacy Settings…`.
    OpenPrivacy,
}

impl std::fmt::Debug for TrustedMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Edit(_) => f.write_str("Edit(<redacted>)"),
            Self::Add => f.write_str("Add"),
            Self::AddCurrent => f.write_str("AddCurrent"),
            Self::Select(i) => write!(f, "Select({i})"),
            Self::Remove => f.write_str("Remove"),
            Self::SetDisconnect(on) => write!(f, "SetDisconnect({on})"),
            Self::OpenPrivacy => f.write_str("OpenPrivacy"),
        }
    }
}

/// Why `Add current network` found no name (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrentSsidError {
    /// Location is not authorized.
    NotAuthorized,
    /// No Wi-Fi name (Wi-Fi off, Ethernet only, a name `Ssid::parse` refuses).
    NoSsid,
    /// The read failed or timed out.
    Failed,
}

/// The answer to `ReadCurrentSsid`.
pub type CurrentSsid = Result<Ssid, CurrentSsidError>;

/// What the section draws. `Debug` prints counts and flags, no name.
#[derive(Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent enabled / checked flags of the section table"
)]
pub struct TrustedView {
    /// The names, in order.
    pub rows: Vec<String>,
    /// The selected row.
    pub selected: Option<usize>,
    /// Rows can be clicked (else greyed).
    pub rows_enabled: bool,
    /// The name field's text.
    pub input: String,
    /// The name field and `Add` can be used.
    pub add: bool,
    /// The tooltip of a disabled `Add` at 50 rows.
    pub add_tooltip: Option<&'static str>,
    /// `Add current network`.
    pub add_current: bool,
    /// `Remove`.
    pub remove: bool,
    /// The toggle is checked.
    pub checked: bool,
    /// The toggle can be clicked.
    pub checkbox: bool,
    /// The Location note (with `Open Privacy Settings…`).
    pub note: Option<&'static str>,
    /// The inline error.
    pub error: Option<String>,
}

impl std::fmt::Debug for TrustedView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrustedView")
            .field("rows", &self.rows.len())
            .field("selected", &self.selected)
            .field("add", &self.add)
            .field("note", &self.note.is_some())
            .finish_non_exhaustive()
    }
}

/// The section's state (see the module docs). `Debug` prints no name.
#[derive(Clone, Default)]
pub struct TrustedSection {
    snapshot: Option<AppSnapshot>,
    auth: Option<LocationAuth>,
    input: String,
    selected: Option<usize>,
    in_flight: Option<AppSeq>,
    error: Option<String>,
}

impl std::fmt::Debug for TrustedSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrustedSection")
            .field("snapshot", &self.snapshot)
            .field("auth", &self.auth)
            .field("selected", &self.selected)
            .field("in_flight", &self.in_flight)
            .finish_non_exhaustive()
    }
}

const fn job_error_text(e: AppJobError) -> Option<&'static str> {
    match e {
        AppJobError::Duplicate => Some(SsidError::Duplicate.text()),
        AppJobError::ListFull => Some(SsidError::TooMany.text()),
        AppJobError::ReadOnly
        | AppJobError::UnknownProfile
        | AppJobError::NoDefault
        | AppJobError::Io(_) => None,
    }
}

impl TrustedSection {
    fn list(&self) -> TrustedList {
        self.snapshot
            .as_ref()
            .map_or_else(TrustedList::default, |s| s.settings.trusted().clone())
    }

    fn locked(&self) -> bool {
        self.in_flight.is_some() || self.snapshot.as_ref().is_none_or(|s| s.read_only.is_some())
    }

    fn greyed(&self) -> bool {
        self.auth.is_some_and(LocationAuth::needs_note)
    }

    fn open(&self) -> bool {
        !self.locked() && !self.greyed()
    }

    const fn may_ask(&self) -> bool {
        matches!(self.auth, None | Some(LocationAuth::NotDetermined))
    }

    fn start(&mut self, job: impl FnOnce(AppSeq) -> AppJob) -> SettingsEffect {
        let seq = AppSeq::next();
        self.in_flight = Some(seq);
        self.error = None;
        SettingsEffect::App(job(seq))
    }

    /// `ssid` checked against the list: the job, or the field error.
    fn add(&mut self, ssid: Ssid) -> Vec<SettingsEffect> {
        match self.list().with(ssid.clone()) {
            Err(e) => {
                self.error = Some(e.text().to_owned());
                Vec::new()
            }
            Ok(_) => vec![self.start(|seq| AppJob::AddTrusted { seq, ssid })],
        }
    }

    /// A message (see the module docs).
    pub fn update(&mut self, msg: TrustedMsg) -> Vec<SettingsEffect> {
        let list = self.list();
        match msg {
            TrustedMsg::Edit(text) => {
                if self.open() && list.len() < MAX_TRUSTED {
                    self.input = text;
                    self.error = None;
                }
                Vec::new()
            }
            TrustedMsg::Add => {
                if !self.open() || list.len() >= MAX_TRUSTED {
                    return Vec::new();
                }
                let ssid = match Ssid::parse(&self.input) {
                    Ok(s) => s,
                    Err(e) => {
                        self.error = Some(e.text().to_owned());
                        return Vec::new();
                    }
                };
                let ask = list.is_empty() && self.may_ask();
                let mut fx = self.add(ssid);
                if !fx.is_empty() {
                    self.input.clear();
                    if ask {
                        fx.insert(0, SettingsEffect::RequestLocation);
                    }
                }
                fx
            }
            TrustedMsg::AddCurrent => {
                if !self.open() {
                    return Vec::new();
                }
                self.error = None;
                let mut fx = Vec::new();
                if self.may_ask() {
                    fx.push(SettingsEffect::RequestLocation);
                }
                fx.push(SettingsEffect::ReadCurrentSsid);
                fx
            }
            TrustedMsg::Select(i) => {
                if self.open() && i < list.len() {
                    self.selected = Some(i);
                }
                Vec::new()
            }
            TrustedMsg::Remove => {
                let Some(ssid) = self
                    .selected
                    .filter(|_| self.open())
                    .and_then(|i| list.iter().nth(i).cloned())
                else {
                    return Vec::new();
                };
                self.selected = None;
                vec![self.start(|seq| AppJob::RemoveTrusted { seq, ssid })]
            }
            TrustedMsg::SetDisconnect(on) => {
                let current = self
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| s.settings.disconnect_on_trusted());
                if self.locked() || current == on {
                    return Vec::new();
                }
                vec![self.start(|seq| AppJob::SetDisconnectOnTrusted { seq, on })]
            }
            TrustedMsg::OpenPrivacy => {
                if self.greyed() {
                    vec![SettingsEffect::OpenPrivacySettings]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// The answer to `ReadCurrentSsid`: a job, or the inline error; ignored while the section
    /// is locked or greyed.
    pub fn on_current(&mut self, current: CurrentSsid) -> Vec<SettingsEffect> {
        if !self.open() {
            return Vec::new();
        }
        match current {
            Ok(ssid) => self.add(ssid),
            Err(e) => {
                self.error = Some(
                    match e {
                        CurrentSsidError::NotAuthorized => text::ALLOW_LOCATION,
                        CurrentSsidError::NoSsid | CurrentSsidError::Failed => text::NOT_ON_WIFI,
                    }
                    .to_owned(),
                );
                Vec::new()
            }
        }
    }

    /// The Location authorization the Agent reported.
    pub const fn on_location(&mut self, auth: LocationAuth) {
        self.auth = Some(auth);
    }

    /// A snapshot from the worker: it ends this section's job when it answers it.
    pub fn on_snapshot(&mut self, snapshot: AppSnapshot) {
        if snapshot.answered.is_some() && snapshot.answered == self.in_flight {
            self.in_flight = None;
            if let Some(text) = snapshot.error.and_then(job_error_text) {
                self.error = Some(text.to_owned());
            }
        }
        let len = snapshot.settings.trusted().len();
        if self.selected.is_some_and(|i| i >= len) {
            self.selected = None;
        }
        self.snapshot = Some(snapshot);
    }

    /// What the section draws.
    #[must_use]
    pub fn view(&self) -> TrustedView {
        let list = self.list();
        let open = self.open();
        let full = list.len() >= MAX_TRUSTED;
        TrustedView {
            rows: list.iter().map(row_text).collect(),
            selected: self.selected,
            rows_enabled: open,
            input: self.input.clone(),
            add: open && !full,
            add_tooltip: (open && full).then_some(SsidError::TooMany.text()),
            add_current: open,
            remove: open && self.selected.is_some(),
            checked: self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.settings.disconnect_on_trusted()),
            checkbox: !self.locked(),
            note: self.greyed().then_some(text::LOCATION_NOTE),
            error: self.error.clone(),
        }
    }
}
