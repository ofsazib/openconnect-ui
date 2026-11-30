//! The Settings window's `Toggle VPN shortcut` recorder (task 024).
//!
//! [`HotkeySection`] holds the last [`AppSnapshot`], whether it records, the shortcut it last
//! asked the Agent to try, its own app job in flight, the refusal shown and the registration
//! status the Agent reported. One function, [`HotkeySection::allowed`], decides `Record`,
//! `Clear` and `Save` for both the view's flags and the handler:
//!
//! | op | allowed when |
//! | --- | --- |
//! | `Record` | a snapshot came, `settings.toml` is writable, no job of its own in flight |
//! | `Clear` | the same, and a shortcut is stored |
//! | `Save` | the same as `Record` |
//!
//! While recording, a [`HotkeyMsg::Key`] goes through [`crate::hotkey::record`]: an accepted
//! shortcut becomes [`SettingsEffect::TryHotkey`] (the Agent's register-and-unregister probe), a
//! refusal shows its text and recording goes on, Escape ends recording. A
//! [`HotkeyMsg::Tried`] counts only for the last tried shortcut while recording (any other is
//! ignored): `Err` shows `Shortcut unavailable — choose another` and recording goes on; `Ok`
//! saves it (`AppJob::SetHotkey`) when `Save` is allowed, and recording ends either way (a
//! refused save shows the read-only error). `Clear` saves no shortcut.

use crate::hotkey::{
    HotkeyError, HotkeyStatus, RecordInput, Recorded, Refusal, Shortcut, UNAVAILABLE_TEXT, record,
};

use super::launch::{AppJob, AppSeq, AppSnapshot};
use super::{SettingsEffect, text};

/// The recorder's label (also its AccessKit label).
pub const LABEL: &str = "Toggle VPN shortcut";
/// The field's text while recording.
pub const RECORDING_TEXT: &str = "Type shortcut…";
/// The field's text with no shortcut stored.
pub const EMPTY_TEXT: &str = "Click to record";
/// The `Clear` button.
pub const CLEAR: &str = "Clear";
/// The `Clear` button's AccessKit label (the fingerprint row has its own `Clear`).
pub const CLEAR_LABEL: &str = "Clear shortcut";

/// A message of the recorder (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyMsg {
    /// The field was clicked: start recording.
    Record,
    /// A key press while recording.
    Key(RecordInput),
    /// The Agent's probe of a shortcut answered.
    Tried(Shortcut, Result<(), HotkeyError>),
    /// `Clear`.
    Clear,
    /// The registration status of the stored shortcut.
    Status(HotkeyStatus),
}

/// An operation [`HotkeySection::allowed`] decides (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Start recording.
    Record,
    /// Remove the stored shortcut.
    Clear,
    /// Save a tried shortcut.
    Save,
}

/// What the recorder draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyView {
    /// The field's text: [`RECORDING_TEXT`], the stored shortcut's label, or [`EMPTY_TEXT`].
    pub field: String,
    /// The stored shortcut in words (the AccessKit value), when one is stored.
    pub accessible_value: Option<String>,
    /// Recording.
    pub recording: bool,
    /// The field can be clicked.
    pub record_enabled: bool,
    /// `Clear` can be clicked.
    pub clear_enabled: bool,
    /// The message under the field.
    pub message: Option<String>,
}

/// The recorder's state (see the module docs).
#[derive(Debug, Clone, Default)]
pub struct HotkeySection {
    snapshot: Option<AppSnapshot>,
    recording: bool,
    tried: Option<Shortcut>,
    in_flight: Option<AppSeq>,
    message: Option<String>,
    status: HotkeyStatus,
}

impl HotkeySection {
    fn stored(&self) -> Option<Shortcut> {
        self.snapshot.as_ref().and_then(|s| s.settings.hotkey())
    }

