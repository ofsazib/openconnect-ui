//! The Settings window's History section (task 027; a tab until task 042): its state, messages,
//! requests and view.
//!
//! The window's sidebar has four sections, `Profiles`, `Trusted`, `History`, `General`
//! ([`SettingsTab`], task 042). Selecting `History` (from any section) sends a `Load` request
//! unless a request is in flight; `Clear History` opens the confirm (`Clear all <n> sessions?
//! This can't be undone.`, or [`CONFIRM_UNREADABLE`] after a failed read), whose
//! `Clear History` sends a `Clear` request. A result is applied only when it carries this
//! window's [`WindowEpoch`] and the job in flight; any other result changes nothing.
//!
//! Rows are newest first (`history::newest_first`); the Profile column is the saved Profile's
//! current name, or `deleted Profile` when no saved Profile has the id. Notes (closed):
//! [`UNREADABLE`] for a failed read or clear or no data directory. A loaded history with no
//! record (also after a clear) has the empty row [`NO_CONNECTIONS`] instead. `Clear History` is enabled with no request in flight and a loaded
//! history with at least one row, or after a failed read (a clear replaces the file).

use crate::history::text::{duration_text, end_text, start_text};
use crate::history::{HistoryError, SessionRecord, newest_first};
use crate::login_item::WindowEpoch;
use crate::profile::Profile;
use crate::traffic::format_bytes;

use super::text::NO_CONNECTIONS;

/// The note of a history that could not be read (or cleared).
pub const UNREADABLE: &str = "History could not be read";
/// The confirm's question when the history could not be read (its size is unknown).
pub const CONFIRM_UNREADABLE: &str = "Clear all sessions? This can't be undone.";
/// The Profile column of a record whose Profile no longer exists.
pub const DELETED_PROFILE: &str = "deleted Profile";

/// The sidebar's sections (closed list; task 042 added `Trusted` and `General`; the name is
/// kept from task 027's tab bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    /// The Profile list, the editor and the import sheet.
    #[default]
    Profiles,
    /// The Trusted networks.
    Trusted,
    /// The connection history.
    History,
    /// Open at login, Connect on launch, the shortcut and the Command-line tool row.
    General,
}

/// A History tab job (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryJob {
    /// Read the file.
    Load,
    /// Replace the file with an empty history.
    Clear,
}

/// A job and the window that sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryRequest {
    /// The window.
    pub epoch: WindowEpoch,
    /// The job.
    pub job: HistoryJob,
}

/// How a job ended (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryOutcome {
    /// The records in file order, each with its zone offset in seconds, and the lines skipped.
    Loaded {
        /// The records and offsets.
        records: Vec<(SessionRecord, i32)>,
        /// The lines skipped.
        skipped: u32,
    },
    /// The file now holds no record.
    Cleared,
    /// The file could not be read or written.
    Failed(HistoryError),
    /// The Agent has no data directory.
    Unavailable,
}

/// A job's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryResult {
    /// The window that sent it.
    pub epoch: WindowEpoch,
    /// The job.
    pub job: HistoryJob,
    /// How it ended.
    pub outcome: HistoryOutcome,
}

/// A message of the History tab (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryMsg {
    /// `Clear History`.
    ClearClicked,
    /// The confirm's `Clear History`.
    ConfirmClear,
    /// The confirm's `Cancel` (also Return and Escape).
    CancelClear,
    /// A job's result.
    Done(HistoryResult),
}

/// One table row, as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    /// The Profile's name or [`DELETED_PROFILE`].
    pub profile: String,
    /// The local start time.
    pub start: String,
    /// The duration.
    pub duration: String,
    /// Bytes received.
    pub bytes_in: String,
    /// Bytes sent.
    pub bytes_out: String,
    /// How it ended.
    pub end: String,
}

/// What the History tab draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryView {
    /// The tab shown.
    pub tab: SettingsTab,
    /// The rows, newest first.
    pub rows: Vec<HistoryRow>,
    /// The note under the button.
    pub note: Option<&'static str>,
    /// The table's empty row ([`NO_CONNECTIONS`]): set only for a loaded history with no
    /// record (task 045.03).
    pub empty_row: Option<&'static str>,
    /// `Clear History`.
    pub clear_enabled: bool,
    /// The confirm's question while it is open.
    pub confirm: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Load {
    NotLoaded,
    Loading,
    Loaded(Vec<(SessionRecord, i32)>),
    Failed,
    Unavailable,
}

/// The History tab's state.
#[derive(Debug)]
pub struct HistoryTab {
    epoch: WindowEpoch,
    tab: SettingsTab,
    load: Load,
    confirm: bool,
    in_flight: Option<HistoryJob>,
}

