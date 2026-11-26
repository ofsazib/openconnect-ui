//! The Settings window's import sheet (task 033): its state ([`ImportSheet`]), messages
//! ([`ImportMsg`]) and what it draws ([`ImportView`]).
//!
//! A read (`Choose AnyConnect file…` → the chosen path, `Find AnyConnect profiles`, or the paste
//! box's `Read`) is a [`super::Job::ReadImport`] run on the worker; its result replaces the
//! preview only when it is the latest read of the open sheet (its `seq`, a number no earlier
//! read in this process got, so a result of a cancelled sheet or of a closed window never
//! matches a later sheet's read). `Import` sends exactly the checked
//! candidates ([`super::Job::Import`]); nothing is written before it, and `Cancel` sends nothing.
//! The pasted text lives in a [`PasswordBuffer`] (zeroized on each edit and drop); `Read` moves
//! it into the job and clears the box.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::import::{ImportError, ImportReport, ImportSource, PastedText, import_names};
use crate::profile::{MAX_PROFILES, Profile, ProfileInput, ServerUrl, Username};

use super::form::{FormField, Secret, Text};
use super::password_buffer::PasswordBuffer;
use super::text;

/// A message of the sheet (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportMsg {
    /// `Choose AnyConnect file…`.
    ChooseFile,
    /// The file picker closed with this file (`None`: cancelled).
    FileChosen(Option<PathBuf>),
    /// `Find AnyConnect profiles`.
    Find,
    /// The paste box's `Read`.
    Read,
    /// A preview row's checkbox changed.
    Toggle(usize, bool),
    /// `Import`.
    Import,
    /// `Cancel`.
    Cancel,
}

/// The sheet's read state (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetStatus {
    /// Nothing read yet.
    Idle,
    /// A read is running.
    Reading,
    /// The last read was refused as a whole.
    Refused(ImportError),
    /// The last read's report is shown.
    Read,
}

/// What the sheet asks of the Settings state (closed list).
#[derive(Debug)]
pub(super) enum SheetOut {
    /// Nothing.
    Nothing,
    /// Run a read.
    Read { seq: u64, source: ImportSource },
    /// Run the import of these inputs.
    Import(Vec<ProfileInput>),
    /// Show the file picker.
    ChooseFile,
    /// Close the sheet.
    Close,
}

/// One preview row.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportRow {
    /// The row's index (for [`ImportMsg::Toggle`]).
    pub index: usize,
    /// The name it gets (clash-renamed); the checkbox's label.
    pub name: String,
    /// The server.
    pub server: String,
    /// The protocol.
    pub protocol: String,
    /// The username, `""` when the source gave none.
    pub username: String,
    /// The auth group, `""` when none.
    pub auth_group: String,
    /// Checked.
    pub checked: bool,
    /// The checkbox can change.
    pub enabled: bool,
}

/// One `Not imported` row.
#[derive(Clone, PartialEq, Eq)]
pub struct NotImportedRow {
    /// What.
    pub item: String,
    /// Why.
    pub reason: String,
}

/// What the sheet draws.
#[derive(Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per control the task names"
)]
pub struct ImportView {
    /// The read buttons and the paste box can be used.
    pub controls: bool,
    /// A read is running.
    pub reading: bool,
    /// The status line (`Reading…`, a refusal, `No AnyConnect profiles found`).
    pub status: Option<String>,
    /// The preview rows.
    pub rows: Vec<ImportRow>,
    /// The `Not imported` rows.
    pub not_imported: Vec<NotImportedRow>,
    /// The cap note.
    pub note: Option<String>,
    /// Shown while a checked candidate needs the shared username.
    pub username_needed: Option<String>,
    /// The shared username's inline error.
    pub username_error: Option<&'static str>,
    /// `Import` is enabled.
    pub import: bool,
    /// `Cancel` is enabled.
    pub cancel: bool,
    /// The error of a refused `Import`.
    pub error: Option<String>,
}

impl fmt::Debug for ImportView {
    /// Counts and flags only; names, servers and usernames are left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportView")
            .field("rows", &self.rows.len())
            .field("not_imported", &self.not_imported.len())
            .field("reading", &self.reading)
            .field("import", &self.import)
            .finish_non_exhaustive()
    }
}

/// The sheet's buffers as the renderer gets them: editable only while the sheet's controls are.
#[derive(Debug)]
pub struct ImportEdit<'a> {
    /// The paste box.
    pub paste: Secret<'a>,
    /// `Username for Profiles without one`.
    pub username: Text<'a>,
}

