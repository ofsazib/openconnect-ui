//! The menu-bar item's fixed autosave name and its one-shot place check (task 043.02).
//!
//! [`AUTOSAVE_NAME`] keys the item's saved position and visibility in `AppKit`, independent of
//! the creation order. [`HiddenCheck`] fires once, [`HIDDEN_CHECK_AFTER`] after the item is
//! made; [`verdict`] then sorts the item's rect into the closed list [`ItemPlace`] with the
//! popover's menu-bar band rule ([`in_menu_bar`]), so the log and the popover's fallback never
//! disagree. No OS call: the Agent's `ui/tray.rs` reads the rect and the monitors.

use std::time::{Duration, Instant};

pub use crate::popover::{Monitor, Rect, in_menu_bar};

#[cfg(test)]
mod tests;

/// The `NSStatusItem` autosave name: the bundle id plus `.status`. Never changed once shipped.
pub const AUTOSAVE_NAME: &str = concat!(env!("OCUI_BUNDLE_ID"), ".status");

/// How long after the item is made its place is checked (unverified; layout was done by 247 ms
/// in every probe run, task 043.02 Known limit K3).
pub const HIDDEN_CHECK_AFTER: Duration = Duration::from_millis(500);

/// The one-shot place check: `Idle → Armed(at) → Done`. [`HiddenCheck::arm`] acts only in
/// `Idle`; [`HiddenCheck::due`] is `true` once, at or after the armed instant plus
/// [`HIDDEN_CHECK_AFTER`], and the check is `Done` from then on (one check per process).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HiddenCheck {
    /// Not armed: the item isn't made yet.
    #[default]
    Idle,
    /// Armed: the item was made at this instant.
    Armed(Instant),
    /// Checked.
    Done,
}

impl HiddenCheck {
    /// Arms the check for an item made at `made_at`; does nothing unless `Idle`.
    pub fn arm(&mut self, made_at: Instant) {
        if *self == Self::Idle {
            *self = Self::Armed(made_at);
        }
    }

    /// When the check falls due (`None` unless armed).
    #[must_use]
    pub fn due_at(&self) -> Option<Instant> {
        match self {
            Self::Armed(at) => Some(*at + HIDDEN_CHECK_AFTER),
            Self::Idle | Self::Done => None,
        }
    }

    /// `true` once, the first time it is asked at or after [`HiddenCheck::due_at`]; then `Done`.
    pub fn due(&mut self, now: Instant) -> bool {
        match self.due_at() {
            Some(at) if now >= at => {
                *self = Self::Done;
                true
            }
            _ => false,
        }
    }
}

/// Where the item is, by this closed list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPlace {
    /// Its rect lies in a menu-bar band.
    OnBar,
    /// Its rect lies outside every menu-bar band (macOS placed it off the bar).
    Hidden,
    /// No rect to judge.
    Unknown,
}

impl ItemPlace {
    /// The self-test word: `yes`, `no` or `unknown`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::OnBar => "yes",
            Self::Hidden => "no",
            Self::Unknown => "unknown",
        }
    }
}

/// The item's place: no rect → [`ItemPlace::Unknown`]; a rect [`in_menu_bar`] →
/// [`ItemPlace::OnBar`]; any other rect → [`ItemPlace::Hidden`].
#[must_use]
pub fn verdict(rect: Option<Rect>, monitors: &[Monitor]) -> ItemPlace {
    match rect {
        None => ItemPlace::Unknown,
        Some(r) if in_menu_bar(r, monitors) => ItemPlace::OnBar,
        Some(_) => ItemPlace::Hidden,
    }
}
