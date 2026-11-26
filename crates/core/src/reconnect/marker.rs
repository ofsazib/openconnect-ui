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
//! one. [`load`] reads the file without following a symlink at the file's path; [`save`] writes
//! temp file [`MARKER_TEMP_FILE_NAME`] (created with `O_EXCL`, mode 0600) → fsync → rename →
//! fsync of the directory.

use std::fmt::Write as _;
#[cfg(unix)]
use std::fs::{self, File, OpenOptions};
use std::io;
#[cfg(unix)]
use std::io::{Read as _, Write as _};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;
#[cfg(unix)]
use std::path::Path;

use crate::profile::ProfileId;

/// The marker's file name inside its directory.
pub const MARKER_FILE_NAME: &str = "reconnect.toml";
/// The temp file [`save`] writes before renaming it over [`MARKER_FILE_NAME`].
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

/// Reads the marker in `dir`: `Ok(None)` when the file is missing.
///
/// # Errors
///
/// [`MarkerError::NotRegularFile`] for a symlink or a non-regular file at the path, an
/// [`MarkerError::Io`] of a failed read, and every [`decode`] refusal.
#[cfg(unix)]
pub fn load(dir: &Path) -> Result<Option<CancelledDrop>, MarkerError> {
    let path = dir.join(MARKER_FILE_NAME);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(MarkerError::Io(e.kind())),
    };
    if !meta.file_type().is_file() {
        return Err(MarkerError::NotRegularFile);
    }
    if meta.len() > MAX_MARKER_BYTES {
        return Err(MarkerError::TooLarge);
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .map_err(|e| MarkerError::Io(e.kind()))?
        .take(MAX_MARKER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| MarkerError::Io(e.kind()))?;
    decode(&bytes).map(Some)
}

/// Writes `marked` as the marker in `dir` (temp file, fsync, rename, directory fsync). A failure
/// before the rename leaves the old file.
///
/// # Errors
///
/// [`MarkerError::Io`] of the step that failed.
#[cfg(unix)]
pub fn save(dir: &Path, marked: CancelledDrop) -> Result<(), MarkerError> {
    let io = |e: io::Error| MarkerError::Io(e.kind());
    let temp = dir.join(MARKER_TEMP_FILE_NAME);
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io(e)),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(io)?;
    let written = file
        .write_all(encode(marked).as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|()| fs::rename(&temp, dir.join(MARKER_FILE_NAME))) {
        let _ = fs::remove_file(&temp);
        return Err(io(e));
    }
    File::open(dir).and_then(|d| d.sync_all()).map_err(io)
}

#[cfg(test)]
#[path = "marker_tests.rs"]
mod tests;
