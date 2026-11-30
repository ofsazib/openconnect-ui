//! The app settings (task 022): `settings.toml` next to `profiles.toml`, holding the Default
//! Profile and whether the app connects it on launch.
//!
//! [`AppSettings`] holds either no Default Profile, or one [`DefaultChoice`] (a Profile id and
//! the `connect_on_launch` flag), so "connect on launch without a Default Profile" can't be
//! held. The codec ([`codec`]) reads and writes the file (`schema_version = 1` and the two keys
//! of [`SETTINGS_KEYS`] after it); the store ([`SettingsStore`], Unix) keeps it in a directory
//! the caller passes in, saved by temp file + fsync + rename. No field holds a secret or
//! personal data: an id and a bool.

pub mod codec;
#[cfg(unix)]
mod store;

pub use codec::{SettingsKey, SettingsLoadError, decode, encode};
#[cfg(unix)]
pub use store::{SettingsStore, SettingsStoreError};

use crate::profile::ProfileId;

/// The file name inside its directory.
pub const FILE_NAME: &str = "settings.toml";
/// The temp file a save writes before renaming it over [`FILE_NAME`].
pub const TEMP_FILE_NAME: &str = ".settings.toml.tmp";
/// The largest file read, in bytes (64 KiB); a larger file is refused before parsing.
pub const MAX_FILE_BYTES: u64 = 65_536;
/// The `schema_version` this build reads and writes.
pub const SCHEMA_VERSION: i64 = 1;
/// The keys of the file (closed list).
pub const SETTINGS_KEYS: [SettingsKey; 3] = [
    SettingsKey::SchemaVersion,
    SettingsKey::DefaultProfile,
    SettingsKey::ConnectOnLaunch,
];

/// The Default Profile and its launch flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultChoice {
    profile: ProfileId,
    connect_on_launch: bool,
}

impl DefaultChoice {
    /// The Default Profile's id.
    #[must_use]
    pub const fn profile(self) -> ProfileId {
        self.profile
    }

    /// Whether the app connects it when it starts.
    #[must_use]
    pub const fn connect_on_launch(self) -> bool {
        self.connect_on_launch
    }
}

/// The app settings (see the module docs). `Default`: no Default Profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AppSettings {
    default: Option<DefaultChoice>,
}

impl AppSettings {
    /// Settings with `profile` as the Default Profile and `connect_on_launch`.
    #[must_use]
    pub const fn new(profile: ProfileId, connect_on_launch: bool) -> Self {
        Self {
            default: Some(DefaultChoice {
                profile,
                connect_on_launch,
            }),
        }
    }

    /// The Default Profile as stored (it may name a Profile that no longer exists; see
    /// [`AppSettings::resolved`]).
    #[must_use]
    pub const fn default_choice(self) -> Option<DefaultChoice> {
        self.default
    }

    /// The stored Default Profile id.
    #[must_use]
    pub fn default_profile(self) -> Option<ProfileId> {
        self.default.map(DefaultChoice::profile)
    }

    /// Whether `connect_on_launch` is on (always `false` without a Default Profile).
    #[must_use]
    pub fn connect_on_launch(self) -> bool {
        self.default.is_some_and(DefaultChoice::connect_on_launch)
    }

    /// These settings with `id` as the Default Profile; `connect_on_launch` keeps its value.
    #[must_use]
    pub fn with_default(self, id: ProfileId) -> Self {
        Self::new(id, self.connect_on_launch())
    }

    /// These settings with `connect_on_launch = on`; unchanged without a Default Profile.
    #[must_use]
    pub fn with_connect_on_launch(self, on: bool) -> Self {
        match self.default {
            Some(d) => Self::new(d.profile, on),
            None => self,
        }
    }

    /// The Default Profile when `listed` holds its id; `None` when unset or when the id names
    /// no listed Profile (a dangling id is read as unset).
    #[must_use]
    pub fn resolved(self, listed: impl IntoIterator<Item = ProfileId>) -> Option<DefaultChoice> {
        let d = self.default?;
        listed.into_iter().any(|id| id == d.profile).then_some(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> ProfileId {
        ProfileId::parse(&format!("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa{n}")).unwrap()
    }

    #[test]
    fn connect_on_launch_needs_a_default() {
        let none = AppSettings::default();
        assert!(!none.connect_on_launch());
        assert_eq!(none.with_connect_on_launch(true), none);
        let on = none.with_default(id(1)).with_connect_on_launch(true);
        assert!(on.connect_on_launch());
        assert_eq!(on.with_default(id(2)), AppSettings::new(id(2), true));
    }

    #[test]
    fn dangling_default_resolves_to_none() {
        let s = AppSettings::new(id(1), true);
        assert_eq!(s.resolved([id(2)]), None);
        assert_eq!(s.resolved([id(2), id(1)]), s.default_choice());
        assert_eq!(AppSettings::default().resolved([id(1)]), None);
    }
}
