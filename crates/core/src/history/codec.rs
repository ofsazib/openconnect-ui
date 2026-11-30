//! `history.jsonl`'s text (task 027): a header line `{"version":1}`, then one compact JSON
//! [`SessionRecord`] per line, each line ending in `\n`.
//!
//! [`decode`] (closed rules): lines are split on `\n`; empty lines are ignored and not counted.
//! The first non-empty line is the header when it parses as exactly `{"version":<n>}`: `n = 1`
//! reads on, any other `n` refuses the whole file ([`HistoryError::UnknownVersion`]). A first
//! line that is not a header counts as one skipped line (the missing header) and is then read
//! like every other line, so a valid record there is kept. Every other line is skipped and
//! counted when it is over [`MAX_LINE_BYTES`], not UTF-8, not a [`SessionRecord`] (an unknown
//! field included), or has `ended_at < started_at`.
//!
//! [`prune`] drops the records with `wall − ended_at > MAX_AGE_SECS` (saturating: an end in the
//! future is age 0; exactly 90 days stays), then keeps the last [`MAX_RECORDS`] in file order.

use std::io;

use serde::{Deserialize, Serialize};

use super::SessionRecord;

/// The file's name in the Agent's data directory.
pub const HISTORY_FILE_NAME: &str = "history.jsonl";
/// The temporary file a save writes before its rename.
pub const HISTORY_TEMP_FILE_NAME: &str = ".history.jsonl.tmp";
/// The longest line read, in bytes (without its `\n`).
pub const MAX_LINE_BYTES: usize = 4096;
/// The most records kept.
pub const MAX_RECORDS: usize = 200;
/// The oldest record kept, in seconds since its end (90 days).
pub const MAX_AGE_SECS: u64 = 90 * 86_400;
/// The largest file read, in bytes (201 lines of at most 4096 bytes and their newlines fit).
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

const VERSION: u32 = 1;

/// Why the file was not read or written (closed list); carries no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HistoryError {
    /// The file is larger than [`MAX_FILE_BYTES`].
    #[error("the history file is too large")]
    TooLarge,
    /// The path is not a regular file (a symlink, directory, FIFO, …).
    #[error("the history file is not a regular file")]
    NotRegularFile,
    /// The header names another version.
    #[error("the history file has version {0}")]
    UnknownVersion(u32),
    /// An I/O error of this kind.
    #[error("the history file could not be read or written ({0:?})")]
    Io(io::ErrorKind),
}

impl HistoryError {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::NotRegularFile => "not_regular_file",
            Self::UnknownVersion(_) => "unknown_version",
            Self::Io(_) => "io",
        }
    }
}

/// What [`decode`] read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decoded {
    /// The records, in file order.
    pub records: Vec<SessionRecord>,
    /// The lines skipped (module docs).
    pub skipped: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: u32,
}

/// One line as a record, or `None` (module docs).
fn record_of(line: &[u8]) -> Option<SessionRecord> {
    if line.len() > MAX_LINE_BYTES {
        return None;
    }
    let text = std::str::from_utf8(line).ok()?;
    let r: SessionRecord = serde_json::from_str(text).ok()?;
    (r.ended_at >= r.started_at).then_some(r)
}

/// Reads the file's bytes (module docs).
///
/// # Errors
/// [`HistoryError::UnknownVersion`] for a header of another version.
pub fn decode(bytes: &[u8]) -> Result<Decoded, HistoryError> {
    let mut out = Decoded::default();
    let mut first = true;
    for line in bytes.split(|b| *b == b'\n') {
        if line.is_empty() {
            continue;
        }
        if std::mem::take(&mut first) {
            let header = (line.len() <= MAX_LINE_BYTES)
                .then(|| std::str::from_utf8(line).ok())
                .flatten()
                .and_then(|t| serde_json::from_str::<Header>(t).ok());
            match header {
                Some(Header { version: VERSION }) => continue,
                Some(Header { version }) => return Err(HistoryError::UnknownVersion(version)),
                None => {
                    // The missing header counts once; the line itself is read as a record.
                    out.skipped = out.skipped.saturating_add(1);
                    if let Some(r) = record_of(line) {
                        out.records.push(r);
                    }
                    continue;
                }
            }
        }
        match record_of(line) {
            Some(r) => out.records.push(r),
            None => out.skipped = out.skipped.saturating_add(1),
        }
    }
    Ok(out)
}

/// The file's text for `records`: the header, then one line each.
#[must_use]
pub fn encode(records: &[SessionRecord]) -> String {
    let mut text = String::from("{\"version\":1}\n");
    for r in records {
        // A record of numbers and closed enums always serializes.
        if let Ok(line) = serde_json::to_string(r) {
            text.push_str(&line);
            text.push('\n');
        }
    }
    text
}

/// `records` pruned at wall time `wall` (module docs), and how many were removed.
#[must_use]
pub fn prune(records: Vec<SessionRecord>, wall: u64) -> (Vec<SessionRecord>, usize) {
    let before = records.len();
    let mut kept: Vec<SessionRecord> = records
        .into_iter()
        .filter(|r| wall.saturating_sub(r.ended_at) <= MAX_AGE_SECS)
        .collect();
    if kept.len() > MAX_RECORDS {
        kept.drain(..kept.len() - MAX_RECORDS);
    }
    let removed = before - kept.len();
    (kept, removed)
}

/// The indexes of `records` newest first: `ended_at` descending, ties by file position
/// descending.
#[must_use]
pub fn newest_first(records: &[SessionRecord]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..records.len()).collect();
    idx.sort_by(|a, b| {
        records[*b]
            .ended_at
            .cmp(&records[*a].ended_at)
            .then(b.cmp(a))
    });
    idx
}
