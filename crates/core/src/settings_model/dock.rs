//! The General section's `Show in Dock while a window is open` toggle (task 046).
//!
//! [`DockSection`] holds the last [`AppSnapshot`] the Settings worker reported. It sends
//! [`AppJob::SetShowInDock`] only while `settings.toml` is writable, no job of its own is in
//! flight and the value differs from the stored one; a snapshot ends the job in flight only when
//! it answers that job's [`AppSeq`].

use super::launch::{AppJob, AppSeq, AppSnapshot};
use super::text;

/// What the General section draws for Show in Dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockView {
    /// The toggle is checked (the stored value; on before the first snapshot).
    pub checked: bool,
    /// The toggle can be clicked.
    pub enabled: bool,
    /// The inline error.
    pub error: Option<String>,
}

/// The toggle's state (see the module docs).
#[derive(Debug, Clone, Default)]
pub struct DockSection {
    snapshot: Option<AppSnapshot>,
    in_flight: Option<AppSeq>,
}

impl DockSection {
    /// The stored value while a snapshot came and `settings.toml` is writable.
    fn writable(&self) -> Option<bool> {
        self.snapshot
            .as_ref()
            .filter(|s| s.read_only.is_none())
            .map(|s| s.settings.show_in_dock())
    }

    fn enabled(&self) -> bool {
        self.in_flight.is_none() && self.writable().is_some()
    }

    /// The toggle set to `on`: the job, when the toggle is enabled and `on` differs.
    pub fn on_set(&mut self, on: bool) -> Option<AppJob> {
        if !self.enabled() || self.writable()? == on {
            return None;
        }
        let seq = AppSeq::next();
        self.in_flight = Some(seq);
        Some(AppJob::SetShowInDock { seq, on })
    }

    /// A snapshot from the worker (see the module docs).
    pub fn on_snapshot(&mut self, snapshot: AppSnapshot) {
        if snapshot.answered.is_some() && snapshot.answered == self.in_flight {
            self.in_flight = None;
        }
        self.snapshot = Some(snapshot);
    }

    /// What the General section draws.
    #[must_use]
    pub fn view(&self) -> DockView {
        let error = self.snapshot.as_ref().and_then(|s| {
            s.read_only
                .as_ref()
                .map(text::settings_unreadable)
                .or_else(|| s.error.map(text::settings_not_saved))
        });
        DockView {
            checked: self
                .snapshot
                .as_ref()
                .is_none_or(|s| s.settings.show_in_dock()),
            enabled: self.enabled(),
            error,
        }
    }
}
