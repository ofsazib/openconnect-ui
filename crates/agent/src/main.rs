//! `agent` binary: the menu-bar app (exit 0 on Quit), or `--ping-helper` (exit 0 with the
//! Helper's version, 1 when it can't be reached); 2 for bad flags (clap), before logging starts.
//! Both reach the Helper through the one `HelperEndpoint` built here by `from_cli` (its XPC Mach
//! service).
//!
//! A menu-bar launch first takes `agent.lock` in the data directory (task 037,
//! `agent::instance::start`), before the Profiles, the tray, the control socket or any timer:
//! when another Agent holds it, this launch hands over (`Activate`) and exits 0, or shows the
//! not-responding alert and exits 1.
//!
//! Task 029.01: when the event loop ends after a confirmed uninstall whose script succeeded, its
//! steps (`agent::uninstall::finish_after_quit`) run here, after every worker has ended.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;
use ocui_core::logging::{self, LogConfig};

fn main() -> ExitCode {
    let cli = agent::cli::Cli::parse();
    let helper = agent::runtime::link::HelperEndpoint::from_cli(&cli);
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
            &helper,
            cli.timeout(),
            &mut std::io::stdout(),
            &mut std::io::stderr(),
        );
        return ExitCode::from(code);
    }
    // Task 037: one Agent per user. Held until `main` returns (the OS drops it at process end).
    let _instance = match agent::instance::start(
        agent::profiles::data_dir().as_deref(),
        cli.activate_target(),
        ocui_core::instance::DEADLINES,
        &agent::PlatformAlert,
    ) {
        agent::instance::Start::Run(lock) => lock,
        agent::instance::Start::Exit(code) => return ExitCode::from(code),
    };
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
        helper,
        profiles,
        profiles_unreadable,
        profile_repo,
        app_settings,
        settings_repo,
        log_dir: home.as_deref().map(logging::agent_log_dir),
        marker_dir: agent::profiles::data_dir(),
        self_test_quit: cli.self_test_quit,
        self_test_popover: cli.self_test_popover,
        self_test_tray_place: cli.self_test_tray_place,
        test_tray_fail: cli.test_tray_fail(),
        quit_after: cli.quit_after(),
        start_activation: cli.start_activation(),
    }) {
        Ok(end) => {
            // Task 029.01: a confirmed uninstall's steps, after the loop and every worker ended.
            if let Some(plan) = end.uninstall {
                let _ = agent::uninstall::finish_after_quit(plan);
            }
            ExitCode::from(end.code)
        }
        Err(e) => {
            eprintln!("agent: {e:#}");
            ExitCode::from(1)
        }
    }
}
