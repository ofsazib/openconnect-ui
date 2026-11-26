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

    /// Helper socket path (absolute, at most 103 bytes) for --ping-helper, and in debug builds
    /// for the menu-bar app too (release builds refuse it without --ping-helper); default
    /// /var/run/<bundle id>/helper.sock.
    #[arg(long)]
    pub socket: Option<SocketPath>,

    /// Deadline for --ping-helper in milliseconds, 50..=60000 (test-only: tests use it to shorten the deadline).
    #[arg(long, hide = true, requires = "ping_helper", default_value_t = DEFAULT_TIMEOUT_MS, value_parser = clap::value_parser!(u64).range(50..=60_000))]
    pub timeout_ms: u64,

    /// Test-only: quit through the menu-event path as soon as the menu-bar item exists.
    #[arg(long, hide = true, conflicts_with = "ping_helper")]
    pub self_test_quit: bool,

    /// `make perf`: quit through the menu-event path (as a click on "Quit" does) this many
    /// seconds, 1..=3600, after start.
    #[arg(long, hide = true, conflicts_with_all = ["ping_helper", "self_test_quit"], value_parser = clap::value_parser!(u64).range(1..=3600))]
    pub perf_quit_after_secs: Option<u64>,

    /// Lowest level written to the log: trace, debug, info, warn or error (default info; the
    /// `RUST_LOG` environment variable is ignored).
    #[arg(long, default_value = "info", value_parser = log_level_parser())]
    pub log_level: LogLevel,
}

/// `--log-level`'s parser: exactly the names in [`LOG_LEVEL_NAMES`], letter case included.
fn log_level_parser() -> impl TypedValueParser<Value = LogLevel> {
    PossibleValuesParser::new(LOG_LEVEL_NAMES).try_map(|s| s.parse::<LogLevel>())
}

/// The `--socket` rule (task 009 Guard 6): in a release build (`release == true`), `--socket`
/// without `--ping-helper` is refused with clap's `MissingRequiredArgument` error (exit 2), so a
/// release menu-bar app sends the Keychain password only to the production socket. Every other
/// combination passes. `main` calls it with `!cfg!(debug_assertions)` right after parsing,
/// before anything connects.
///
/// # Errors
/// The clap error above.
pub fn check_socket_flag(cli: &Cli, release: bool) -> Result<(), clap::Error> {
    if release && cli.socket.is_some() && !cli.ping_helper {
        let mut cmd = <Cli as clap::CommandFactory>::command();
        return Err(cmd.error(
            clap::error::ErrorKind::MissingRequiredArgument,
            "--socket requires --ping-helper in release builds",
        ));
    }
    Ok(())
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

    /// The `--perf-quit-after-secs` delay, when given.
    #[must_use]
    pub fn quit_after(&self) -> Option<Duration> {
        self.perf_quit_after_secs.map(Duration::from_secs)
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
        let ok: [&[&str]; 5] = [
            &["agent", "--socket", "/tmp/a.sock"],
            &["agent", "--ping-helper", "--socket", "/tmp/a.sock"],
            &["agent", "--ping-helper", "--timeout-ms", "50"],
            &["agent", "--ping-helper", "--timeout-ms", "60000"],
            &["agent", "--self-test-quit"],
        ];
        for args in ok {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
        let bad: [&[&str]; 7] = [
            &["agent", "--socket", "a.sock"],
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

    /// T44 (task 009 F9): the release `--socket` rule, both values of `release`, in the debug
    /// suite.
    #[test]
    fn socket_flag_check_by_build() {
        let parse = |args: &[&str]| Cli::try_parse_from(args).unwrap();
        let alone = parse(&["agent", "--socket", "/tmp/a.sock"]);
        let err = check_socket_flag(&alone, true).unwrap_err();
        assert_eq!(err.exit_code(), 2);
        assert_eq!(err.kind(), clap::error::ErrorKind::MissingRequiredArgument);
        assert!(check_socket_flag(&alone, false).is_ok());
        let ping = parse(&["agent", "--ping-helper", "--socket", "/tmp/a.sock"]);
        assert!(check_socket_flag(&ping, true).is_ok());
        assert!(check_socket_flag(&ping, false).is_ok());
        for args in [
            &["agent"][..],
            &["agent", "--self-test-quit"],
            &["agent", "--ping-helper"],
        ] {
            let cli = parse(args);
            assert!(check_socket_flag(&cli, true).is_ok(), "{args:?}");
            assert!(check_socket_flag(&cli, false).is_ok(), "{args:?}");
        }
    }

    /// Task 017 G9: `--perf-quit-after-secs` takes 1..=3600 and only in menu-bar mode.
    #[test]
    fn perf_quit_after_values() {
        assert_eq!(Cli::try_parse_from(["agent"]).unwrap().quit_after(), None);
        for (value, secs) in [("1", 1), ("3600", 3600)] {
            let cli = Cli::try_parse_from(["agent", "--perf-quit-after-secs", value]).unwrap();
            assert_eq!(cli.quit_after(), Some(Duration::from_secs(secs)));
        }
        for bad in ["0", "3601", "x", "", "-1", "1.5"] {
            let err = Cli::try_parse_from(["agent", "--perf-quit-after-secs", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad:?}");
            assert!(
                matches!(
                    err.kind(),
                    clap::error::ErrorKind::ValueValidation
                        | clap::error::ErrorKind::InvalidValue
                        | clap::error::ErrorKind::UnknownArgument
                ),
                "{bad:?}: {:?}",
                err.kind()
            );
        }
        for other in ["--ping-helper", "--self-test-quit"] {
            let err =
                Cli::try_parse_from(["agent", "--perf-quit-after-secs", "5", other]).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{other}"
            );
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
