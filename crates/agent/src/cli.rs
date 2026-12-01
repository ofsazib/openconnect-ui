//! The Agent's command-line flags. clap refuses an unknown flag or a value outside each flag's
//! type or range with exit status 2, before any connect.

use std::time::Duration;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use ocui_core::control::ActivateTarget;
use ocui_core::logging::{LOG_LEVEL_NAMES, LogLevel};

/// Default deadline for `--ping-helper`, in milliseconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 5000;

/// `agent` flags. With no flag it runs the menu-bar app.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each bool is one independent clap flag"
)]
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

    /// Debug builds only (test-only, task 030.01): reach the Helper on this Mach service name (1
    /// to 128 characters of A-Z, a-z, 0-9, '.' and '-'; a per-user lookup) instead of the
    /// installed Helper's `<bundle id>.helper` (a system-domain lookup). Absent from release
    /// builds, so a release Agent talks only to the installed Helper.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true)]
    pub test_mach_service: Option<ocui_core::ipc::MachServiceName>,

    /// Deadline for --ping-helper in milliseconds, 50..=60000 (test-only: tests use it to shorten the deadline).
    #[arg(long, hide = true, requires = "ping_helper", default_value_t = DEFAULT_TIMEOUT_MS, value_parser = clap::value_parser!(u64).range(50..=60_000))]
    pub timeout_ms: u64,

    /// Bring the Settings window forward: in the running Agent when one holds the lock (instead of
    /// its popover), else in this one at start (task 037).
    #[arg(long, conflicts_with = "ping_helper")]
    pub settings: bool,

    /// Test-only: quit through the menu-event path as soon as the menu-bar item exists.
    #[arg(long, hide = true, conflicts_with = "ping_helper")]
    pub self_test_quit: bool,

    /// Test-only (task 043.01): once the menu-bar item exists, print `tray-ready`, open the
    /// popover through two `Activate { Menu }` messages, then 1 s later print `popover-closed` or
    /// `popover-open visible-area=<yes|no|unknown>` and quit through the menu-event path.
    #[arg(long, hide = true, conflicts_with_all = ["ping_helper", "perf_quit_after_secs"])]
    pub self_test_popover: bool,

    /// Test-only (task 043.02): once the menu-bar item exists, print `tray-ready`; at its one
    /// place check (500 ms after it is made) print `tray-place on-bar=<yes|no|unknown>` (its rect
    /// in a menu-bar band, outside every band, no rect), then quit through the menu-event path.
    #[arg(long, hide = true, conflicts_with_all = ["ping_helper", "perf_quit_after_secs", "self_test_quit", "self_test_popover"])]
    pub self_test_tray_place: bool,

    /// Test-only, `test-connector` builds only (task 043.01): the menu-bar item's build returns
    /// an error, so the Agent logs `tray_failed` and exits 1. Absent from `make build` and
    /// `make bundle` builds.
    #[cfg(feature = "test-connector")]
    #[arg(long, hide = true, conflicts_with = "ping_helper")]
    pub test_tray_fail: bool,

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

impl Cli {
    /// `--test-mach-service` (debug builds; always `None` in release builds).
    #[must_use]
    pub fn test_mach_service(&self) -> Option<&ocui_core::ipc::MachServiceName> {
        #[cfg(debug_assertions)]
        return self.test_mach_service.as_ref();
        #[cfg(not(debug_assertions))]
        None
    }

    /// The `--ping-helper` deadline.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }

    /// What a hand-over to a running Agent brings forward: `Settings` with `--settings`, else
    /// `Menu` (task 037).
    #[must_use]
    pub const fn activate_target(&self) -> ActivateTarget {
        if self.settings {
            ActivateTarget::Settings
        } else {
            ActivateTarget::Menu
        }
    }

    /// What this Agent brings forward at start when it holds the lock: `Some(Settings)` with
    /// `--settings`, else nothing (task 037).
    #[must_use]
    pub const fn start_activation(&self) -> Option<ActivateTarget> {
        if self.settings {
            Some(ActivateTarget::Settings)
        } else {
            None
        }
    }

    /// `--test-tray-fail` (`test-connector` builds; always `false` in other builds).
    #[must_use]
    pub const fn test_tray_fail(&self) -> bool {
        #[cfg(feature = "test-connector")]
        return self.test_tray_fail;
        #[cfg(not(feature = "test-connector"))]
        false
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
        assert_eq!(cli.test_mach_service(), None);
        assert_eq!(cli.timeout(), Duration::from_secs(5));
    }

