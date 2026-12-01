//! How an `osascript` run ended (task 029, guard G5): the outcome holds only a number, never
//! stderr text.
//!
//! Closed mapping: exit `0` → `Done`; otherwise the last non-empty line of the last
//! [`MAX_STDERR`] bytes of stderr, when it ends in `(<n>)` with `n` an optional `-` and digits
//! that fit an `i32`: `-128` (the user cancelled the prompt) → `Cancelled`, any other `n` →
//! `Failed(n)` (`do shell script` reports the script's exit status as `n`); no such number →
//! `Failed(<osascript's exit status>)`, or `Failed(-1)` when it ended on a signal.

use super::{FailCode, InstallOutcome};

/// How many trailing stderr bytes are read.
pub const MAX_STDERR: usize = 64 * 1024;

/// The `AppleScript` error number of a cancelled prompt.
pub const USER_CANCELED: i32 = -128;

/// The trailing `(<n>)` of `line`.
fn trailing_number(line: &str) -> Option<i32> {
    let inner = line.strip_suffix(')')?;
    let start = inner.rfind('(')?;
    let n = &inner[start + 1..];
    let digits = n.strip_prefix('-').unwrap_or(n);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// The outcome of an `osascript` run that exited with `exit` (`None`: a signal) and wrote
/// `stderr` (module docs).
#[must_use]
pub fn map_outcome(exit: Option<i32>, stderr: &[u8]) -> InstallOutcome {
    if exit == Some(0) {
        return InstallOutcome::Done;
    }
    let tail = &stderr[stderr.len().saturating_sub(MAX_STDERR)..];
    let text = String::from_utf8_lossy(tail);
    let number = text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .and_then(trailing_number);
    match number {
        Some(USER_CANCELED) => InstallOutcome::Cancelled,
        Some(n) => InstallOutcome::Failed(FailCode(n)),
        None => InstallOutcome::Failed(FailCode(exit.unwrap_or(-1))),
    }
}
