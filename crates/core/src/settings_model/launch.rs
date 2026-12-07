//! The Settings window's Default Profile controls (task 022): `Make Default` in the editor, the
//! `★` on the default row and the General section's `Connect on launch` toggle.
//!
//! [`DefaultSection`] holds the last [`AppSnapshot`] the Settings worker reported. It sends an
//! [`AppJob`] only while `settings.toml` is writable and no job of its own is in flight; a
//! snapshot ends the job in flight only when it answers that job's [`AppSeq`] (a snapshot of the
//! worker's own clean-up after a Profile job answers none). Every snapshot replaces the
//! settings, the read-only cause and the error shown.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::profile::{Profile, ProfileId};
use crate::settings::{AppSettings, DefaultChoice, SettingsLoadError};

use super::text;

/// The id of one app-settings job, unique in the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppSeq(u64);

static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);

impl AppSeq {
    /// An id no earlier call returned in this process.
    #[must_use]
    pub fn next() -> Self {
        Self(NEXT_SEQ.fetch_add(1, Ordering::Relaxed))
    }
}

/// An app-settings job for the Settings worker (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppJob {
    /// Make this Profile the Default Profile.
    SetDefault {
        /// The job's id.
        seq: AppSeq,
        /// The Profile.
        id: ProfileId,
    },
    /// Turn Connect on launch on or off.
    SetConnectOnLaunch {
        /// The job's id.
        seq: AppSeq,
        /// The new value.
        on: bool,
    },
    /// Add this trusted network (task 023).
    AddTrusted {
        /// The job's id.
        seq: AppSeq,
        /// The name.
        ssid: crate::trust::Ssid,
    },
    /// Remove this trusted network (task 023).
    RemoveTrusted {
        /// The job's id.
        seq: AppSeq,
        /// The name.
        ssid: crate::trust::Ssid,
    },
    /// Turn `disconnect_on_trusted` on or off (task 023).
    SetDisconnectOnTrusted {
        /// The job's id.
        seq: AppSeq,
        /// The new value.
        on: bool,
    },
    /// Store this toggle shortcut, or none (task 024).
    SetHotkey {
        /// The job's id.
        seq: AppSeq,
        /// The shortcut; `None` removes it.
        shortcut: Option<crate::hotkey::Shortcut>,
    },
    /// Turn Show in Dock on or off (task 046).
    SetShowInDock {
        /// The job's id.
        seq: AppSeq,
        /// The new value.
        on: bool,
    },
}

impl AppJob {
    /// The job's id.
    #[must_use]
    pub const fn seq(&self) -> AppSeq {
        match self {
            Self::SetDefault { seq, .. }
            | Self::SetConnectOnLaunch { seq, .. }
            | Self::AddTrusted { seq, .. }
            | Self::RemoveTrusted { seq, .. }
            | Self::SetDisconnectOnTrusted { seq, .. }
            | Self::SetHotkey { seq, .. }
            | Self::SetShowInDock { seq, .. } => *seq,
        }
    }
}

/// Why an app-settings write was refused or failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppJobError {
    /// `settings.toml` could not be read, so it is not written.
    #[error("settings.toml could not be read")]
    ReadOnly,
    /// The Profile is no longer listed.
    #[error("the Profile no longer exists")]
    UnknownProfile,
    /// Connect on launch needs a Default Profile.
    #[error("no Default Profile is set")]
    NoDefault,
    /// The write failed with this I/O error kind.
    #[error("cannot write settings.toml: {0}")]
    Io(std::io::ErrorKind),
    /// The trusted network is already listed (task 023).
    #[error("the network is already listed")]
    Duplicate,
    /// 50 trusted networks are listed (task 023).
    #[error("50 trusted networks are listed")]
    ListFull,
}

/// What the Settings worker reports after an app-settings job, after a Profile job's clean-up
/// of a dangling Default Profile, and after a re-read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSnapshot {
    /// The settings as stored now (the defaults while read-only).
    pub settings: AppSettings,
    /// Why `settings.toml` is read-only, when it is.
    pub read_only: Option<SettingsLoadError>,
    /// The app job this snapshot answers, if any.
    pub answered: Option<AppSeq>,
    /// The failure of the write this snapshot reports (an app job's or a clean-up's); `None`
    /// when it wrote, or wrote nothing.
    pub error: Option<AppJobError>,
}

