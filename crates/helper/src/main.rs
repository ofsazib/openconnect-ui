//! `helper` binary: exit 0 after a clean shutdown (SIGINT/SIGTERM), 1 when it refuses to start,
//! 2 for bad flags (clap), before logging starts.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;
use ocui_core::logging::{self, LogConfig};

fn main() -> ExitCode {
    let cli = helper::cli::Cli::parse();
    // Held until `main` returns: dropping it flushes the queued log lines.
    let _log = match logging::init(LogConfig {
        level: cli.log_level,
        sink: helper::log_sink(helper::is_root()),
    }) {
        Ok(handle) => handle,
        Err(e) => {
            eprintln!("helper: {e}");
            return ExitCode::from(1);
        }
    };
    helper::log_startup(cli.log_level);
    let result = helper::start(&cli, helper::console_uid).and_then(helper::server::run);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("helper: {e:#}");
            ExitCode::from(1)
        }
    }
}
