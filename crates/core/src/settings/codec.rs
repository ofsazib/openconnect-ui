//! The `settings.toml` codec.
//!
//! Reading parses the text into toml's spanned table (`toml::de::DeTable`) and walks it against
//! the closed key list [`SETTINGS_KEYS`](super::SETTINGS_KEYS): `schema_version` (integer 1 to
//! 4), `default_profile` (a canonical v4 Profile id string), `connect_on_launch` (bool),
//! `trusted_ssids` (an array of strings, task 023), `disconnect_on_trusted` (bool, task 023) and
//! `toggle_hotkey` (a canonical `hotkey::Shortcut` string, task 024) and `show_in_dock` (bool,
//! task 046). A version 1 file may hold only the first three keys ([`V1_KEYS`](super::V1_KEYS)),
//! a version 2 file only the first five ([`V2_KEYS`](super::V2_KEYS)), a version 3 file only the
//! first six ([`V3_KEYS`](super::V3_KEYS)); each is read as version 4 with the missing keys at
//! their defaults (no trusted networks, `disconnect_on_trusted = false`, no toggle shortcut,
//! `show_in_dock = true`), and written as version 4 at the next save. Any other key, or a key of a later version in an
//! earlier version's file → [`SettingsLoadError::UnknownKey`]; a value of another TOML type (or a non-string element of
//! `trusted_ssids`) → [`SettingsLoadError::WrongType`]; an element that fails `Ssid::parse`, a
//! duplicate or a 51st element → [`SettingsLoadError::InvalidTrustedSsid`] with its index and
//! kind; a `toggle_hotkey` string `Shortcut::parse` refuses →
//! [`SettingsLoadError::InvalidHotkey`] with its kind. A missing key is its default (no Default Profile, off, no trusted networks, off; `show_in_dock` on). A
//! file with no keys (empty, or comments only) is the defaults. `connect_on_launch = true`
//! without `default_profile` is read as off. Errors hold no value from the file (toml's own
//! messages are dropped, since they quote the source).
//!
//! Writing builds the text from the settings: `schema_version = 4`, `default_profile` (only
//! when set), `connect_on_launch`, `trusted_ssids` (always; each name escaped by toml through
//! `trust::toml_string`), `disconnect_on_trusted`, `show_in_dock` (always) and `toggle_hotkey` (only when set).

use std::fmt::Write as _;

use toml::de::DeTable;

use super::{AppSettings, MAX_FILE_BYTES, SCHEMA_VERSION, V1_KEYS, V2_KEYS, V3_KEYS};
use crate::hotkey::{ParseError, Shortcut};
use crate::profile::ProfileId;
use crate::profile::codec::{Int, entries, integer, safe_key};
use crate::trust::{Ssid, SsidError, TrustedList, toml_string};

/// A key of `settings.toml` (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsKey {
    /// `schema_version`.
    SchemaVersion,
    /// `default_profile`.
    DefaultProfile,
    /// `connect_on_launch`.
    ConnectOnLaunch,
    /// `trusted_ssids` (task 023).
    TrustedSsids,
    /// `disconnect_on_trusted` (task 023).
    DisconnectOnTrusted,
    /// `toggle_hotkey` (task 024).
    ToggleHotkey,
    /// `show_in_dock` (task 046).
    ShowInDock,
}

impl SettingsKey {
    /// The key as written in the file.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SchemaVersion => "schema_version",
            Self::DefaultProfile => "default_profile",
            Self::ConnectOnLaunch => "connect_on_launch",
            Self::TrustedSsids => "trusted_ssids",
            Self::DisconnectOnTrusted => "disconnect_on_trusted",
            Self::ToggleHotkey => "toggle_hotkey",
            Self::ShowInDock => "show_in_dock",
        }
    }

    fn of(key: &str) -> Option<Self> {
        super::SETTINGS_KEYS.into_iter().find(|k| k.as_str() == key)
    }
}