/// The sheet's state. See the module docs.
pub struct ImportSheet {
    report: Option<ImportReport>,
    checked: Vec<bool>,
    status: SheetStatus,
    paste: PasswordBuffer,
    username: String,
    seq: u64,
    error: Option<String>,
}

impl fmt::Debug for ImportSheet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportSheet")
            .field("status", &self.status)
            .field("candidates", &self.checked.len())
            .field("seq", &self.seq)
            .finish_non_exhaustive()
    }
}

/// The next read number; 0 is never handed out (a new sheet's "no read yet").
static NEXT_READ: AtomicU64 = AtomicU64::new(1);

/// A read number no earlier call returned in this process.
fn next_read() -> u64 {
    NEXT_READ.fetch_add(1, Ordering::Relaxed)
}

fn room(profiles: &[Profile]) -> usize {
    MAX_PROFILES.saturating_sub(profiles.len())
}

impl ImportSheet {
    pub(super) fn new() -> Self {
        Self {
            report: None,
            checked: Vec::new(),
            status: SheetStatus::Idle,
            paste: PasswordBuffer::new(),
            username: String::new(),
            seq: 0,
            error: None,
        }
    }

    /// The read state.
    #[must_use]
    pub const fn status(&self) -> SheetStatus {
        self.status
    }

    fn read(&mut self, source: ImportSource) -> SheetOut {
        self.seq = next_read();
        self.status = SheetStatus::Reading;
        self.error = None;
        SheetOut::Read {
            seq: self.seq,
            source,
        }
    }

    fn checked_count(&self) -> usize {
        self.checked.iter().filter(|c| **c).count()
    }

    fn shared_username(&self) -> Option<Username> {
        Username::try_from(self.username.as_str()).ok()
    }

    /// The checked candidates' inputs (a missing username filled from the shared one).
    fn inputs(&self) -> Vec<ProfileInput> {
        let Some(report) = &self.report else {
            return Vec::new();
        };
        report
            .candidates()
            .iter()
            .zip(&self.checked)
            .filter(|(_, on)| **on)
            .map(|(c, _)| {
                let mut input = c.input().clone();
                if !c.has_username() {
                    input.username.clone_from(&self.username);
                }
                input
            })
            .collect()
    }

    fn needs_username(&self) -> usize {
        self.report.as_ref().map_or(0, |r| {
            r.candidates()
                .iter()
                .zip(&self.checked)
                .filter(|(c, on)| **on && !c.has_username())
                .count()
        })
    }

    fn import_enabled(&self, profiles: &[Profile], busy: bool) -> bool {
        let n = self.checked_count();
        !busy
            && self.status == SheetStatus::Read
            && n > 0
            && n <= room(profiles)
            && (self.needs_username() == 0 || self.shared_username().is_some())
    }

    /// Applies `msg`; `busy` is the Settings state's job flag (an Import write running).
    pub(super) fn update(&mut self, msg: ImportMsg, profiles: &[Profile], busy: bool) -> SheetOut {
        if busy {
            return SheetOut::Nothing;
        }
        match msg {
            ImportMsg::ChooseFile => SheetOut::ChooseFile,
            ImportMsg::FileChosen(Some(path)) => self.read(ImportSource::File(path)),
            ImportMsg::FileChosen(None) => SheetOut::Nothing,
            ImportMsg::Find => self.read(ImportSource::Cisco),
            ImportMsg::Read => {
                if self.paste.is_empty() {
                    return SheetOut::Nothing;
                }
                let text = PastedText::new(self.paste.as_str());
                self.paste.clear();
                self.read(ImportSource::Text(text))
            }
            ImportMsg::Toggle(i, on) => {
                let fits = !on || self.checked_count() < room(profiles);
                if self.status == SheetStatus::Read
                    && fits
                    && let Some(slot) = self.checked.get_mut(i)
                {
                    *slot = on;
                }
                SheetOut::Nothing
            }
            ImportMsg::Import => {
                if self.import_enabled(profiles, busy) {
                    self.error = None;
                    SheetOut::Import(self.inputs())
                } else {
                    SheetOut::Nothing
                }
            }
            ImportMsg::Cancel => SheetOut::Close,
        }
    }

