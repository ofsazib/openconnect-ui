//! The Helper's command-line flags. clap refuses an unknown flag or a value outside each flag's
//! type or range with exit status 2, before any socket work.

use std::sync::LazyLock;
use std::time::Duration;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use ocui_core::ipc::{BUILD_SIGNATURE_POLICY, SignaturePolicy, SocketPath};
use ocui_core::logging::{LOG_LEVEL_NAMES, LogLevel};

/// Default per-frame read deadline, in milliseconds.
pub const DEFAULT_READ_TIMEOUT_MS: u64 = 5000;

/// The `--version` text after `helper `: `<crate version> (team-id <team id or none>)`, from
/// this build's [`BUILD_SIGNATURE_POLICY`] (task 030; `packaging/check-release.sh` reads it).
pub static VERSION_TEXT: LazyLock<String> =
    LazyLock::new(|| version_text_for(BUILD_SIGNATURE_POLICY));

/// The `--version` text of a build with `policy`.
#[must_use]
pub fn version_text_for(policy: SignaturePolicy) -> String {
    let team = match policy {
        SignaturePolicy::Enforced(team) => team.as_str(),
        SignaturePolicy::DevBuild => "none",
    };
    format!("{} (team-id {team})", env!("CARGO_PKG_VERSION"))
}

/// `helper` flags (closed list; none changes the peer checks). `--install-openconnect` (task 031)
/// selects the one-shot install mode instead of the daemon; it conflicts with every daemon flag.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "helper",
    version = VERSION_TEXT.as_str(),
    about = "OpenConnect UI Helper: answers the Agent over a Unix socket"
)]
pub struct Cli {
    /// One-shot install (task 031, root only): copy the bundled openconnect tree at this absolute
    /// directory into the root-owned copy `/Library/PrivilegedHelperTools/<bundle id>/openconnect/`
    /// with its `manifest.sha256`, then exit (0 installed, 1 refused or failed, 2 usage or not
    /// root). No socket is bound and no log is written.
    #[arg(
        long,
        value_parser = absolute_path,
        conflicts_with_all = ["socket", "allowed_uid", "read_timeout_ms", "log_level"]
    )]
    pub install_openconnect: Option<std::path::PathBuf>,

    /// Debug builds only (test-only, task 031): with `--install-openconnect`, install under
    /// `<dir>/Library/PrivilegedHelperTools/<bundle id>/openconnect` with the Helper's own euid and
    /// egid as the owner, without root. Absent from release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = absolute_path, requires = "install_openconnect")]
    pub test_install_root: Option<std::path::PathBuf>,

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

    /// Debug builds only (test-only): check `<dir>` as the openconnect copy root (task 031: its
    /// manifest, `bin/`, `etc/`, `lib/`) instead of the production copy, with the Helper's own
    /// euid and egid as the required owner; the directories above `<dir>` are not checked. Absent
    /// from release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = absolute_dir, conflicts_with = "install_openconnect")]
    pub test_openconnect_dir: Option<std::path::PathBuf>,

    /// Debug builds only (test-only): the `--version` deadline, in seconds (5..=120), that
    /// `--test-openconnect-dir`'s verify uses in place of the 5 s one; tests use it to lengthen
    /// it. Needs `--test-openconnect-dir`. Absent from release builds.
    #[cfg(debug_assertions)]
    #[arg(
        long,
        hide = true,
        requires = "test_openconnect_dir",
        value_parser = clap::value_parser!(u64).range(5..=120)
    )]
    pub test_version_deadline_secs: Option<u64>,

    /// Debug builds only (test-only, task 032): the kill switch runs `<dir>/pfctl` and
    /// `<dir>/sysctl` and keeps its state file in `<dir>/state`, with the Helper's own euid as
    /// the required owner and a 20 s operation budget. Absent from release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = absolute_dir, conflicts_with = "install_openconnect")]
    pub test_killswitch_dir: Option<std::path::PathBuf>,

    /// Lowest level written to the log: trace, debug, info, warn or error (default info; the
    /// `RUST_LOG` environment variable is ignored).
    #[arg(long, default_value = "info", value_parser = log_level_parser())]
    pub log_level: LogLevel,
}

/// `--test-openconnect-dir`'s and `--test-killswitch-dir`'s parser: an absolute path.
#[cfg(debug_assertions)]
fn absolute_dir(s: &str) -> Result<std::path::PathBuf, String> {
    let p = std::path::PathBuf::from(s);
    if p.is_absolute() {
        Ok(p)
    } else {
        Err("must be an absolute path".to_owned())
    }
}

