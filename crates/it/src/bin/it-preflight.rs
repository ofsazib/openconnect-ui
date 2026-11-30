//! `it-preflight`: `make it`'s Helper check and its cleanup teardown (task 016).
//!
//! usage (closed argv, parsed by clap: no argument, or `--disconnect-own <file>` (also written
//! `--disconnect-own=<file>`) once; anything else, `--help` included, exits 2):
//!   it-preflight                          `Ping` (prints the Helper version), `Status` (prints the
//!                                         state kind); exit 0 Idle, 3 not reachable, 4 not Idle,
//!                                         5 an unexpected reply
//!   it-preflight --disconnect-own <file>  tears down a Tunnel of a Profile id listed in <file>
//!                                         (one id per line) and nothing else: exit 0 done (or a
//!                                         missing or empty file: nothing sent), 2 an unreadable
//!                                         file or a line that is not a Profile id (nothing sent),
//!                                         3 not reachable, 4 another Profile's Tunnel (nothing
//!                                         sent), 5 any other outcome

#![forbid(unsafe_code)]

use std::io::{self, Write};
use std::process::ExitCode;

use ocui_core::ipc::{Reply, Request, SocketPath};
use ocui_core::profile::ProfileId;
use ocui_it::client::Conn;
use ocui_it::preflight::{Verdict, verdict};
use ocui_it::teardown::{TeardownError, teardown};

const USAGE: &str = "usage: it-preflight [--disconnect-own <file>]";

fn say(line: &str) {
    let _ = writeln!(io::stdout(), "{line}");
}

fn usage() -> ExitCode {
    let _ = writeln!(io::stderr(), "{USAGE}");
    ExitCode::from(2)
}

async fn check() -> u8 {
    let socket = SocketPath::production();
    let mut conn = match Conn::open(&socket).await {
        Ok(c) => c,
        Err(e) => {
            say(&format!(
                "it-preflight: the Helper is not reachable ({e:?})"
            ));
            return verdict(Err(e)).exit_code();
        }
    };
    match conn.request(&Request::Ping {}).await {
        Ok(Reply::Pong { helper_version }) => {
            say(&format!("it-preflight: helper {helper_version}"));
        }
        Ok(other) => {
            say(&format!("it-preflight: Ping answered {other:?}"));
            return Verdict::BadReply.exit_code();
        }
        Err(e) => {
            say(&format!("it-preflight: Ping failed ({e:?})"));
            return verdict(Err(e)).exit_code();
        }
    }
    let v = verdict(conn.request(&Request::Status {}).await);
    match v {
        Verdict::Idle => say("it-preflight: Status Idle"),
        Verdict::Busy(kind) => say(&format!("it-preflight: Status {kind}")),
        Verdict::Unreachable | Verdict::BadReply => say(&format!("it-preflight: Status {v:?}")),
    }
    v.exit_code()
}

fn read_ids(path: &str) -> Result<Vec<ProfileId>, u8> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(2),
    };
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|l| ProfileId::parse(l).map_err(|_| 2))
        .collect()
}

async fn disconnect_own(path: &str) -> u8 {
    let own = match read_ids(path) {
        Ok(ids) => ids,
        Err(code) => {
            say(
                "it-preflight: the run-profiles file is unreadable or holds a line that is not a Profile id",
            );
            return code;
        }
    };
    if own.is_empty() {
        return 0;
    }
    let mut conn = match Conn::open(&SocketPath::production()).await {
        Ok(c) => c,
        Err(e) => return TeardownError::Helper(e).exit_code(),
    };
    match teardown(&mut conn, &own).await {
        Ok(()) => 0,
        Err(e) => {
            say(&format!("it-preflight: teardown {e:?}"));
            e.exit_code()
        }
    }
}

/// The argv (clap; no `--help` / `--version`, so every other argv is a usage error, exit 2).
#[derive(clap::Parser)]
#[command(
    name = "it-preflight",
    disable_help_flag = true,
    disable_version_flag = true
)]
struct Cli {
    /// Tear down a Tunnel of a Profile id listed in this file, and nothing else.
    #[arg(long, value_name = "FILE")]
    disconnect_own: Option<String>,
}

fn main() -> ExitCode {
    let Ok(cli) = <Cli as clap::Parser>::try_parse() else {
        return usage();
    };
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return ExitCode::from(5);
    };
    let code = match cli.disconnect_own {
        None => rt.block_on(check()),
        Some(path) => rt.block_on(disconnect_own(&path)),
    };
    ExitCode::from(code)
}
