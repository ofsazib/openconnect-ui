//! `agent` binary: the menu-bar app (exit 0 on Quit), or `--ping-helper` (exit 0 with the
//! Helper's version, 1 when it can't be reached); 2 for bad flags (clap), before logging starts.

use std::process::ExitCode;

use clap::Parser;
use ocui_core::logging::{self, LogConfig};

fn main() -> ExitCode {
    let cli = agent::cli::Cli::parse();
    let sink = agent::log_sink(agent::classify_home(agent::home_var()));
    // Held until `main` returns: dropping it flushes the queued log lines.
    let _log = match logging::init(LogConfig {
        level: cli.log_level,
        sink,
    }) {
        Ok(handle) => handle,
        Err(e) => {
            eprintln!("agent: {e}");
            return ExitCode::from(1);
        }
    };
    agent::log_startup(cli.log_level);
    if cli.ping_helper {
        let code = agent::runtime::ping_cli(
            &cli.socket(),
            cli.timeout(),
            &mut std::io::stdout(),
            &mut std::io::stderr(),
        );
        return ExitCode::from(code);
    }
    // Start-up, before the event loop: the outcome is logged; 009/011 use the store.
    let _profiles = agent::profiles::open_at_startup();
    match agent::ui::tray::run(cli.self_test_quit) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("agent: {e:#}");
            ExitCode::from(1)
        }
    }
}
