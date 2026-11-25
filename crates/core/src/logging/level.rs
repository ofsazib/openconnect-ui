//! The log level set by `--log-level`.

use std::fmt;
use std::str::FromStr;

use tracing_subscriber::filter::LevelFilter;

/// The lowest level written: events at this level or above are logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogLevel {
    /// Every event.
    Trace,
    /// Debug and above.
    Debug,
    /// Info and above (the default).
    #[default]
    Info,
    /// Warn and error.
    Warn,
    /// Error only.
    Error,
}

/// The names [`LogLevel::from_str`] accepts, in order (the closed list).
pub const LOG_LEVEL_NAMES: [&str; 5] = ["trace", "debug", "info", "warn", "error"];

/// A string that is not one of [`LOG_LEVEL_NAMES`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the log level must be one of trace, debug, info, warn, error")]
pub struct UnknownLogLevel;

impl FromStr for LogLevel {
    type Err = UnknownLogLevel;

    /// Accepts exactly the lower-case names in [`LOG_LEVEL_NAMES`]; any other string, including
    /// another letter case or surrounding spaces, is refused.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "trace" => Ok(LogLevel::Trace),
            "debug" => Ok(LogLevel::Debug),
            "info" => Ok(LogLevel::Info),
            "warn" => Ok(LogLevel::Warn),
            "error" => Ok(LogLevel::Error),
            _ => Err(UnknownLogLevel),
        }
    }
}

impl LogLevel {
    /// The subscriber filter for this level.
    #[must_use]
    pub fn filter(self) -> LevelFilter {
        match self {
            LogLevel::Trace => LevelFilter::TRACE,
            LogLevel::Debug => LevelFilter::DEBUG,
            LogLevel::Info => LevelFilter::INFO,
            LogLevel::Warn => LevelFilter::WARN,
            LogLevel::Error => LevelFilter::ERROR,
        }
    }

    fn name(self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_str_accepts_exactly_five_names() {
        let want = [
            LogLevel::Trace,
            LogLevel::Debug,
            LogLevel::Info,
            LogLevel::Warn,
            LogLevel::Error,
        ];
        for (name, level) in LOG_LEVEL_NAMES.iter().zip(want) {
            assert_eq!(name.parse::<LogLevel>(), Ok(level));
            assert_eq!(level.to_string(), *name);
        }
        assert_eq!(LogLevel::default(), LogLevel::Info);
        for bad in [
            "INFO", "Info", "verbose", "warning", "info ", " info", "off", "0", "", "fatal",
        ] {
            assert_eq!(bad.parse::<LogLevel>(), Err(UnknownLogLevel), "{bad:?}");
        }
    }

    #[test]
    fn filter_matches_level() {
        assert_eq!(LogLevel::Trace.filter(), LevelFilter::TRACE);
        assert_eq!(LogLevel::Debug.filter(), LevelFilter::DEBUG);
        assert_eq!(LogLevel::Info.filter(), LevelFilter::INFO);
        assert_eq!(LogLevel::Warn.filter(), LevelFilter::WARN);
        assert_eq!(LogLevel::Error.filter(), LevelFilter::ERROR);
    }
}
