//! The app settings (task 022): `settings.toml` next to `profiles.toml`, holding the Default
//! Profile, Connect on launch, (task 023) the Trusted networks, (task 024) the toggle shortcut and
//! (task 046) Show in Dock.
//!
//! [`AppSettings`] holds either no Default Profile, or one [`DefaultChoice`] (a Profile id and
//! the `connect_on_launch` flag), so "connect on launch without a Default Profile" can't be
//! held; plus the trusted Wi-Fi names ([`TrustedList`]), `disconnect_on_trusted` and (task 024)
//! the toggle shortcut ([`Shortcut`], `toggle_hotkey`) and (task 046) `show_in_dock`. The codec
//! ([`codec`]) reads and writes the file (`schema_version = 4`, the six keys after it,
//! `show_in_dock` included (task 046); v1, v2 and v3 files are migrated in memory); the store ([`SettingsStore`], Unix) keeps it in a directory the
//! caller passes in, saved by temp file + fsync + rename. No field holds a secret.
//! `trusted_ssids` holds personal data (Wi-Fi names): it is stored only in this file (mode
//! 0600) and never logged (`Ssid` has no `Display`; its `Debug` redacts).

pub mod codec;
#[cfg(unix)]
mod store;

pub use codec::{SettingsKey, SettingsLoadError, decode, encode};
#[cfg(unix)]
pub use store::{SettingsStore, SettingsStoreError};

use crate::hotkey::Shortcut;
use crate::profile::ProfileId;
use crate::trust::TrustedList;

/// The file name inside its directory.
pub const FILE_NAME: &str = "settings.toml";
/// The temp file a save writes before renaming it over [`FILE_NAME`].
pub const TEMP_FILE_NAME: &str = ".settings.toml.tmp";
/// The largest file read, in bytes (64 KiB); a larger file is refused before parsing.
pub const MAX_FILE_BYTES: u64 = 65_536;
/// The `schema_version` this build writes (it also reads 1 [`V1_KEYS`], 2 [`V2_KEYS`] and 3
/// [`V3_KEYS`]).
pub const SCHEMA_VERSION: i64 = 4;
/// The keys of the file (closed list).
pub const SETTINGS_KEYS: [SettingsKey; 7] = [
    SettingsKey::SchemaVersion,
    SettingsKey::DefaultProfile,
    SettingsKey::ConnectOnLaunch,
    SettingsKey::TrustedSsids,
    SettingsKey::DisconnectOnTrusted,
    SettingsKey::ToggleHotkey,
    SettingsKey::ShowInDock,
];
/// The keys a version 3 file may hold (closed list).
pub const V3_KEYS: [SettingsKey; 6] = [
    SettingsKey::SchemaVersion,
    SettingsKey::DefaultProfile,
    SettingsKey::ConnectOnLaunch,
    SettingsKey::TrustedSsids,
    SettingsKey::DisconnectOnTrusted,
    SettingsKey::ToggleHotkey,
];
/// The keys a version 2 file may hold (closed list).
pub const V2_KEYS: [SettingsKey; 5] = [
    SettingsKey::SchemaVersion,
    SettingsKey::DefaultProfile,
    SettingsKey::ConnectOnLaunch,
    SettingsKey::TrustedSsids,
    SettingsKey::DisconnectOnTrusted,
];
/// The keys a version 1 file may hold (closed list).
pub const V1_KEYS: [SettingsKey; 3] = [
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

/// The app settings (see the module docs). `Default`: no Default Profile, no trusted network,
/// `disconnect_on_trusted` off, no toggle shortcut, `show_in_dock` on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    default: Option<DefaultChoice>,
    trusted: TrustedList,
    disconnect_on_trusted: bool,
    hotkey: Option<Shortcut>,
    show_in_dock: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            default: None,
            trusted: TrustedList::default(),
            disconnect_on_trusted: false,
            hotkey: None,
            show_in_dock: true,
        }
    }
}

impl AppSettings {
    /// Settings with `profile` as the Default Profile and `connect_on_launch`; the other fields
    /// at their defaults.
    #[must_use]
    pub fn new(profile: ProfileId, connect_on_launch: bool) -> Self {
        Self {
            default: Some(DefaultChoice {
                profile,
                connect_on_launch,
            }),
            ..Self::default()
        }
    }

    /// The Default Profile as stored (it may name a Profile that no longer exists; see
    /// [`AppSettings::resolved`]).
    #[must_use]
    pub const fn default_choice(&self) -> Option<DefaultChoice> {
        self.default
    }

    /// The stored Default Profile id.
    #[must_use]
    pub fn default_profile(&self) -> Option<ProfileId> {
        self.default.map(DefaultChoice::profile)
    }

    /// Whether `connect_on_launch` is on (always `false` without a Default Profile).
    #[must_use]
    pub fn connect_on_launch(&self) -> bool {
        self.default.is_some_and(DefaultChoice::connect_on_launch)
    }

    /// These settings with `id` as the Default Profile; `connect_on_launch`, the trust fields
    /// and the toggle shortcut keep their values.
    #[must_use]
    pub fn with_default(self, id: ProfileId) -> Self {
        let on = self.connect_on_launch();
        Self {
            default: Some(DefaultChoice {
                profile: id,
                connect_on_launch: on,
            }),
            ..self
        }
    }

    /// These settings with `connect_on_launch = on`; unchanged without a Default Profile. The
    /// trust fields and the toggle shortcut keep their values.
    #[must_use]
    pub fn with_connect_on_launch(self, on: bool) -> Self {
        match self.default {
            Some(d) => Self {
                default: Some(DefaultChoice {
                    profile: d.profile,
                    connect_on_launch: on,
                }),
                ..self
            },
            None => self,
        }
    }

