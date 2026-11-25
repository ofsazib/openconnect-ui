//! The Agent's command-line flags. clap refuses an unknown flag or a value outside each flag's
//! type or range with exit status 2, before any connect.

use std::time::Duration;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use ocui_core::ipc::SocketPath;
use ocui_core::logging::{LOG_LEVEL_NAMES, LogLevel};

/// Default deadline for `--ping-helper`, in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 5000;

/// `agent` flags. With no flag it runs the menu-bar app.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "agent",
    version,
    about = "OpenConnect UI Agent: the menu-bar app"
)]
pub struct Cli {
    /// Connect to the Helper, send Hello + Ping, print its version and exit.
    #[arg(long)]
    pub ping_helper: bool,

    /// Helper socket path for --ping-helper (absolute, at most 103 bytes); default
    /// /var/run/<bundle id>/helper.sock.
    #[arg(long, requires = "ping_helper")]
    pub socket: Option<SocketPath>,

    /// Deadline for --ping-helper in milliseconds, 50..=60000 (test-only: tests use it to shorten the deadline).
    #[arg(long, hide = true, requires = "ping_helper", default_value_t = DEFAULT_TIMEOUT_MS, value_parser = clap::value_parser!(u64).range(50..=60_000))]
    pub timeout_ms: u64,

    /// Test-only: quit through the menu-event path as soon as the menu-bar item exists.
    #[arg(long, hide = true, conflicts_with = "ping_helper")]
    pub self_test_quit: bool,

    /// Lowest level written to the log: trace, debug, info, warn or error (default info; the
    /// `RUST_LOG` environment variable is ignored).
    #[arg(long, default_value = "info", value_parser = log_level_parser())]
    pub log_level: LogLevel,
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

    /// The `--ping-helper` deadline.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_run_the_tray() {
        let cli = Cli::try_parse_from(["agent"]).unwrap();
        assert!(!cli.ping_helper && !cli.self_test_quit);
        assert_eq!(cli.socket(), SocketPath::production());
        assert_eq!(cli.timeout(), Duration::from_secs(5));
    }

    #[test]
    fn flag_combinations() {
        let ok: [&[&str]; 4] = [
            &["agent", "--ping-helper", "--socket", "/tmp/a.sock"],
            &["agent", "--ping-helper", "--timeout-ms", "50"],
            &["agent", "--ping-helper", "--timeout-ms", "60000"],
            &["agent", "--self-test-quit"],
        ];
        for args in ok {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
        let bad: [&[&str]; 7] = [
            &["agent", "--socket", "/tmp/a.sock"],
            &["agent", "--ping-helper", "--socket", "a.sock"],
            &["agent", "--ping-helper", "--timeout-ms", "49"],
            &["agent", "--ping-helper", "--timeout-ms", "60001"],
            &["agent", "--ping-helper", "--self-test-quit"],
            &["agent", "--TestOnlyFlagXyz"],
            &["agent", "--timeout-ms", "100"],
        ];
        for args in bad {
            assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn log_level_values() {
        assert_eq!(
            Cli::try_parse_from(["agent"]).unwrap().log_level,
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
            let cli = Cli::try_parse_from(["agent", "--log-level", name]).unwrap();
            assert_eq!(cli.log_level, level);
        }
        for bad in [
            "INFO", "Info", "verbose", "warning", "info ", " info", "off", "0", "",
        ] {
            let err = Cli::try_parse_from(["agent", "--log-level", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad:?}");
        }
    }
}
