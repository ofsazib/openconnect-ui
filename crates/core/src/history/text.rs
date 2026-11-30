//! The History table's texts (task 027, D7 of its plan).
//!
//! | column | text |
//! | --- | --- |
//! | Start | local `YYYY-MM-DD HH:MM` ([`start_text`]: the Unix time plus the zone's offset) |
//! | Duration | `<s>s` below 60 s, `<m>m` below 1 h, else `<h>h <m>m` ([`duration_text`]) |
//! | End | `Disconnected`, `Dropped`, `Reconnected`, `Gave up: <reason>`, `Suspended`, `Agent quit` ([`end_text`]) |

use super::EndKind;
use crate::logging::Date;

const SECS_PER_DAY: u64 = 86_400;

/// `unix` shown in a zone `offset_secs` from UTC, as `YYYY-MM-DD HH:MM` (a local time before
/// 1970 shows 1970-01-01 00:00).
#[must_use]
pub fn start_text(unix: u64, offset_secs: i32) -> String {
    let local = if offset_secs >= 0 {
        unix.saturating_add(u64::from(offset_secs.unsigned_abs()))
    } else {
        unix.saturating_sub(u64::from(offset_secs.unsigned_abs()))
    };
    let date = Date::from_unix_days(local / SECS_PER_DAY);
    let secs = local % SECS_PER_DAY;
    format!("{date} {:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// A duration of `secs` seconds (module table).
#[must_use]
pub fn duration_text(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h {}m", secs / 3600, secs % 3600 / 60)
    }
}

/// The End column (module table).
#[must_use]
pub fn end_text(end: EndKind) -> String {
    match end {
        EndKind::Disconnected => "Disconnected".to_owned(),
        EndKind::Dropped => "Dropped".to_owned(),
        EndKind::Reconnected => "Reconnected".to_owned(),
        EndKind::GaveUp { reason } => format!("Gave up: {}", reason.reason().text()),
        EndKind::Suspended => "Suspended".to_owned(),
        EndKind::AgentQuit => "Agent quit".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::GiveUpKind;

    /// T53 (D7): the table texts.
    #[test]
    fn texts() {
        assert_eq!(start_text(0, 0), "1970-01-01 00:00");
        assert_eq!(start_text(0, 3600), "1970-01-01 01:00");
        assert_eq!(start_text(0, -18_000), "1970-01-01 00:00");
        assert_eq!(start_text(1_700_000_000, 0), "2023-11-14 22:13");
        assert_eq!(start_text(1_700_000_000, -18_000), "2023-11-14 17:13");
        assert_eq!(start_text(1_700_000_000, 20_700), "2023-11-15 03:58");
        for (s, t) in [
            (0, "0s"),
            (59, "59s"),
            (60, "1m"),
            (3599, "59m"),
            (3600, "1h 0m"),
            (5000, "1h 23m"),
        ] {
            assert_eq!(duration_text(s), t);
        }
        assert_eq!(end_text(EndKind::Disconnected), "Disconnected");
        assert_eq!(end_text(EndKind::Dropped), "Dropped");
        assert_eq!(end_text(EndKind::Reconnected), "Reconnected");
        assert_eq!(
            end_text(EndKind::GaveUp {
                reason: GiveUpKind::SignInNeeded
            }),
            "Gave up: sign-in needed"
        );
        assert_eq!(
            end_text(EndKind::GaveUp {
                reason: GiveUpKind::BudgetExceeded
            }),
            format!(
                "Gave up: {}",
                crate::reconnect::GiveUpReason::BudgetExceeded.text()
            )
        );
        assert_eq!(end_text(EndKind::Suspended), "Suspended");
        assert_eq!(end_text(EndKind::AgentQuit), "Agent quit");
    }
}