    /// These settings with no Default Profile (so `connect_on_launch` off); the trust fields
    /// (task 023) and the toggle shortcut (task 024) keep their values.
    #[must_use]
    pub fn without_default(self) -> Self {
        Self {
            default: None,
            ..self
        }
    }

    /// The trusted networks (task 023).
    #[must_use]
    pub const fn trusted(&self) -> &TrustedList {
        &self.trusted
    }

    /// Whether joining a trusted network ends the Tunnel (task 023).
    #[must_use]
    pub const fn disconnect_on_trusted(&self) -> bool {
        self.disconnect_on_trusted
    }

    /// These settings with `trusted` as the trusted networks.
    #[must_use]
    pub fn with_trusted(self, trusted: TrustedList) -> Self {
        Self { trusted, ..self }
    }

    /// These settings with `disconnect_on_trusted = on`.
    #[must_use]
    pub fn with_disconnect_on_trusted(self, on: bool) -> Self {
        Self {
            disconnect_on_trusted: on,
            ..self
        }
    }

    /// The toggle shortcut (task 024).
    #[must_use]
    pub const fn hotkey(&self) -> Option<Shortcut> {
        self.hotkey
    }

    /// These settings with `hotkey` as the toggle shortcut (task 024).
    #[must_use]
    pub fn with_hotkey(self, hotkey: Option<Shortcut>) -> Self {
        Self { hotkey, ..self }
    }

    /// Whether the Dock icon shows while an Agent window is open (task 046).
    #[must_use]
    pub const fn show_in_dock(&self) -> bool {
        self.show_in_dock
    }

    /// These settings with `show_in_dock = on` (task 046).
    #[must_use]
    pub fn with_show_in_dock(self, on: bool) -> Self {
        Self {
            show_in_dock: on,
            ..self
        }
    }

    /// The Default Profile when `listed` holds its id; `None` when unset or when the id names
    /// no listed Profile (a dangling id is read as unset).
    #[must_use]
    pub fn resolved(&self, listed: impl IntoIterator<Item = ProfileId>) -> Option<DefaultChoice> {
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
        assert_eq!(none.clone().with_connect_on_launch(true), none);
        let on = none.with_default(id(1)).with_connect_on_launch(true);
        assert!(on.connect_on_launch());
        assert_eq!(on.with_default(id(2)), AppSettings::new(id(2), true));
    }

    /// Task 023 T28: the Default Profile builders keep the trust fields.
    #[test]
    fn default_builders_keep_trust_fields() {
        use crate::trust::{Ssid, TrustedList};
        let list = TrustedList::new(vec![Ssid::parse("Home").unwrap()]).unwrap();
        let s = AppSettings::new(id(1), true)
            .with_trusted(list.clone())
            .with_disconnect_on_trusted(true);
        for t in [
            s.clone().with_default(id(2)),
            s.clone().with_connect_on_launch(false),
            s.clone().without_default(),
        ] {
            assert_eq!(t.trusted(), &list);
            assert!(t.disconnect_on_trusted());
        }
        let cleared = s.without_default();
        assert_eq!(cleared.default_profile(), None);
        assert!(!cleared.connect_on_launch());
    }

    /// Task 024 T7: every builder keeps the toggle shortcut.
    #[test]
    fn builders_keep_hotkey() {
        use crate::hotkey::{Key, Modifiers};
        use crate::trust::{Ssid, TrustedList};
        let hk = Shortcut::new(Modifiers::new(true, true, false, true), Key::KeyV).unwrap();
        let s = AppSettings::new(id(1), true).with_hotkey(Some(hk));
        let list = TrustedList::new(vec![Ssid::parse("Home").unwrap()]).unwrap();
        for t in [
            s.clone().with_default(id(2)),
            s.clone().with_connect_on_launch(false),
            s.clone().without_default(),
            s.clone().with_trusted(list),
            s.clone().with_disconnect_on_trusted(true),
        ] {
            assert_eq!(t.hotkey(), Some(hk));
        }
        assert_eq!(AppSettings::default().hotkey(), None);
        assert_eq!(s.with_hotkey(None).hotkey(), None);
    }

    /// Task 046 T16: `show_in_dock` is on by default and every builder keeps it.
    #[test]
    fn show_in_dock_defaults_and_builders() {
        use crate::hotkey::{Key, Modifiers};
        use crate::trust::{Ssid, TrustedList};
        assert!(AppSettings::default().show_in_dock());
        assert!(AppSettings::new(id(1), true).show_in_dock());
        let s = AppSettings::new(id(1), true).with_show_in_dock(false);
        assert!(!s.show_in_dock());
        let hk = Shortcut::new(Modifiers::new(true, true, false, true), Key::KeyV).unwrap();
        let list = TrustedList::new(vec![Ssid::parse("Home").unwrap()]).unwrap();
        for t in [
            s.clone().with_default(id(2)),
            s.clone().with_connect_on_launch(false),
            s.clone().without_default(),
            s.clone().with_trusted(list),
            s.clone().with_disconnect_on_trusted(true),
            s.clone().with_hotkey(Some(hk)),
        ] {
            assert!(!t.show_in_dock(), "{t:?}");
        }
        assert!(s.with_show_in_dock(true).show_in_dock());
    }

    #[test]
    fn dangling_default_resolves_to_none() {
        let s = AppSettings::new(id(1), true);
        assert_eq!(s.resolved([id(2)]), None);
        assert_eq!(s.resolved([id(2), id(1)]), s.default_choice());
        assert_eq!(AppSettings::default().resolved([id(1)]), None);
    }
}
