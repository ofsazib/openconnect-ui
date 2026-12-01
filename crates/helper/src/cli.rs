//! The Helper's command-line flags. clap refuses an unknown flag (`--socket` included, task
//! 030.02) or a value outside each flag's type or range with exit status 2, before any XPC work.
//! What the Helper serves is [`crate::server::xpc_plan`]'s table.

use std::sync::LazyLock;
use std::time::Duration;

use clap::Parser;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use ocui_core::ipc::{BUILD_SIGNATURE_POLICY, SignaturePolicy};
use ocui_core::logging::{LOG_LEVEL_NAMES, LogLevel};

/// Default wait for the next frame, in milliseconds.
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
/// selects the one-shot install mode instead of the daemon; through [`Cli::parse_checked`] it
/// accepts beside it only the flags of [`INSTALL_MODE_FLAGS`].
#[derive(Debug, Clone, Parser)]
#[command(
    name = "helper",
    version = VERSION_TEXT.as_str(),
    about = "OpenConnect UI Helper: answers the Agent over its XPC Mach service"
)]
pub struct Cli {
    /// One-shot install (task 031, root only): copy the bundled openconnect tree at this absolute
    /// directory into the root-owned copy `/Library/PrivilegedHelperTools/<bundle id>/openconnect/`
    /// with its `manifest.sha256`, then exit (0 installed, 1 refused or failed, 2 usage or not
    /// root). The XPC Mach service is not served and no log is written.
    #[arg(long, value_parser = absolute_path)]
    pub install_openconnect: Option<std::path::PathBuf>,

    /// Debug builds only (test-only, task 031): with `--install-openconnect`, install under
    /// `<dir>/Library/PrivilegedHelperTools/<bundle id>/openconnect` with the Helper's own euid and
    /// egid as the owner, without root. Absent from release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = absolute_path, requires = "install_openconnect")]
    pub test_install_root: Option<std::path::PathBuf>,

    /// The only UID allowed to connect; default the console user (owner of /dev/console).
    #[arg(long)]
    pub allowed_uid: Option<u32>,

    /// How long an XPC connection that is not subscribed waits for its next frame, in milliseconds,
    /// 50..=60000 (test-only: tests use it to shorten the deadline).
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

    /// Debug builds only (test-only, task 029.01): the self-check's and self-removal's paths
    /// under `<dir>` (the same layout as `/`), the Helper's own euid as the required owner,
    /// `<dir>/launchctl` as the bootout program, no start grace and a check every 500 ms. It
    /// sets paths and timing only; it does not start a removal. Absent from release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = absolute_dir, conflicts_with = "install_openconnect")]
    pub test_self_check_root: Option<std::path::PathBuf>,

    /// Debug builds only (test-only, task 030.01): serve XPC on this Mach service name (1 to 128
    /// characters of A-Z, a-z, 0-9, '.' and '-') instead of `<bundle id>.helper`. Absent from
    /// release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true)]
    pub test_mach_service: Option<ocui_core::ipc::MachServiceName>,

    /// Debug builds only (test-only, task 030.01): the code requirement (at most 1024 bytes, no
    /// NUL) libxpc checks on every XPC message, in place of the build's; needs an XPC listener.
    /// Absent from release builds.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, value_parser = requirement_text)]
    pub test_peer_requirement: Option<std::ffi::CString>,

    /// Lowest level written to the log: trace, debug, info, warn or error (default info; the
    /// `RUST_LOG` environment variable is ignored).
    #[arg(long, default_value = "info", value_parser = log_level_parser())]
    pub log_level: LogLevel,
}

/// `--test-openconnect-dir`'s, `--test-killswitch-dir`'s and `--test-self-check-root`'s parser:
/// an absolute path.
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

/// The longest `--test-peer-requirement`, in bytes.
#[cfg(debug_assertions)]
pub const MAX_TEST_REQUIREMENT: usize = 1024;