    fn writable(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|s| s.read_only.is_none())
    }

    /// Whether `op` is allowed now (the module table).
    #[must_use]
    pub fn allowed(&self, op: Op) -> bool {
        let base = self.writable() && self.in_flight.is_none();
        match op {
            Op::Record | Op::Save => base,
            Op::Clear => base && self.stored().is_some(),
        }
    }

    /// Whether it records.
    #[must_use]
    pub const fn recording(&self) -> bool {
        self.recording
    }

    /// Ends a running recording without saving (another control was used).
    pub fn cancel(&mut self) {
        if self.recording {
            self.recording = false;
            self.tried = None;
            self.message = None;
        }
    }

    fn start(&mut self, shortcut: Option<Shortcut>) -> Vec<SettingsEffect> {
        let seq = AppSeq::next();
        self.in_flight = Some(seq);
        vec![SettingsEffect::App(AppJob::SetHotkey { seq, shortcut })]
    }

    /// A message (module docs).
    pub fn update(&mut self, msg: HotkeyMsg) -> Vec<SettingsEffect> {
        match msg {
            HotkeyMsg::Record => {
                if self.allowed(Op::Record) {
                    self.recording = true;
                    self.tried = None;
                    self.message = None;
                }
                Vec::new()
            }
            HotkeyMsg::Key(input) => self.on_key(input),
            HotkeyMsg::Tried(s, result) => self.on_tried(s, result),
            HotkeyMsg::Clear => {
                if self.allowed(Op::Clear) {
                    self.cancel();
                    self.message = None;
                    self.start(None)
                } else {
                    Vec::new()
                }
            }
            HotkeyMsg::Status(status) => {
                self.status = status;
                Vec::new()
            }
        }
    }

    fn on_key(&mut self, input: RecordInput) -> Vec<SettingsEffect> {
        if !self.recording {
            return Vec::new();
        }
        match record(input) {
            Recorded::Accept(s) => {
                self.tried = Some(s);
                self.message = None;
                vec![SettingsEffect::TryHotkey(s)]
            }
            Recorded::Refuse(why) => {
                self.message = Some(why.text().to_owned());
                Vec::new()
            }
            Recorded::Cancel => {
                self.cancel();
                Vec::new()
            }
        }
    }

    fn on_tried(&mut self, s: Shortcut, result: Result<(), HotkeyError>) -> Vec<SettingsEffect> {
        if !self.recording || self.tried != Some(s) {
            return Vec::new();
        }
        if result.is_err() {
            self.tried = None;
            self.message = Some(Refusal::Unavailable.text().to_owned());
            return Vec::new();
        }
        self.recording = false;
        self.tried = None;
        if self.allowed(Op::Save) {
            self.message = None;
            self.start(Some(s))
        } else {
            self.message = self
                .snapshot
                .as_ref()
                .and_then(|snap| snap.read_only.as_ref().map(text::settings_unreadable));
            Vec::new()
        }
    }

    /// A snapshot from the worker: it ends the job in flight when it answers it.
    pub fn on_snapshot(&mut self, snapshot: AppSnapshot) {
        if snapshot.answered.is_some() && snapshot.answered == self.in_flight {
            self.in_flight = None;
            if let Some(e) = snapshot.error {
                self.message = Some(text::settings_not_saved(e));
            }
        }
        self.snapshot = Some(snapshot);
    }

    /// What the recorder draws.
    #[must_use]
    pub fn view(&self) -> HotkeyView {
        let stored = self.stored();
        let field = if self.recording {
            RECORDING_TEXT.to_owned()
        } else {
            stored.map_or_else(|| EMPTY_TEXT.to_owned(), Shortcut::label)
        };
        let unavailable = matches!(self.status, HotkeyStatus::Unavailable(s) if Some(s) == stored);
        let message = self
            .message
            .clone()
            .or_else(|| (unavailable && !self.recording).then(|| UNAVAILABLE_TEXT.to_owned()));
        HotkeyView {
            field,
            accessible_value: stored.map(Shortcut::words),
            recording: self.recording,
            record_enabled: self.allowed(Op::Record),
            clear_enabled: self.allowed(Op::Clear),
            message,
        }
    }
}
