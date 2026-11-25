//! `helper` binary: exit 0 after a clean shutdown (SIGINT/SIGTERM), 1 when it refuses to start,
//! 2 for bad flags (clap).

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    let cli = helper::cli::Cli::parse();
    let result = helper::start(&cli, helper::console_uid).and_then(helper::server::run);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("helper: {e:#}");
            ExitCode::from(1)
        }
    }
}