/// `--test-peer-requirement`'s parser: 1..=[`MAX_TEST_REQUIREMENT`] bytes, no NUL.
#[cfg(debug_assertions)]
fn requirement_text(s: &str) -> Result<std::ffi::CString, String> {
    if s.is_empty() || s.len() > MAX_TEST_REQUIREMENT {
        return Err(format!("must be 1 to {MAX_TEST_REQUIREMENT} bytes"));
    }
    std::ffi::CString::new(s).map_err(|_| "must not contain NUL".to_owned())
}

/// `--log-level`'s parser: exactly the names in [`LOG_LEVEL_NAMES`], letter case included.
fn log_level_parser() -> impl TypedValueParser<Value = LogLevel> {
    PossibleValuesParser::new(LOG_LEVEL_NAMES).try_map(|s| s.parse::<LogLevel>())
}

/// The arguments `--install-openconnect` accepts beside itself (closed list, task 031 round 3):
/// any other argument of the command given on the command line is refused (exit 2).
pub const INSTALL_MODE_FLAGS: [&str; 2] = ["install_openconnect", "test_install_root"];

/// With `install_openconnect` given on the command line, refuses (`ArgumentConflict`, exit 2)
/// every other argument of `cmd` whose value came from the command line and that is not in
/// [`INSTALL_MODE_FLAGS`]; defaults are not counted.
///
/// # Errors
/// The conflict, naming both flags.
pub fn install_mode_conflict(
    cmd: &mut clap::Command,
    m: &clap::ArgMatches,
) -> Result<(), clap::Error> {
    use clap::parser::ValueSource;
    if m.value_source("install_openconnect") != Some(ValueSource::CommandLine) {
        return Ok(());
    }
    let given: Vec<String> = cmd
        .get_arguments()
        .filter(|a| !INSTALL_MODE_FLAGS.contains(&a.get_id().as_str()))
        .filter(|a| m.value_source(a.get_id().as_str()) == Some(ValueSource::CommandLine))
        .map(|a| a.get_long().unwrap_or(a.get_id().as_str()).to_owned())
        .collect();
    match given.first() {
        None => Ok(()),
        Some(flag) => Err(cmd.error(
            clap::error::ErrorKind::ArgumentConflict,
            format!("--install-openconnect cannot be used with --{flag}"),
        )),
    }
}

impl Cli {
    /// Parses `std::env::args_os()` as [`Cli::try_parse_checked_from`] does; on an error prints
    /// clap's message and exits (2 for a usage error).
    #[must_use]
    pub fn parse_checked() -> Self {
        // argv[0] decides nothing: clap reads it only as the program name in its messages.
        // nosemgrep: rust.lang.security.args-os.args-os
        Self::try_parse_checked_from(std::env::args_os()).unwrap_or_else(|e| e.exit())
    }

    /// Parses `argv` (clap's checks), then refuses with [`install_mode_conflict`] any argument
    /// beside `--install-openconnect` outside [`INSTALL_MODE_FLAGS`].
    ///
    /// # Errors
    /// clap's parse error or the conflict (exit code 2).
    pub fn try_parse_checked_from<I, T>(argv: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        use clap::{CommandFactory, FromArgMatches};
        let mut cmd = Self::command();
        let m = cmd.try_get_matches_from_mut(argv)?;
        install_mode_conflict(&mut cmd, &m)?;
        Self::from_arg_matches(&m).map_err(|e| e.format(&mut cmd))
    }

    /// The wait for the next frame on a connection that is not subscribed.
    #[must_use]
    pub fn read_timeout(&self) -> Duration {
        Duration::from_millis(self.read_timeout_ms)
    }

    /// `--test-mach-service` (debug builds; always `None` in release builds).
    #[must_use]
    pub fn test_mach_service(&self) -> Option<&ocui_core::ipc::MachServiceName> {
        #[cfg(debug_assertions)]
        return self.test_mach_service.as_ref();
        #[cfg(not(debug_assertions))]
        None
    }

