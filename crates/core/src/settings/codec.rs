//! The `settings.toml` codec.
//!
//! Reading parses the text into toml's spanned table (`toml::de::DeTable`) and walks it against
//! the closed key list [`SETTINGS_KEYS`](super::SETTINGS_KEYS): `schema_version` (integer 1),
//! `default_profile` (a canonical v4 Profile id string), `connect_on_launch` (bool). Any other
//! key → [`SettingsLoadError::UnknownKey`]; a value of another TOML type →
//! [`SettingsLoadError::WrongType`]. A file with no keys (empty, or comments only) is the
//! defaults. `connect_on_launch = true` without `default_profile` is read as off. Errors hold
//! no value from the file (toml's own messages are dropped, since they quote the source).
//!
//! Writing builds the text from the two values: `schema_version = 1`, `default_profile` (only
//! when set) and `connect_on_launch` (always).

use std::fmt::Write as _;

use toml::de::DeTable;

use super::{AppSettings, MAX_FILE_BYTES, SCHEMA_VERSION};
use crate::profile::ProfileId;
use crate::profile::codec::{Int, entries, integer, safe_key};

/// A key of `settings.toml` (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsKey {
    /// `schema_version`.
    SchemaVersion,
    /// `default_profile`.
    DefaultProfile,
    /// `connect_on_launch`.
    ConnectOnLaunch,
}

impl SettingsKey {
    /// The key as written in the file.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SchemaVersion => "schema_version",
            Self::DefaultProfile => "default_profile",
            Self::ConnectOnLaunch => "connect_on_launch",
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
    for (key, value) in entries(doc) {
        let name: &str = key.get_ref().as_ref();
        let Some(k) = SettingsKey::of(name) else {
            return Err(SettingsLoadError::UnknownKey {
                key: safe_key(name),
            });
        };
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
                default = Some(
                    ProfileId::parse(s).map_err(|_| SettingsLoadError::InvalidProfileId)?,
                );
            }
            SettingsKey::ConnectOnLaunch => on = value.get_ref().as_bool().ok_or(wrong)?,
        }
    }
    match version {
        None => Err(SettingsLoadError::MissingSchemaVersion),
        Some(Some(SCHEMA_VERSION)) => Ok(default.map_or_else(AppSettings::default, |id| {
            AppSettings::new(id, on)
        })),
        Some(_) => Err(SettingsLoadError::UnsupportedSchemaVersion),
    }
}

/// Writes `settings` as `settings.toml` text (see the module docs).
#[must_use]
pub fn encode(settings: &AppSettings) -> String {
    let mut out = format!("schema_version = {SCHEMA_VERSION}\n");
    if let Some(id) = settings.default_profile() {
        let _ = writeln!(out, "default_profile = \"{id}\"");
    }
    let _ = writeln!(out, "connect_on_launch = {}", settings.connect_on_launch());
    out
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
