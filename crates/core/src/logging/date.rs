//! UTC calendar dates for log file names (`YYYY-MM-DD`), without a date-time dependency.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

const SECS_PER_DAY: u64 = 86_400;

/// A proleptic Gregorian calendar date from year 0 to 9999 (four-digit years, the range
/// [`Date::parse_strict`] reads).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    /// The UTC date of `t`; a time before 1970-01-01 gives 1970-01-01.
    #[must_use]
    pub fn from_system_time(t: SystemTime) -> Date {
        let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Date::from_unix_days(secs / SECS_PER_DAY)
    }

    /// The date `days` days after 1970-01-01, capped at 9999-12-31 (Howard Hinnant's
    /// `civil_from_days`).
    #[must_use]
    pub fn from_unix_days(days: u64) -> Date {
        // 9999-12-31 is day 2_932_896.
        let days = days.min(2_932_896);
        let z = days + 719_468;
        let era = z / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + u64::from(month <= 2);
        Date {
            year: u16::try_from(year).unwrap_or(9999),
            month: u8::try_from(month).unwrap_or(12),
            day: u8::try_from(day).unwrap_or(31),
        }
    }

    /// Reads exactly `YYYY-MM-DD` (ASCII digits, `-` separators) naming a real calendar date;
    /// `None` for anything else (other lengths, signs, a month outside 1..=12, a day past the
    /// month's last, such as `2023-02-29`).
    #[must_use]
    pub fn parse_strict(s: &str) -> Option<Date> {
        let b = s.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let num = |range: std::ops::Range<usize>| -> Option<u16> {
            b[range].iter().try_fold(0u16, |acc, &c| {
                c.is_ascii_digit().then(|| acc * 10 + u16::from(c - b'0'))
            })
        };
        let year = num(0..4)?;
        let month = u8::try_from(num(5..7)?).ok()?;
        let day = u8::try_from(num(8..10)?).ok()?;
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return None;
        }
        Some(Date { year, month, day })
    }
}

fn is_leap(year: u16) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::time::Duration;

    #[test]
    fn known_days() {
        assert_eq!(Date::from_unix_days(0).to_string(), "1970-01-01");
        assert_eq!(Date::from_unix_days(19_782).to_string(), "2024-02-29");
        assert_eq!(Date::from_unix_days(20_417).to_string(), "2025-11-25");
        assert_eq!(Date::from_unix_days(u64::MAX).to_string(), "9999-12-31");
        let t = UNIX_EPOCH + Duration::from_secs(20_417 * SECS_PER_DAY + 86_399);
        assert_eq!(Date::from_system_time(t).to_string(), "2025-11-25");
        let t = UNIX_EPOCH + Duration::from_secs(20_418 * SECS_PER_DAY);
        assert_eq!(Date::from_system_time(t).to_string(), "2025-11-26");
        let before = UNIX_EPOCH - Duration::from_secs(5);
        assert_eq!(Date::from_system_time(before).to_string(), "1970-01-01");
    }

    #[test]
    fn parse_strict_table() {
        for ok in [
            "2024-02-29",
            "2026-11-25",
            "2000-02-29",
            "0000-01-01",
            "9999-12-31",
        ] {
            assert_eq!(
                Date::parse_strict(ok).map(|d| d.to_string()).as_deref(),
                Some(ok)
            );
        }
        for bad in [
            "2023-02-29",
            "1900-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-04-31",
            "2026-01-00",
            "2026-1-01",
            "+2026-01-01",
            "2026-01-01x",
            "2026/01/01",
            "２０２６-01-01",
            "",
            "notadate",
        ] {
            assert_eq!(Date::parse_strict(bad), None, "{bad}");
        }
    }

    proptest! {
        #[test]
        fn proptest_round_trip(days in 0u64..=200_000) {
            let d = Date::from_unix_days(days);
            prop_assert_eq!(Date::parse_strict(&d.to_string()), Some(d));
            prop_assert!(Date::from_unix_days(days + 1) > d);
        }
    }
}