impl AppSnapshot {
    /// A snapshot of `settings` answering nothing, with no error.
    #[must_use]
    pub const fn of(settings: AppSettings, read_only: Option<SettingsLoadError>) -> Self {
        Self {
            settings,
            read_only,
            answered: None,
            error: None,
        }
    }
}

/// What the General section draws for Connect on launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchView {
    /// The toggle is checked.
    pub checked: bool,
    /// The toggle can be clicked.
    pub enabled: bool,
    /// `Connects <name> when the app starts`, while a Default Profile is set.
    pub text: Option<String>,
    /// The inline error.
    pub error: Option<String>,
}

/// The window's Default Profile state (see the module docs).
#[derive(Clone, Default)]
pub struct DefaultSection {
    snapshot: Option<AppSnapshot>,
    in_flight: Option<AppSeq>,
}

impl fmt::Debug for DefaultSection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DefaultSection")
            .field("snapshot", &self.snapshot)
            .field("in_flight", &self.in_flight)
            .finish()
    }
}

fn ids(profiles: &[Profile]) -> impl Iterator<Item = ProfileId> + '_ {
    profiles.iter().map(Profile::id)
}

impl DefaultSection {
    /// The settings, while a snapshot came and `settings.toml` is writable.
    fn writable(&self) -> Option<AppSettings> {
        self.snapshot
            .as_ref()
            .filter(|s| s.read_only.is_none())
            .map(|s| s.settings.clone())
    }

    /// The Default Profile when it names a listed Profile.
    #[must_use]
    pub fn default_of(&self, profiles: &[Profile]) -> Option<ProfileId> {
        let s = self.snapshot.as_ref()?;
        s.settings
            .resolved(ids(profiles))
            .map(DefaultChoice::profile)
    }

    /// Whether `Make Default` can be clicked for `selected` (the window's other rules aside).
    #[must_use]
    pub fn can_make_default(&self, selected: Option<ProfileId>, profiles: &[Profile]) -> bool {
        self.in_flight.is_none()
            && self.writable().is_some()
            && selected.is_some_and(|id| {
                profiles.iter().any(|p| p.id() == id) && self.default_of(profiles) != Some(id)
            })
    }

    /// `Make Default` for `selected`: the job, when the click is allowed.
    pub fn on_make_default(
        &mut self,
        selected: Option<ProfileId>,
        profiles: &[Profile],
    ) -> Option<AppJob> {
        let id = selected?;
        if !self.can_make_default(Some(id), profiles) {
            return None;
        }
        let seq = AppSeq::next();
        self.in_flight = Some(seq);
        Some(AppJob::SetDefault { seq, id })
    }

    fn launch_enabled(&self, profiles: &[Profile]) -> bool {
        self.in_flight.is_none()
            && self
                .writable()
                .is_some_and(|s| s.resolved(ids(profiles)).is_some())
    }

    /// The toggle set to `on`: the job, when the toggle is enabled and `on` differs.
    pub fn on_set(&mut self, on: bool, profiles: &[Profile]) -> Option<AppJob> {
        if !self.launch_enabled(profiles) || self.writable()?.connect_on_launch() == on {
            return None;
        }
        let seq = AppSeq::next();
        self.in_flight = Some(seq);
        Some(AppJob::SetConnectOnLaunch { seq, on })
    }

    /// A snapshot from the worker (see the module docs).
    pub fn on_snapshot(&mut self, snapshot: AppSnapshot) {
        if snapshot.answered.is_some() && snapshot.answered == self.in_flight {
            self.in_flight = None;
        }
        self.snapshot = Some(snapshot);
    }

    /// What the General section draws, over the listed `profiles`.
    #[must_use]
    pub fn view(&self, profiles: &[Profile]) -> LaunchView {
        let default = self
            .snapshot
            .as_ref()
            .and_then(|s| s.settings.resolved(ids(profiles)));
        let name = default.and_then(|d| {
            profiles
                .iter()
                .find(|p| p.id() == d.profile())
                .map(|p| p.fields().name().as_str().to_owned())
        });
        let error = self.snapshot.as_ref().and_then(|s| {
            s.read_only
                .as_ref()
                .map(text::settings_unreadable)
                .or_else(|| s.error.map(text::settings_not_saved))
        });
        LaunchView {
            checked: default.is_some_and(DefaultChoice::connect_on_launch),
            enabled: self.launch_enabled(profiles),
            text: name.map(|n| text::connects_on_launch(&n)),
            error,
        }
    }
}
