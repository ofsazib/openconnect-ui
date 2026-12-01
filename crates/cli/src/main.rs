//! `ocui` binary: parses its arguments (exit 2 on a usage error, before any connection), runs
//! the command on a tokio worker thread (the Helper link refuses the main thread in debug
//! builds) and prints the result (`ocui_cli::output`).

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::process::ExitCode;

use agent::runtime::link::HelperEndpoint;
use clap::Parser as _;
use ocui_cli::app_link::{HELLO_DEADLINE, SocketAgent, socket_path};
use ocui_cli::args::Args;
use ocui_cli::helper::XpcHelper;
use ocui_cli::output::render;
use ocui_cli::run::{SystemClock, run};

/// The Helper endpoint: `--test-mach-service` (debug builds only; `Args::test_mach_service` is
/// `None` in release builds) or the installed Helper.
fn endpoint(args: &Args) -> HelperEndpoint {
    args.test_mach_service()
        .map_or_else(HelperEndpoint::production, |service| {
            HelperEndpoint::test_service(service.clone())
        })
}

fn main() -> ExitCode {
    let args = Args::parse();
    let helper = XpcHelper(endpoint(&args));
    let path = args.test_agent_socket().map_or_else(
        || socket_path(std::env::var_os("HOME").as_deref()),
        |p| Ok(p.clone()),
    );
    // The Agent's socket must belong to `ocui`'s own effective uid.
    let uid = args
        .test_agent_uid()
        .unwrap_or_else(|| nix::unistd::geteuid().as_raw());
    let agent = SocketAgent::new(path, uid, HELLO_DEADLINE);
    let command = args.command.clone();
    let result =
        agent::runtime::run_off_main(
            async move { run(&command, &helper, &agent, &SystemClock).await },
        );
    let printed = match result {
        Ok(r) => render(&r, args.json),
        Err(e) => render(
            &Err(ocui_cli::run::CliError {
                kind: "failed",
                message: format!("{e:#}"),
                code: 1,
            }),
            args.json,
        ),
    };
    let _ = std::io::stdout().write_all(printed.stdout.as_bytes());
    let _ = std::io::stderr().write_all(printed.stderr.as_bytes());
    ExitCode::from(printed.code)
}
