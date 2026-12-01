//! `ocui`'s command line (clap, closed list): `status`, `list`, `connect [NAME] [--timeout S]`,
//! `disconnect`, each with `--json`. clap refuses any other token, a `--timeout` outside 5..=600
//! and a name that breaks the Profile name rule (1–64 characters, no control character) with
//! exit status 2, before any connection. The debug-only test flags are absent from release
//! builds.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, Subcommand};
use ocui_core::control::{ControlName, Target};

/// The default `connect --timeout`, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u16 = 60;

/// `ocui` flags.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "ocui",
    version,
    about = "OpenConnect UI from the command line: status and disconnect from the Helper; list and connect through the running app"
)]
pub struct Args {
    /// Print one JSON object on stdout.
    #[arg(long, global = true)]
    pub json: bool,

    /// Debug builds only (test-only): the Agent control socket at this path instead of
    /// `~/Library/Application Support/<bundle id>/agent.sock`.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, global = true)]
    pub test_agent_socket: Option<PathBuf>,

    /// Debug builds only (test-only): the uid the Agent's socket must belong to, instead of
    /// `ocui`'s own euid.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, global = true)]
    pub test_agent_uid: Option<u32>,

    /// Debug builds only (test-only): reach the Helper on this Mach service name (a per-user
    /// lookup) instead of the installed Helper's `<bundle id>.helper`.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true, global = true)]
    pub test_mach_service: Option<ocui_core::ipc::MachServiceName>,

    /// The command.
    #[command(subcommand)]
    pub command: Command,
}

/// The commands (closed list).
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// The Tunnel's state from the Helper (works without the app).
    Status,
    /// The app's Profiles.
    List,
    /// Connect a Profile through the app (the Default Profile without a name).
    Connect {
        /// The Profile's name (matched ignoring case).
        #[arg(value_parser = parse_name)]
        name: Option<ControlName>,
        /// Seconds to wait for the connection, 5 to 600.
        #[arg(long, default_value_t = DEFAULT_TIMEOUT_SECS, value_parser = clap::value_parser!(u16).range(5..=600))]
        timeout: u16,
    },
    /// Disconnect (through the app when it runs, else the Helper).
    Disconnect,
}

/// A Profile name argument: [`ControlName`]'s rule.
fn parse_name(s: &str) -> Result<ControlName, String> {
    ControlName::try_from(s)
        .map_err(|_| "a Profile name is 1 to 64 characters with no control character".to_owned())
}

impl Command {
    /// The connect target: the named Profile, or the Default Profile.
    #[must_use]
    pub fn target(name: Option<&ControlName>) -> Target {
        name.map_or(Target::Default, |n| Target::Name(n.clone()))
    }

    /// `--timeout` as a duration (`connect` only).
    #[must_use]
    pub fn timeout(&self) -> Option<Duration> {
        match self {
            Self::Connect { timeout, .. } => Some(Duration::from_secs(u64::from(*timeout))),
            Self::Status | Self::List | Self::Disconnect => None,
        }
    }
}

impl Args {
    /// `--test-agent-socket` (always `None` in release builds).
    #[must_use]
    pub fn test_agent_socket(&self) -> Option<&PathBuf> {
        #[cfg(debug_assertions)]
        return self.test_agent_socket.as_ref();
        #[cfg(not(debug_assertions))]
        None
    }

    /// `--test-agent-uid` (always `None` in release builds).
    #[must_use]
    pub fn test_agent_uid(&self) -> Option<u32> {
        #[cfg(debug_assertions)]
        return self.test_agent_uid;
        #[cfg(not(debug_assertions))]
        None
    }

    /// `--test-mach-service` (always `None` in release builds).
    #[must_use]
    pub fn test_mach_service(&self) -> Option<&ocui_core::ipc::MachServiceName> {
        #[cfg(debug_assertions)]
        return self.test_mach_service.as_ref();
        #[cfg(not(debug_assertions))]
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(std::iter::once("ocui").chain(args.iter().copied()))
    }

    fn name(s: &str) -> ControlName {
        ControlName::try_from(s).unwrap()
    }

    /// T-P1: every command and flag parses, `--json` before and after the command.
    #[test]
    fn parse_table() {
        let long_e = "é".repeat(64);
        let connect = |n: Option<&str>, t: u16| Command::Connect {
            name: n.map(name),
            timeout: t,
        };
        let table: Vec<(Vec<&str>, Command)> = vec![
            (vec!["status"], Command::Status),
            (vec!["list"], Command::List),
            (vec!["disconnect"], Command::Disconnect),
            (vec!["connect"], connect(None, 60)),
            (vec!["connect", "work"], connect(Some("work"), 60)),
            (vec!["connect", "My VPN"], connect(Some("My VPN"), 60)),
            (vec!["connect", "--timeout", "5"], connect(None, 5)),
            (
                vec!["connect", "work", "--timeout", "600"],
                connect(Some("work"), 600),
            ),
            (vec!["connect", long_e.as_str()], connect(Some(&long_e), 60)),
        ];
        for (args, want) in table {
            let a = parse(&args).unwrap();
            assert_eq!(a.command, want, "{args:?}");
            assert!(!a.json);
            let mut before = vec!["--json"];
            before.extend(&args);
            let a = parse(&before).unwrap();
            assert!(a.json, "{before:?}");
            assert_eq!(a.command, want);
            let mut after = args.clone();
            after.push("--json");
            assert!(parse(&after).unwrap().json, "{after:?}");
        }
    }

    /// T-P2: unknown commands and flags, `--timeout` out of range and bad names exit 2.
    #[test]
    fn refuse_table() {
        let long = "a".repeat(65);
        let table: Vec<Vec<&str>> = vec![
            vec![],
            vec!["frob"],
            vec!["status", "--frob"],
            vec!["status", "extra"],
            vec!["list", "x"],
            vec!["connect", "a", "b"],
            vec!["connect", "--timeout", "4"],
            vec!["connect", "--timeout", "601"],
            vec!["connect", "--timeout", "0"],
            vec!["connect", "--timeout", "-1"],
            vec!["connect", "--timeout", "abc"],
            vec!["connect", "--timeout"],
            vec!["connect", &long],
            vec!["connect", "a\u{1b}[31m"],
            vec!["connect", "a\nb"],
            vec!["connect", ""],
            vec!["disconnect", "--timeout", "5"],
            vec!["--Json", "status"],
        ];
        for args in table {
            let e = parse(&args).unwrap_err();
            assert_eq!(e.exit_code(), 2, "{args:?}: {e}");
        }
    }

    /// `--timeout` is a duration for `connect` only.
    #[test]
    fn timeout_of_each_command() {
        assert_eq!(
            parse(&["connect"]).unwrap().command.timeout(),
            Some(Duration::from_secs(60))
        );
        assert_eq!(parse(&["status"]).unwrap().command.timeout(), None);
        assert_eq!(Command::target(None), Target::Default);
    }
}