impl HistoryTab {
    /// A new window's tab state (`Profiles` shown, nothing loaded).
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: WindowEpoch::next(),
            tab: SettingsTab::Profiles,
            load: Load::NotLoaded,
            confirm: false,
            in_flight: None,
        }
    }

    /// Whether the confirm is open.
    #[must_use]
    pub const fn confirm_open(&self) -> bool {
        self.confirm
    }

    /// A tab was selected.
    pub fn on_tab(&mut self, tab: SettingsTab) -> Option<HistoryRequest> {
        self.tab = tab;
        if tab == SettingsTab::History && self.in_flight.is_none() {
            if self.load == Load::NotLoaded {
                self.load = Load::Loading;
            }
            return Some(self.request(HistoryJob::Load));
        }
        None
    }

    /// A History message.
    pub fn update(&mut self, msg: HistoryMsg) -> Option<HistoryRequest> {
        match msg {
            HistoryMsg::ClearClicked => {
                if self.tab == SettingsTab::History && self.clear_enabled() {
                    self.confirm = true;
                }
                None
            }
            HistoryMsg::CancelClear => {
                self.confirm = false;
                None
            }
            HistoryMsg::ConfirmClear => {
                if !std::mem::take(&mut self.confirm) || !self.clear_enabled() {
                    return None;
                }
                Some(self.request(HistoryJob::Clear))
            }
            HistoryMsg::Done(r) => {
                if r.epoch != self.epoch || self.in_flight != Some(r.job) {
                    return None;
                }
                self.in_flight = None;
                self.load = match (r.job, r.outcome) {
                    (HistoryJob::Load, HistoryOutcome::Loaded { records, .. }) => {
                        Load::Loaded(records)
                    }
                    (HistoryJob::Clear, HistoryOutcome::Cleared) => Load::Loaded(Vec::new()),
                    (_, HistoryOutcome::Unavailable) => Load::Unavailable,
                    (_, HistoryOutcome::Failed(_))
                    | (HistoryJob::Load, HistoryOutcome::Cleared)
                    | (HistoryJob::Clear, HistoryOutcome::Loaded { .. }) => Load::Failed,
                };
                None
            }
        }
    }

    fn request(&mut self, job: HistoryJob) -> HistoryRequest {
        self.in_flight = Some(job);
        HistoryRequest {
            epoch: self.epoch,
            job,
        }
    }

    fn clear_enabled(&self) -> bool {
        self.in_flight.is_none()
            && match &self.load {
                Load::Loaded(records) => !records.is_empty(),
                Load::Failed => true,
                Load::NotLoaded | Load::Loading | Load::Unavailable => false,
            }
    }

    /// The tab's view, with Profile names from `profiles`.
    #[must_use]
    pub fn view(&self, profiles: &[Profile]) -> HistoryView {
        let records: &[(SessionRecord, i32)] = match &self.load {
            Load::Loaded(r) => r,
            _ => &[],
        };
        let plain: Vec<SessionRecord> = records.iter().map(|(r, _)| *r).collect();
        let rows = newest_first(&plain)
            .into_iter()
            .map(|i| row(records[i].0, records[i].1, profiles))
            .collect();
        let note = match &self.load {
            Load::Failed | Load::Unavailable => Some(UNREADABLE),
            Load::NotLoaded | Load::Loading | Load::Loaded(_) => None,
        };
        let empty_row =
            matches!(&self.load, Load::Loaded(r) if r.is_empty()).then_some(NO_CONNECTIONS);
        HistoryView {
            tab: self.tab,
            rows,
            note,
            empty_row,
            clear_enabled: self.clear_enabled(),
            confirm: self.confirm.then(|| match self.load {
                Load::Loaded(_) => format!(
                    "Clear all {} sessions? This can't be undone.",
                    records.len()
                ),
                _ => CONFIRM_UNREADABLE.to_owned(),
            }),
        }
    }
}

impl Default for HistoryTab {
    fn default() -> Self {
        Self::new()
    }
}

fn row(r: SessionRecord, offset: i32, profiles: &[Profile]) -> HistoryRow {
    let profile = profiles
        .iter()
        .find(|p| p.id() == r.profile_id)
        .map_or_else(
            || DELETED_PROFILE.to_owned(),
            |p| p.fields().name().as_str().to_owned(),
        );
    HistoryRow {
        profile,
        start: start_text(r.started_at, offset),
        duration: duration_text(r.ended_at.saturating_sub(r.started_at)),
        bytes_in: format_bytes(r.bytes_in),
        bytes_out: format_bytes(r.bytes_out),
        end: end_text(r.end),
    }
}
