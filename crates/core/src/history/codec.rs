//! `history.jsonl`'s text (task 027): a header line `{"version":1}`, then one compact JSON
//! [`SessionRecord`] per line, each line ending in `\n`.
//!
//! [`decode`] (closed rules): lines are split on `\n`; empty lines are ignored and not counted.
//! The first non-empty line passes in exactly two shapes (closed list):
//!
//! | first line | result |
//! | --- | --- |
//! | exactly the version 1 header: a JSON object whose only key is `version`, whose value is the integer `1` | read on |
//! | a valid [`SessionRecord`] (the header is missing) | read as a record; the missing header counts as one skipped line |
//! | anything else (another version or value type, an extra key, not JSON, not UTF-8, over the line cap) | the whole file is refused: [`HistoryError::UnknownHeader`] (nothing read, so nothing written) |
//!
//! Every other line is skipped and counted when it is over [`MAX_LINE_BYTES`], not UTF-8, not a
//! [`SessionRecord`] (an unknown field included), or has `ended_at < started_at`.
//!
//! [`prune`] drops the records with `wall − ended_at > MAX_AGE_SECS` (saturating: an end in the
//! future is age 0; exactly 90 days stays), then keeps the last [`MAX_RECORDS`] in file order.

use std::io;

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

/// Why the file was not read or written (closed list); carries no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HistoryError {
    /// The file is larger than [`MAX_FILE_BYTES`].
    #[error("the history file is too large")]
    TooLarge,
    /// The path is not a regular file (a symlink, directory, FIFO, …).
    #[error("the history file is not a regular file")]
    NotRegularFile,
    /// The first line is neither the version 1 header nor a record (another version, or a
    /// header this Agent can't read).
    #[error("the history file has an unknown header")]
    UnknownHeader,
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
            Self::UnknownHeader => "unknown_header",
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

/// Whether `line` is exactly the version 1 header: a JSON object with the one key `version`
/// whose value is the integer 1 (`1.0`, `"1"` and any other key are not).
fn is_v1_header(line: &[u8]) -> bool {
    if line.len() > MAX_LINE_BYTES {
        return false;
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(line)
    else {
        return false;
    };
    map.len() == 1 && map.get("version").and_then(serde_json::Value::as_u64) == Some(1)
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
/// [`HistoryError::UnknownHeader`] for a first line outside the module's closed list.
pub fn decode(bytes: &[u8]) -> Result<Decoded, HistoryError> {
    let mut out = Decoded::default();
    let mut first = true;
    for line in bytes.split(|b| *b == b'\n') {
        if line.is_empty() {
            continue;
        }
        if std::mem::take(&mut first) {
            if is_v1_header(line) {
                continue;
            }
            // The default branch refuses: only a record may stand in for the missing header.
            let Some(r) = record_of(line) else {
                return Err(HistoryError::UnknownHeader);
            };
            out.skipped = out.skipped.saturating_add(1);
            out.records.push(r);
            continue;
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