    #[test]
    fn flag_combinations() {
        let ok: [&[&str]; 5] = [
            &["agent", "--ping-helper", "--timeout-ms", "50"],
            &["agent", "--ping-helper", "--timeout-ms", "60000"],
            &["agent", "--self-test-quit"],
            &["agent", "--settings"],
            &["agent", "--settings", "--self-test-quit"],
        ];
        for args in ok {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
        let bad: [&[&str]; 5] = [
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

    /// T18 (AC 5, task 030.01): `--socket` is gone (exit 2) in every build, with or without
    /// `--ping-helper`; task 009 Guard 6 now holds by construction.
    #[test]
    fn socket_flag_is_gone() {
        for args in [
            &["agent", "--socket", "/tmp/a.sock"][..],
            &["agent", "--ping-helper", "--socket", "/tmp/a.sock"],
        ] {
            let err = Cli::try_parse_from(args).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{args:?}");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{args:?}"
            );
        }
    }

    /// T18 (task 030.01): `--test-mach-service` parses in a debug build (both sides of its
    /// bounds) and is an unknown flag (exit 2) in a release build
    /// (`cargo test --release -p agent --lib cli::`).
    #[test]
    fn test_mach_service_only_in_debug() {
        let parsed = Cli::try_parse_from(["agent", "--test-mach-service", "a.b-c"]);
        assert_eq!(parsed.is_ok(), cfg!(debug_assertions));
        if let Ok(cli) = parsed {
            assert_eq!(cli.test_mach_service().unwrap().as_str(), "a.b-c");
        } else if let Err(e) = parsed {
            assert_eq!(e.exit_code(), 2);
        }
        let max = "a".repeat(128);
        assert_eq!(
            Cli::try_parse_from(["agent", "--test-mach-service", &max]).is_ok(),
            cfg!(debug_assertions)
        );
        for bad in ["", "a/b", &"a".repeat(129)[..]] {
            let err = Cli::try_parse_from(["agent", "--test-mach-service", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad:?}");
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

    /// Task 043.02 D6: `--self-test-tray-place` parses (off by default) and conflicts with
    /// `--ping-helper`, `--perf-quit-after-secs`, `--self-test-quit` and `--self-test-popover`.
    #[test]
    fn self_test_tray_place_values() {
        assert!(!Cli::try_parse_from(["agent"]).unwrap().self_test_tray_place);
        assert!(
            Cli::try_parse_from(["agent", "--self-test-tray-place"])
                .unwrap()
                .self_test_tray_place
        );
        for other in [
            &["--ping-helper"][..],
            &["--perf-quit-after-secs", "5"],
            &["--self-test-quit"],
            &["--self-test-popover"],
        ] {
            let args = [&["agent", "--self-test-tray-place"][..], other].concat();
            let err = Cli::try_parse_from(&args).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{args:?}"
            );
            assert_eq!(err.exit_code(), 2);
        }
    }

    /// Task 043.01 D6: `--self-test-popover` parses (off by default) and conflicts with
    /// `--ping-helper` and `--perf-quit-after-secs`.
    #[test]
    fn self_test_popover_values() {
        assert!(!Cli::try_parse_from(["agent"]).unwrap().self_test_popover);
        assert!(
            Cli::try_parse_from(["agent", "--self-test-popover"])
                .unwrap()
                .self_test_popover
        );
        for other in [&["--ping-helper"][..], &["--perf-quit-after-secs", "5"]] {
            let args = [&["agent", "--self-test-popover"][..], other].concat();
            let err = Cli::try_parse_from(&args).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{args:?}"
            );
            assert_eq!(err.exit_code(), 2);
        }
    }

    /// Task 043.01 F3: `--test-tray-fail` exists only with the `test-connector` feature (on in
    /// test builds), off by default, and conflicts with `--ping-helper`.
    #[test]
    fn test_tray_fail_only_with_test_connector() {
        assert!(!Cli::try_parse_from(["agent"]).unwrap().test_tray_fail());
        let parsed = Cli::try_parse_from(["agent", "--test-tray-fail"]);
        assert_eq!(parsed.is_ok(), cfg!(feature = "test-connector"));
        if let Ok(cli) = parsed {
            assert!(cli.test_tray_fail());
        }
        let err = Cli::try_parse_from(["agent", "--test-tray-fail", "--ping-helper"]).unwrap_err();
        assert_eq!(err.exit_code(), 2);
    }

    /// Task 037 AC2: `--settings` picks the hand-over target and the start activation; it
    /// conflicts with `--ping-helper`.
    #[test]
    fn activate_target_follows_settings() {
        let cli = Cli::try_parse_from(["agent"]).unwrap();
        assert_eq!(cli.activate_target(), ActivateTarget::Menu);
        assert_eq!(cli.start_activation(), None);
        let cli = Cli::try_parse_from(["agent", "--settings"]).unwrap();
        assert_eq!(cli.activate_target(), ActivateTarget::Settings);
        assert_eq!(cli.start_activation(), Some(ActivateTarget::Settings));
        for args in [
            &["agent", "--settings", "--ping-helper"][..],
            &["agent", "--ping-helper", "--settings"],
        ] {
            let err = Cli::try_parse_from(args).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{args:?}"
            );
            assert_eq!(err.exit_code(), 2);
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
