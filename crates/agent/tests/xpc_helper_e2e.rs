//! Task 030.01 (AC 5): the Agent's Helper client over XPC against the real Helper run as a test
//! launchd job (a unique test Mach service, `ocui_test_support::launchd`): the subscription
//! reconnects and resubscribes after the Helper restarts, and a command racing the restart ends
//! cleanly. Needs a login session's launchd domain (Known limit 11) and a debug build
//! (`--test-mach-service`).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent::runtime::cookies::CookieKeeper;
use agent::runtime::helper_client::{
    COMMAND_DEADLINE, ClientError, FIRST_EVENT_DEADLINE, TokioSleeper, command, subscribe_loop,
};
use agent::runtime::link::HelperEndpoint;
use agent::runtime::{UiMsg, UiSink};
use clap::Parser as _;
use ocui_core::credentials::MemoryCredentialStore;
use ocui_core::ipc::{Reply, Request, TunnelState};
use ocui_test_support::launchd::{LaunchdJob, unique_service};
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(15);

struct ChanSink(mpsc::UnboundedSender<UiMsg>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.send(msg).is_ok()
    }
}

fn helper_bin() -> PathBuf {
    let path = std::path::Path::new(env!("CARGO_BIN_EXE_agent")).with_file_name("helper");
    assert!(
        path.exists(),
        "{} is missing: run the tests with --workspace",
        path.display()
    );
    path
}

fn uid() -> String {
    let out = std::process::Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// The real Helper as a launchd job (run at load) and the Agent's endpoint to it.
fn helper_job() -> (LaunchdJob, HelperEndpoint, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let service = unique_service(ocui_core::BUNDLE_ID);
    let uid = uid();
    let args = [
        "--allowed-uid",
        uid.as_str(),
        "--socket",
        socket.to_str().unwrap(),
        "--test-mach-service",
        service.as_str(),
    ];
    let job = LaunchdJob::start(ocui_core::BUNDLE_ID, &helper_bin(), &args, &service, true);
    let cli = agent::cli::Cli::try_parse_from(["agent", "--test-mach-service", &service]).unwrap();
    (job, HelperEndpoint::from_cli(&cli), dir)
}

async fn next(rx: &mut mpsc::UnboundedReceiver<UiMsg>) -> UiMsg {
    tokio::time::timeout(WAIT, rx.recv())
        .await
        .expect("no UI message in time")
        .expect("sink closed")
}

/// T17 (AC 5, §13 connected / interrupted, QA kickstart -k): a subscribed Agent whose Helper is
/// restarted reports `HelperDown` once, reconnects, resubscribes, and its state equals the
/// Helper's `Status`.
#[tokio::test(flavor = "multi_thread")]
async fn helper_restart_reconnects_and_matches_status() {
    if !cfg!(debug_assertions) {
        return;
    }
    let (job, helper, _dir) = helper_job();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let keeper = CookieKeeper::spawn(Arc::new(MemoryCredentialStore::new())).unwrap();
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let looped = tokio::spawn(subscribe_loop(
        helper.clone(),
        Arc::new(ChanSink(tx)),
        keeper.sender(),
        TokioSleeper {
            shutdown,
            unit: Duration::from_millis(20),
            nudge: None,
        },
        FIRST_EVENT_DEADLINE,
    ));
    assert_eq!(next(&mut rx).await, UiMsg::State(TunnelState::Idle {}));
    job.kickstart_kill();
    assert_eq!(next(&mut rx).await, UiMsg::HelperDown);
    let restored = loop {
        match next(&mut rx).await {
            UiMsg::State(s) => break s,
            UiMsg::HelperDown => panic!("HelperDown twice in one outage"),
            _ => {}
        }
    };
    match command(&helper, &Request::Status {}).await {
        Ok(Reply::Status { state, .. }) => assert_eq!(state, restored),
        other => panic!("{other:?}"),
    }
    stop.send(true).unwrap();
    looped.abort();
}

/// T23 (§8 the Agent sending while the Helper restarts): a command racing a restart returns a
/// reply or a clean `Closed` / `NotRunning` / `TimedOut` within its deadline, and the next
/// command succeeds.
#[tokio::test(flavor = "multi_thread")]
async fn command_during_restart_fails_cleanly_then_succeeds() {
    if !cfg!(debug_assertions) {
        return;
    }
    let (job, helper, _dir) = helper_job();
    assert!(job.wait_running(true, WAIT));
    let h = helper.clone();
    let racing = tokio::spawn(async move { command(&h, &Request::Status {}).await });
    job.kickstart_kill();
    let result = tokio::time::timeout(COMMAND_DEADLINE + Duration::from_secs(5), racing)
        .await
        .expect("the command hung past its deadline")
        .unwrap();
    assert!(
        matches!(
            result,
            Ok(Reply::Status { .. })
                | Err(ClientError::Closed | ClientError::NotRunning | ClientError::TimedOut)
        ),
        "{result:?}"
    );
    let end = tokio::time::Instant::now() + WAIT;
    loop {
        match command(&helper, &Request::Status {}).await {
            Ok(Reply::Status { .. }) => break,
            other if tokio::time::Instant::now() < end => {
                let _ = other;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            other => panic!("{other:?}"),
        }
    }
}