/// `--install-openconnect`'s and `--test-install-root`'s parser: an absolute path.
fn absolute_path(s: &str) -> Result<std::path::PathBuf, String> {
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

    /// T4 (task 005.01): each debug-only flag parses in a debug build and is an unknown flag
    /// (exit 2) in a release build (`cargo test --release -p helper --lib cli::`).
    #[test]
    fn test_flags_exist_only_in_debug_builds() {
        let rows: [&[&str]; 4] = [
            &["helper", "--test-openconnect-dir", "/tmp/p"],
            &["helper", "--test-killswitch-dir", "/tmp/k"],
            &[
                "helper",
                "--install-openconnect",
                "/tmp/src",
                "--test-install-root",
                "/tmp/r",
            ],
            &[
                "helper",
                "--test-openconnect-dir",
                "/tmp/p",
                "--test-version-deadline-secs",
                "60",
            ],
        ];
        for argv in rows {
            let parsed = Cli::try_parse_from(argv);
            assert_eq!(parsed.is_ok(), cfg!(debug_assertions), "{argv:?}");
            if let Err(e) = parsed {
                assert_eq!(e.exit_code(), 2, "{argv:?}");
            }
        }
    }

    /// T3 (task 005.01): `--test-version-deadline-secs` takes 5..=120 and needs
    /// `--test-openconnect-dir` (debug builds).
    #[cfg(debug_assertions)]
    #[test]
    fn test_version_deadline_bounds() {
        let with = |v: &str| {
            Cli::try_parse_from([
                "helper",
                "--test-openconnect-dir",
                "/tmp/p",
                "--test-version-deadline-secs",
                v,
            ])
        };
        assert_eq!(with("5").unwrap().test_version_deadline_secs, Some(5));
        assert_eq!(with("120").unwrap().test_version_deadline_secs, Some(120));
        for bad in ["4", "121", "0", "abc", "", "-5"] {
            assert_eq!(with(bad).unwrap_err().exit_code(), 2, "{bad:?}");
        }
        let alone = Cli::try_parse_from(["helper", "--test-version-deadline-secs", "60"]);
        assert_eq!(alone.unwrap_err().exit_code(), 2);
        let none = Cli::try_parse_from(["helper", "--test-openconnect-dir", "/tmp/p"]).unwrap();
        assert_eq!(none.test_version_deadline_secs, None);
    }

    /// T53: `--test-openconnect-dir` takes an absolute path only (debug builds).
    #[cfg(debug_assertions)]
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

    /// T40: the version text comes from the policy, not from a second read of the team id.
    #[test]
    fn version_text_names_the_team() {
        let v = env!("CARGO_PKG_VERSION");
        let team = ocui_core::ipc::TeamId::parse("TESTTEAM01").unwrap();
        assert_eq!(
            version_text_for(SignaturePolicy::Enforced(team)),
            format!("{v} (team-id TESTTEAM01)")
        );
        assert_eq!(
            version_text_for(SignaturePolicy::DevBuild),
            format!("{v} (team-id none)")
        );
        assert_eq!(*VERSION_TEXT, version_text_for(BUILD_SIGNATURE_POLICY));
    }

    /// T13: the flag set is a closed list; no flag touches the signature check.
    #[test]
    fn flag_set_is_closed() {
        use clap::CommandFactory;
        let mut cmd = Cli::command();
        cmd.build();
        let mut ids: Vec<String> = cmd
            .get_arguments()
            .map(|a| a.get_id().to_string())
            .collect();
        ids.sort();
        let mut want = vec![
            "allowed_uid",
            "help",
            "install_openconnect",
            "log_level",
            "read_timeout_ms",
            "socket",
            "version",
        ];
        if cfg!(debug_assertions) {
            want.extend([
                "test_install_root",
                "test_killswitch_dir",
                "test_openconnect_dir",
                "test_version_deadline_secs",
            ]);
        }
        want.sort_unstable();
        assert_eq!(ids, want);
    }

    /// T44 (task 032): `--test-killswitch-dir` takes an absolute path only (debug builds).
    #[cfg(debug_assertions)]
    #[test]
    fn test_killswitch_dir_is_absolute() {
        let cli = Cli::try_parse_from(["helper", "--test-killswitch-dir", "/tmp/k"]).unwrap();
        assert_eq!(
            cli.test_killswitch_dir,
            Some(std::path::PathBuf::from("/tmp/k"))
        );
        for bad in ["k", "./k", ""] {
            let err = Cli::try_parse_from(["helper", "--test-killswitch-dir", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad}");
        }
        assert_eq!(
            Cli::try_parse_from(["helper"]).unwrap().test_killswitch_dir,
            None
        );
    }

    /// T44 (task 031): `--install-openconnect` takes an absolute path, conflicts with every
    /// daemon flag, and `--test-install-root` needs it (debug builds).
    #[test]
    fn install_flag_parse() {
        let cli = Cli::try_parse_from(["helper", "--install-openconnect", "/tmp/src"]).unwrap();
        assert_eq!(
            cli.install_openconnect,
            Some(std::path::PathBuf::from("/tmp/src"))
        );
        assert_eq!(
            Cli::try_parse_from(["helper"]).unwrap().install_openconnect,
            None
        );
        let rows: Vec<Vec<&str>> = vec![
            vec!["--install-openconnect", "rel/path"],
            vec!["--install-openconnect", ""],
            vec!["--install-openconnect", "/s", "--allowed-uid", "501"],
            vec!["--install-openconnect", "/s", "--socket", "/tmp/x.sock"],
            vec!["--install-openconnect", "/s", "--read-timeout-ms", "100"],
            vec!["--install-openconnect", "/s", "--log-level", "info"],
        ];
        for extra in rows {
            let mut argv = vec!["helper"];
            argv.extend(&extra);
            let err = Cli::try_parse_from(&argv).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{argv:?}");
        }
    }

    /// T44 (task 031): the debug-only rows.
    #[cfg(debug_assertions)]
    #[test]
    fn install_flag_parse_debug_rows() {
        let ok = Cli::try_parse_from([
            "helper",
            "--install-openconnect",
            "/s",
            "--test-install-root",
            "/r",
        ])
        .unwrap();
        assert_eq!(ok.test_install_root, Some(std::path::PathBuf::from("/r")));
        let rows: [&[&str]; 4] = [
            &["helper", "--test-install-root", "/r"],
            &[
                "helper",
                "--install-openconnect",
                "/s",
                "--test-install-root",
                "r",
            ],
            &[
                "helper",
                "--install-openconnect",
                "/s",
                "--test-openconnect-dir",
                "/p",
            ],
            &[
                "helper",
                "--install-openconnect",
                "/s",
                "--test-killswitch-dir",
                "/k",
            ],
        ];
        for argv in rows {
            assert_eq!(
                Cli::try_parse_from(argv).unwrap_err().exit_code(),
                2,
                "{argv:?}"
            );
        }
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