impl std::fmt::Display for SettingsKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why `settings.toml` could not be read (closed list). No variant holds a value from the file
/// or a path; `UnknownKey` holds the key only when it is 1–32 chars of `[A-Za-z0-9_-]`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SettingsLoadError {
    /// The file is larger than 64 KiB; it was not parsed.
    #[error("settings.toml is larger than 64 KiB")]
    TooLarge,
    /// The file could not be read.
    #[error("cannot read settings.toml: {0}")]
    Io(std::io::ErrorKind),
    /// The path is not a regular file (a symlink, directory, FIFO …).
    #[error("settings.toml is not a regular file")]
    NotRegularFile,
    /// The bytes are not UTF-8.
    #[error("settings.toml: not UTF-8")]
    NotUtf8,
    /// The text is not valid TOML (includes duplicate keys).
    #[error("settings.toml: TOML syntax error")]
    Syntax,
    /// The file has keys but no `schema_version`.
    #[error("settings.toml: field `schema_version` is missing")]
    MissingSchemaVersion,
    /// `schema_version` is not a version this build reads.
    #[error("settings.toml: field `schema_version`: unsupported version")]
    UnsupportedSchemaVersion,
    /// A key outside the closed list.
    #[error("settings.toml: unknown key{}", key_text(.key.as_deref()))]
    UnknownKey {
        /// The key, when it is 1–32 chars of `[A-Za-z0-9_-]`.
        key: Option<String>,
    },
    /// A value of the wrong TOML type.
    #[error("settings.toml: field `{key}`: wrong type")]
    WrongType {
        /// The key.
        key: SettingsKey,
    },
    /// `default_profile` is not a canonical v4 Profile id.
    #[error("settings.toml: field `default_profile`: not a Profile id")]
    InvalidProfileId,
    /// An element of `trusted_ssids` was refused (task 023); holds no name.
    #[error("settings.toml: field `trusted_ssids`: entry {index}: {error}")]
    InvalidTrustedSsid {
        /// The element's index (0-based).
        index: usize,
        /// Why.
        error: SsidError,
    },
    /// `toggle_hotkey` is not a canonical shortcut (task 024); holds no value.
    #[error("settings.toml: field `toggle_hotkey`: {0}")]
    InvalidHotkey(ParseError),
}

fn key_text(key: Option<&str>) -> String {
    key.map_or_else(String::new, |k| format!(" `{k}`"))
}

