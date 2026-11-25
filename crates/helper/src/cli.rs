//! The Helper's command-line flags. clap refuses an unknown flag or a value outside each flag's
//! type or range with exit status 2, before any socket work.

use std::time::Duration;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use ocui_core::ipc::SocketPath;
use ocui_core::logging::{LOG_LEVEL_NAMES, LogLevel};

/// Default per-frame read deadline, in milliseconds.
pub const DEFAULT_READ_TIMEOUT_MS: u64 = 5000;

/// `helper` flags.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "helper",
    version,
    about = "OpenConnect UI Helper: answers the Agent over a Unix socket"
)]
pub struct Cli {
    /// Socket path (absolute, at most 103 bytes); default /var/run/<bundle id>/helper.sock, whose
    /// directory the Helper creates or checks at start (owned by its effective uid, mode 0755); the
    /// directory of a path given here is neither created, checked nor changed.
    #[arg(long)]
    pub socket: Option<SocketPath>,

    /// The only UID allowed to connect; default the console user (owner of /dev/console).
    #[arg(long)]
    pub allowed_uid: Option<u32>,

    /// Per-frame read deadline in milliseconds, 50..=60000 (test-only: tests use it to shorten the deadline).
    #[arg(long, hide = true, default_value_t = DEFAULT_READ_TIMEOUT_MS, value_parser = clap::value_parser!(u64).range(50..=60_000))]
    pub read_timeout_ms: u64,

    /// Debug builds only (test-only): verify `<dir>/openconnect` and `<dir>/vpnc-script` instead
    /// of the production pins, with the Helper's own euid as the required owner. Absent from
    /// release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = absolute_dir)]
    pub test_openconnect_dir: Option<std::path::PathBuf>,

    /// Lowest level written to the log: trace, debug, info, warn or error (default info; the
    /// `RUST_LOG` environment variable is ignored).
    #[arg(long, default_value = "info", value_parser = log_level_parser())]
    pub log_level: LogLevel,
}

/// `--test-openconnect-dir`'s parser: an absolute path.
#[cfg(debug_assertions)]
fn absolute_dir(s: &str) -> Result<std::path::PathBuf, String> {
    let p = std::path::PathBuf::from(s);
    if p.is_absolute() {
        Ok(p)
    } else {
        Err("must be an absolute path".to_owned())
    }
}

/// `--log-level`'s parser: exactly the names in [`LOG_LEVEL_NAMES`], letter case included.
fn log_level_parser() -> impl TypedValueParser<Value = LogLevel> {
    PossibleValuesParser::new(LOG_LEVEL_NAMES).try_map(|s| s.parse::<LogLevel>())
}

impl Cli {
    /// The socket path: the flag, else the production path.
    #[must_use]
    pub fn socket(&self) -> SocketPath {
        self.socket.clone().unwrap_or_else(SocketPath::production)
    }

    /// The per-frame read deadline.
    #[must_use]
    pub fn read_timeout(&self) -> Duration {
        Duration::from_millis(self.read_timeout_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T53: `--test-openconnect-dir` takes an absolute path only (debug builds).
    #[test]
    fn test_openconnect_dir_is_absolute() {
        let cli = Cli::try_parse_from(["helper", "--test-openconnect-dir", "/tmp/pins"]).unwrap();
        assert_eq!(
            cli.test_openconnect_dir,
            Some(std::path::PathBuf::from("/tmp/pins"))
        );
        for bad in ["pins", "./pins", ""] {
            let err = Cli::try_parse_from(["helper", "--test-openconnect-dir", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad}");
        }
        assert_eq!(
            Cli::try_parse_from(["helper"])
                .unwrap()
                .test_openconnect_dir,
            None
        );
    }

    #[test]
    fn defaults() {
        let cli = Cli::try_parse_from(["helper"]).unwrap();
        assert_eq!(cli.socket(), SocketPath::production());
        assert_eq!(cli.allowed_uid, None);
        assert_eq!(cli.read_timeout(), Duration::from_secs(5));
    }

    #[test]
    fn bounds_of_read_timeout() {
        for ok in ["50", "60000"] {
            assert!(
                Cli::try_parse_from(["helper", "--read-timeout-ms", ok]).is_ok(),
                "{ok}"
            );
        }
        for bad in ["49", "60001", "abc", ""] {
            assert!(
                Cli::try_parse_from(["helper", "--read-timeout-ms", bad]).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn log_level_values() {
        assert_eq!(
            Cli::try_parse_from(["helper"]).unwrap().log_level,
            LogLevel::Info
        );
        let want = [
            LogLevel::Trace,
            LogLevel::Debug,
            LogLevel::Info,
            LogLevel::Warn,
            LogLevel::Error,
        ];
        for (name, level) in LOG_LEVEL_NAMES.iter().zip(want) {
            let cli = Cli::try_parse_from(["helper", "--log-level", name]).unwrap();
            assert_eq!(cli.log_level, level);
        }
        for bad in [
            "INFO", "Info", "verbose", "warning", "info ", " info", "off", "0", "",
        ] {
            let err = Cli::try_parse_from(["helper", "--log-level", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad:?}");
        }
    }
}