    /// `--test-peer-requirement` (debug builds; always `None` in release builds).
    #[must_use]
    pub fn test_peer_requirement(&self) -> Option<&std::ffi::CString> {
        #[cfg(debug_assertions)]
        return self.test_peer_requirement.as_ref();
        #[cfg(not(debug_assertions))]
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T4 (task 005.01): each debug-only flag parses in a debug build and is an unknown flag
    /// (exit 2) in a release build (`cargo test --release -p helper --lib cli::`).
    #[test]
    fn test_flags_exist_only_in_debug_builds() {
        let rows: [&[&str]; 7] = [
            &["helper", "--test-openconnect-dir", "/tmp/p"],
            &["helper", "--test-killswitch-dir", "/tmp/k"],
            &["helper", "--test-self-check-root", "/tmp/r"],
            &["helper", "--test-mach-service", "a.b"],
            &["helper", "--test-peer-requirement", "identifier \"x\""],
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
            "version",
        ];
        if cfg!(debug_assertions) {
            want.extend([
                "test_install_root",
                "test_killswitch_dir",
                "test_mach_service",
                "test_openconnect_dir",
                "test_peer_requirement",
                "test_self_check_root",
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
    /// other flag but `--test-install-root`, and `--test-install-root` needs it (debug builds).
    #[test]
    fn install_flag_parse() {
        let cli =
            Cli::try_parse_checked_from(["helper", "--install-openconnect", "/tmp/src"]).unwrap();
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
            let err = Cli::try_parse_checked_from(&argv).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{argv:?}");
        }
        // The daemon still parses with any of them.
        assert!(Cli::try_parse_checked_from(["helper", "--log-level", "info"]).is_ok());
    }

    /// T44b (task 031 round 3): the default branch of [`install_mode_conflict`] refuses an
    /// argument it was never told about, on a command defined here.
    #[test]
    fn install_mode_conflict_refuses_unlisted_arguments() {
        use clap::{Arg, Command};
        let mut cmd = Command::new("t")
            .arg(Arg::new("install_openconnect").long("install-openconnect"))
            .arg(Arg::new("test_install_root").long("test-install-root"))
            .arg(Arg::new("ocui_test_defined").long("ocui-test-defined"))
            .arg(Arg::new("defaulted").long("defaulted").default_value("x"));
        let parse = |cmd: &mut Command, argv: &[&str]| {
            let m = cmd.clone().try_get_matches_from(argv).unwrap();
            install_mode_conflict(cmd, &m)
        };
        let err = parse(
            &mut cmd,
            &[
                "t",
                "--install-openconnect",
                "/s",
                "--ocui-test-defined",
                "v",
            ],
        )
        .unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
        assert_eq!(err.exit_code(), 2);
        assert!(
            err.to_string()
                .contains("--install-openconnect cannot be used with --ocui-test-defined"),
            "{err}"
        );
        // Listed flags, defaults, and the flag's absence pass.
        parse(
            &mut cmd,
            &[
                "t",
                "--install-openconnect",
                "/s",
                "--test-install-root",
                "/r",
            ],
        )
        .unwrap();
        parse(&mut cmd, &["t", "--install-openconnect", "/s"]).unwrap();
        parse(&mut cmd, &["t", "--ocui-test-defined", "v"]).unwrap();
    }

    /// T44 (task 031): the debug-only rows.
    #[cfg(debug_assertions)]
    #[test]
    fn install_flag_parse_debug_rows() {
        let ok = Cli::try_parse_checked_from([
            "helper",
            "--install-openconnect",
            "/s",
            "--test-install-root",
            "/r",
        ])
        .unwrap();
        assert_eq!(ok.test_install_root, Some(std::path::PathBuf::from("/r")));
        let rows: [&[&str]; 7] = [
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
            // Review round 2 F2.
            &[
                "helper",
                "--install-openconnect",
                "/s",
                "--test-mach-service",
                "a.b",
            ],
            &[
                "helper",
                "--install-openconnect",
                "/s",
                "--test-peer-requirement",
                "identifier \"x\"",
            ],
            &[
                "helper",
                "--install-openconnect",
                "/s",
                "--test-version-deadline-secs",
                "5",
            ],
        ];
        for argv in rows {
            assert_eq!(
                Cli::try_parse_checked_from(argv).unwrap_err().exit_code(),
                2,
                "{argv:?}"
            );
        }
    }

    /// T42: the two XPC test flags' values, both sides of each bound (debug builds).
    #[cfg(debug_assertions)]
    #[test]
    fn xpc_test_flag_values() {
        let cli = Cli::try_parse_from(["helper", "--test-mach-service", "a.b-c"]).unwrap();
        assert_eq!(cli.test_mach_service().unwrap().as_str(), "a.b-c");
        let max = "r".repeat(MAX_TEST_REQUIREMENT);
        let cli = Cli::try_parse_from(["helper", "--test-peer-requirement", &max]).unwrap();
        assert_eq!(cli.test_peer_requirement().unwrap().as_bytes().len(), 1024);
        let over = "r".repeat(MAX_TEST_REQUIREMENT + 1);
        for (flag, bad) in [
            ("--test-mach-service", ""),
            ("--test-mach-service", "a/b"),
            ("--test-peer-requirement", ""),
            ("--test-peer-requirement", over.as_str()),
        ] {
            let err = Cli::try_parse_from(["helper", flag, bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{flag} {bad:?}");
        }
        let plain = Cli::try_parse_from(["helper"]).unwrap();
        assert_eq!(plain.test_mach_service(), None);
        assert_eq!(plain.test_peer_requirement(), None);
    }

    #[test]
    fn defaults() {
        let cli = Cli::try_parse_from(["helper"]).unwrap();
        assert_eq!(cli.allowed_uid, None);
        assert_eq!(cli.read_timeout(), Duration::from_secs(5));
    }

    /// T3 (task 030.02, AC 3): `--socket` is an unknown argument (exit 2) in every build, like a
    /// test-defined flag; the debug and release lib runs (`cargo test --release -p helper --lib
    /// cli::`) both assert it.
    #[test]
    fn socket_flag_is_unknown() {
        let rows: [&[&str]; 3] = [
            &["helper", "--socket", "/tmp/x"],
            &["helper", "--socket=/tmp/x"],
            &["helper", "--TestOnlyFlagXyz"],
        ];
        for argv in rows {
            let err = Cli::try_parse_from(argv).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{argv:?}"
            );
            assert_eq!(err.exit_code(), 2, "{argv:?}");
            let flag = argv[1].split('=').next().unwrap();
            assert!(
                err.to_string()
                    .contains(&format!("unexpected argument '{flag}' found")),
                "{argv:?}: {err}"
            );
        }
    }

    /// Task 029.01 (AC4, §13.7): no flag starts a removal: each removal-like flag, and one
    /// defined here, is an unknown argument (exit 2) in every build.
    #[test]
    fn removal_flags_are_unknown() {
        for flag in [
            "--self-remove",
            "--uninstall",
            "--remove",
            "--bootout",
            "--zz-029-01-test-only",
        ] {
            let err = Cli::try_parse_from(["helper", flag]).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{flag}"
            );
            assert_eq!(err.exit_code(), 2, "{flag}");
        }
    }

    /// Task 029.01 (D12): `--test-self-check-root` takes an absolute path only (debug builds).
    #[cfg(debug_assertions)]
    #[test]
    fn test_self_check_root_is_absolute() {
        let cli = Cli::try_parse_from(["helper", "--test-self-check-root", "/tmp/r"]).unwrap();
        assert_eq!(
            cli.test_self_check_root,
            Some(std::path::PathBuf::from("/tmp/r"))
        );
        for bad in ["r", "./r", ""] {
            let err = Cli::try_parse_from(["helper", "--test-self-check-root", bad]).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{bad}");
        }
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