    /// A read's result: shown only when `seq` is this sheet's latest read.
    pub(super) fn on_read(
        &mut self,
        seq: u64,
        result: Result<ImportReport, ImportError>,
        profiles: &[Profile],
    ) {
        if seq != self.seq || self.status != SheetStatus::Reading {
            return;
        }
        match result {
            Ok(report) => {
                let fit = room(profiles);
                self.checked = (0..report.candidates().len()).map(|i| i < fit).collect();
                self.report = Some(report);
                self.status = SheetStatus::Read;
            }
            Err(e) => {
                self.report = None;
                self.checked.clear();
                self.status = SheetStatus::Refused(e);
            }
        }
    }

    /// A refused `Import`: the sheet stays with its rows.
    pub(super) fn on_refused(&mut self, error: String) {
        self.error = Some(error);
    }

    /// Clears the pasted text (the window closes or the Agent quits).
    pub(super) fn clear(&mut self) {
        self.paste.clear();
    }

    /// The buffers, editable only while `controls` is on.
    pub(super) fn edit(&mut self, controls: bool) -> ImportEdit<'_> {
        ImportEdit {
            paste: if controls {
                Secret::Edit(&mut self.paste)
            } else {
                Secret::Show(&self.paste)
            },
            username: if controls {
                Text::Edit(&mut self.username)
            } else {
                Text::Show(&self.username)
            },
        }
    }

    /// The preview names: checked rows renamed in order against `profiles`; each unchecked row
    /// as it would be alone.
    fn names(&self, report: &ImportReport, profiles: &[Profile]) -> Vec<String> {
        let all: Vec<&str> = report
            .candidates()
            .iter()
            .map(|c| c.input().name.as_str())
            .collect();
        let checked: Vec<&str> = all
            .iter()
            .zip(&self.checked)
            .filter(|(_, on)| **on)
            .map(|(n, _)| *n)
            .collect();
        let mut renamed = import_names(profiles, &checked).into_iter();
        all.iter()
            .zip(&self.checked)
            .map(|(name, on)| {
                let got = if *on {
                    renamed.next().flatten()
                } else {
                    import_names(profiles, &[name]).pop().flatten()
                };
                got.map_or_else(|| (*name).to_owned(), |n| n.as_str().to_owned())
            })
            .collect()
    }

    /// What the sheet draws.
    pub(super) fn view(&self, profiles: &[Profile], busy: bool) -> ImportView {
        let controls = !busy;
        let fit = room(profiles);
        let count = self.checked_count();
        let (rows, not_imported) = self.report.as_ref().map_or_else(
            || (Vec::new(), Vec::new()),
            |report| {
                let names = self.names(report, profiles);
                let rows = report
                    .candidates()
                    .iter()
                    .enumerate()
                    .map(|(index, c)| {
                        let i = c.input();
                        let checked = self.checked.get(index).copied().unwrap_or(false);
                        ImportRow {
                            index,
                            name: names.get(index).cloned().unwrap_or_default(),
                            server: ServerUrl::try_from(i.server_url.as_str())
                                .map_or_else(|_| i.server_url.clone(), |u| u.as_str().to_owned()),
                            protocol: i.protocol.clone().unwrap_or_else(|| "anyconnect".into()),
                            username: i.username.clone(),
                            auth_group: i.auth_group.clone().unwrap_or_default(),
                            checked,
                            enabled: controls && (checked || count < fit),
                        }
                    })
                    .collect();
                let rows_out = report
                    .not_imported()
                    .iter()
                    .map(|n| NotImportedRow {
                        item: text::import_item_text(&n.item),
                        reason: text::import_why_text(n.why),
                    })
                    .collect();
                (rows, rows_out)
            },
        );
        let status = match self.status {
            SheetStatus::Reading => Some(text::READING.to_owned()),
            SheetStatus::Refused(e) => Some(text::import_error_text(e).to_owned()),
            SheetStatus::Read if rows.is_empty() => Some(text::NOTHING_FOUND.to_owned()),
            SheetStatus::Idle | SheetStatus::Read => None,
        };
        let needs = self.needs_username();
        let username_error = if self.username.is_empty() {
            None
        } else {
            Username::try_from(self.username.as_str())
                .err()
                .map(|e| text::field_text(FormField::Username, e.reason))
        };
        ImportView {
            controls,
            reading: self.status == SheetStatus::Reading,
            status,
            note: (rows.len() > fit).then(|| text::cap_note(fit)),
            username_needed: (needs > 0 && self.shared_username().is_none())
                .then(|| text::username_needed(needs)),
            username_error,
            import: self.import_enabled(profiles, busy),
            cancel: !busy,
            error: self.error.clone(),
            rows,
            not_imported,
        }
    }
}
