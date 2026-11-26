//! The cancelled-drop marker (task 010, review r1 F1): the Profile id and the `Exited.at` of the
//! drop the user stopped with `Cancel reconnect`, so the resume rule on Agent start skips that
//! same drop. No secret, username or server.
//!
//! File: [`MARKER_FILE_NAME`] in a directory the caller passes in (the Agent passes
//! `~/Library/Application Support/<bundle id>/`, the Profile store's directory), TOML with
//! exactly three keys: `schema_version = 1`, `profile_id` (a canonical v4 Profile id) and `at`
//! (Unix seconds, 0..=`i64::MAX`). [`decode`] refuses (closed list) a file over
//! [`MAX_MARKER_BYTES`], text that is not UTF-8 or not TOML, a missing, unknown, duplicate or
//! wrongly typed key, a non-canonical id, a negative `at`, and a `schema_version` other than
//! one. This module is the codec only: the file I/O (an open that never follows a symlink nor
//! blocks, checks on the opened handle, an atomic write) is the Agent's `runtime::marker_file`,
//! which needs OS flags this crate doesn't take.

use std::fmt::Write as _;
use std::io;

use crate::profile::ProfileId;

/// The marker's file name inside its directory.
pub const MARKER_FILE_NAME: &str = "reconnect.toml";
/// The temp file the Agent writes before renaming it over [`MARKER_FILE_NAME`].
pub const MARKER_TEMP_FILE_NAME: &str = ".reconnect.toml.tmp";
/// The largest marker file read, in bytes; a larger file is refused before parsing.
pub const MAX_MARKER_BYTES: u64 = 1024;
/// The `schema_version` this build reads and writes.
pub const MARKER_SCHEMA_VERSION: i64 = 1;

/// One drop: a Profile id and the `Exited.at` (Unix seconds) the Helper stamped on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelledDrop {
    profile_id: ProfileId,
    at: u64,
}

impl CancelledDrop {
    /// The drop of `profile_id` stamped `at`.
    #[must_use]
    pub const fn new(profile_id: ProfileId, at: u64) -> Self {
        Self { profile_id, at }
    }

    /// The Profile.
    #[must_use]
    pub const fn profile_id(self) -> ProfileId {
        self.profile_id
    }

    /// The `Exited.at` of the drop.
    #[must_use]
    pub const fn at(self) -> u64 {
        self.at
    }
}

/// Why a marker could not be read or written (closed list). No variant holds a value or a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MarkerError {
    /// The file is larger than [`MAX_MARKER_BYTES`].
    #[error("reconnect.toml is too large")]
    TooLarge,
    /// The path is a symlink, a directory or another non-regular file.
    #[error("reconnect.toml is not a regular file")]
    NotRegularFile,
    /// The text is not the three-key TOML the module docs list.
    #[error("reconnect.toml is malformed")]
    Malformed,
    /// `schema_version` is not 1.
    #[error("reconnect.toml: unsupported schema_version")]
    UnsupportedVersion,
    /// A read or write failed with this I/O error kind.
    #[error("reconnect.toml: I/O error {0}")]
    Io(io::ErrorKind),
}

#[derive(serde::Deserialize)]
struct Version {
    schema_version: i64,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[allow(
        dead_code,
        reason = "checked by `Version`; listed so the key is not unknown"
    )]
    schema_version: i64,
    profile_id: ProfileId,
    at: u64,
}

/// Parses a marker file's bytes (refusals in the module docs).
///
/// # Errors
///
/// [`MarkerError::TooLarge`], [`MarkerError::Malformed`] or [`MarkerError::UnsupportedVersion`].
pub fn decode(bytes: &[u8]) -> Result<CancelledDrop, MarkerError> {
    if u64::try_from(bytes.len()).map_or(true, |n| n > MAX_MARKER_BYTES) {
        return Err(MarkerError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| MarkerError::Malformed)?;
    let version: Version = toml::from_str(text).map_err(|_| MarkerError::Malformed)?;
    // The schema hook: version 1 is read as is; a migration for an older version goes here.
    if version.schema_version != MARKER_SCHEMA_VERSION {
        return Err(MarkerError::UnsupportedVersion);
    }
    let raw: Raw = toml::from_str(text).map_err(|_| MarkerError::Malformed)?;
    if i64::try_from(raw.at).is_err() {
        return Err(MarkerError::Malformed);
    }
    Ok(CancelledDrop::new(raw.profile_id, raw.at))
}

/// The marker file's text for `marked`.
#[must_use]
pub fn encode(marked: CancelledDrop) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "schema_version = {MARKER_SCHEMA_VERSION}\nprofile_id = \"{}\"\nat = {}\n",
        marked.profile_id, marked.at
    );
    s
}

#[cfg(test)]
#[path = "marker_tests.rs"]
mod tests;