/// Reads `settings.toml` bytes (see the module docs).
///
/// # Errors
///
/// A [`SettingsLoadError`] naming the first refused key or kind.
pub fn decode(bytes: &[u8]) -> Result<AppSettings, SettingsLoadError> {
    if u64::try_from(bytes.len()).map_or(true, |n| n > MAX_FILE_BYTES) {
        return Err(SettingsLoadError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| SettingsLoadError::NotUtf8)?;
    let doc = DeTable::parse(text).map_err(|_| SettingsLoadError::Syntax)?;
    let doc = doc.get_ref();
    if doc.is_empty() {
        return Ok(AppSettings::default());
    }
    let mut version = None;
    let mut default = None;
    let mut on = false;
    let mut trusted = TrustedList::default();
    let mut disconnect = false;
    let mut hotkey = None;
    let mut show_in_dock = true;
    let mut v2_key = None;
    let mut v3_key = None;
    let mut v4_key = None;
    for (key, value) in entries(doc) {
        let name: &str = key.get_ref().as_ref();
        let Some(k) = SettingsKey::of(name) else {
            return Err(SettingsLoadError::UnknownKey {
                key: safe_key(name),
            });
        };
        if !V1_KEYS.contains(&k) && v2_key.is_none() {
            v2_key = Some(k);
        }
        if !V2_KEYS.contains(&k) && v3_key.is_none() {
            v3_key = Some(k);
        }
        if !V3_KEYS.contains(&k) && v4_key.is_none() {
            v4_key = Some(k);
        }
        let wrong = SettingsLoadError::WrongType { key: k };
        match k {
            SettingsKey::SchemaVersion => {
                version = Some(match integer(value.get_ref()) {
                    Int::Other => return Err(wrong),
                    Int::Fits(v) => Some(v),
                    Int::TooBig => None,
                });
            }
            SettingsKey::DefaultProfile => {
                let s = value.get_ref().as_str().ok_or(wrong)?;
                default =
                    Some(ProfileId::parse(s).map_err(|_| SettingsLoadError::InvalidProfileId)?);
            }
            SettingsKey::ConnectOnLaunch => on = value.get_ref().as_bool().ok_or(wrong)?,
            SettingsKey::TrustedSsids => trusted = trusted_list(value.get_ref())?,
            SettingsKey::DisconnectOnTrusted => {
                disconnect = value.get_ref().as_bool().ok_or(wrong)?;
            }
            SettingsKey::ToggleHotkey => {
                let text = value.get_ref().as_str().ok_or(wrong)?;
                hotkey = Some(Shortcut::parse(text).map_err(SettingsLoadError::InvalidHotkey)?);
            }
            SettingsKey::ShowInDock => show_in_dock = value.get_ref().as_bool().ok_or(wrong)?,
        }
    }
    let later = |k: SettingsKey| SettingsLoadError::UnknownKey {
        key: Some(k.as_str().to_owned()),
    };
    let full = || {
        base(default, on)
            .with_trusted(trusted)
            .with_disconnect_on_trusted(disconnect)
            .with_hotkey(hotkey)
            .with_show_in_dock(show_in_dock)
    };
    match version {
        None => Err(SettingsLoadError::MissingSchemaVersion),
        Some(Some(1)) => v2_key.map_or_else(|| Ok(full()), |k| Err(later(k))),
        Some(Some(2)) => v3_key.map_or_else(|| Ok(full()), |k| Err(later(k))),
        Some(Some(3)) => v4_key.map_or_else(|| Ok(full()), |k| Err(later(k))),
        Some(Some(SCHEMA_VERSION)) => Ok(full()),
        Some(_) => Err(SettingsLoadError::UnsupportedSchemaVersion),
    }
}

fn base(default: Option<ProfileId>, on: bool) -> AppSettings {
    default.map_or_else(AppSettings::default, |id| AppSettings::new(id, on))
}

/// `trusted_ssids`: an array of strings, each a valid name, at most 50, unique.
fn trusted_list(value: &toml::de::DeValue<'_>) -> Result<TrustedList, SettingsLoadError> {
    let wrong = SettingsLoadError::WrongType {
        key: SettingsKey::TrustedSsids,
    };
    let toml::de::DeValue::Array(items) = value else {
        return Err(wrong);
    };
    let mut names: Vec<Ssid> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let text = item.get_ref().as_str().ok_or_else(|| wrong.clone())?;
        let invalid = |error| SettingsLoadError::InvalidTrustedSsid { index, error };
        let ssid = Ssid::parse(text).map_err(invalid)?;
        if names.contains(&ssid) {
            return Err(invalid(SsidError::Duplicate));
        }
        if names.len() >= crate::trust::MAX_TRUSTED {
            return Err(invalid(SsidError::TooMany));
        }
        names.push(ssid);
    }
    TrustedList::new(names)
        .map_err(|error| SettingsLoadError::InvalidTrustedSsid { index: 0, error })
}

/// Writes `settings` as `settings.toml` text (see the module docs).
#[must_use]
pub fn encode(settings: &AppSettings) -> String {
    let mut out = format!("schema_version = {SCHEMA_VERSION}\n");
    if let Some(id) = settings.default_profile() {
        let _ = writeln!(out, "default_profile = \"{id}\"");
    }
    let _ = writeln!(out, "connect_on_launch = {}", settings.connect_on_launch());
    let names: Vec<String> = settings.trusted().iter().map(toml_string).collect();
    let _ = writeln!(out, "trusted_ssids = [{}]", names.join(", "));
    let _ = writeln!(
        out,
        "disconnect_on_trusted = {}",
        settings.disconnect_on_trusted()
    );
    let _ = writeln!(out, "show_in_dock = {}", settings.show_in_dock());
    if let Some(s) = settings.hotkey() {
        let _ = writeln!(out, "toggle_hotkey = \"{s}\"");
    }
    out
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
