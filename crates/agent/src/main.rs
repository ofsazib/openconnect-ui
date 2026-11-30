//! `agent` binary: the menu-bar app (exit 0 on Quit), or `--ping-helper` (exit 0 with the
//! Helper's version, 1 when it can't be reached); 2 for bad flags (clap, and in release builds
//! `--socket` without `--ping-helper`), before logging starts.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;
use ocui_core::logging::{self, LogConfig};

fn main() -> ExitCode {
    let cli = agent::cli::Cli::parse();
    if let Err(e) = agent::cli::check_socket_flag(&cli, !cfg!(debug_assertions)) {
        e.exit();
    }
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
    // Start-up, before the event loop: the outcome is logged; the menu lists its Profiles.
    let opened = agent::profiles::open_at_startup();
    let (profiles, profiles_unreadable) = agent::profiles::menu_profiles(&opened);
    // The store moves to the Settings worker thread (task 011).
    let profile_repo = agent::runtime::settings_worker::repo_of(opened);
    // Task 022: the app settings, read at start-up too; the store then moves to the worker.
    let settings_opened = agent::app_settings::open_at_startup();
    let app_settings = agent::app_settings::start_snapshot(&settings_opened);
    let settings_repo = agent::app_settings::repo_of(settings_opened);
    let home = agent::classify_home(agent::home_var());
    // `make perf`'s self-test only (feature off in the product): `OCUI_PERF_SELFTEST_BUSY=1`.
    #[cfg(feature = "perf-selftest")]
    agent::perf_selftest::start_if_requested();
    match agent::ui::tray::run(agent::ui::tray::TrayOptions {
        socket: cli.socket(),
        profiles,
        profiles_unreadable,
        profile_repo,
        app_settings,
        settings_repo,
        log_dir: home.as_deref().map(logging::agent_log_dir),
        marker_dir: agent::profiles::data_dir(),
        self_test_quit: cli.self_test_quit,
        quit_after: cli.quit_after(),
    }) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("agent: {e:#}");
            ExitCode::from(1)
        }
    }
}
