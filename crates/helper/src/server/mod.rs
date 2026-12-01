//! The server: what the Helper serves ([`xpc_plan`]) and its XPC Mach service listener
//! ([`xpc`]), one task per connection. Every build serves only that Mach service (task 030.02):
//! the Helper has no socket.

pub mod xpc;

use std::ffi::CString;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use ocui_core::ipc::{
    MachServiceName, PeerPolicy, SignaturePolicy, Version, XpcErrorKind, requirement,
};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::platform::xpc::ListenOn;
use crate::self_check::{
    CHECK_DEADLINE, PeerSeen, RemovalEnd, SelfCheck, SelfCheckConfig, Timing, production_job,
    remove_self, run_checks,
};
use crate::tunnel::{self, TunnelConfig};
use ocui_core::self_removal::Refusal;
use tokio::sync::oneshot;
use xpc::{NEW_PEERS, XpcPeerCheck, XpcPlan};

/// What the Helper serves, from the build's `policy` and the debug-only flags (one exhaustive
/// `match` over the 4 combinations of team id set / empty and `test_requirement` present /
/// absent, no wildcard arm; the name is `test_service`, else [`MachServiceName::production`]):
///
/// | team id | `test_requirement` | check |
/// | --- | --- | --- |
/// | set | — | `Requirement` of 030's text for the team ([`requirement`]) |
/// | set | text | `Requirement(text)` |
/// | empty | text | `Requirement(text)` |
/// | empty | — | `UidOnly` |
///
/// The uid is checked on every XPC message in every row.
#[must_use]
pub fn xpc_plan(
    policy: SignaturePolicy,
    test_service: Option<&MachServiceName>,
    test_requirement: Option<&CString>,
) -> XpcPlan {
    let name = test_service
        .cloned()
        .unwrap_or_else(MachServiceName::production);
    let check = match (policy, test_requirement) {
        // The text is built from the team id and the bundle id only, so it holds no NUL; an
        // empty requirement would fail D3's start-up probe (fails closed).
        (SignaturePolicy::Enforced(team), None) => {
            XpcPeerCheck::Requirement(CString::new(requirement(team)).unwrap_or_default())
        }
        (SignaturePolicy::Enforced(_) | SignaturePolicy::DevBuild, Some(text)) => {
            XpcPeerCheck::Requirement(text.clone())
        }
        (SignaturePolicy::DevBuild, None) => XpcPeerCheck::UidOnly,
    };
    XpcPlan { name, check }
}

/// What every connection task needs (besides the Tunnel handle).
#[derive(Debug, Clone)]
pub struct Settings {
    /// The peer uid check.
    pub policy: PeerPolicy,
    /// The version `Pong` carries.
    pub version: Version,
    /// How long a connection that is not subscribed waits for its next frame before it is
    /// cancelled.
    pub read_timeout: Duration,
    /// The self-check's peer-seen counts (task 029.01): each connection bumps them when its
    /// `Hello` is accepted; they can only reset the self-removal timer.
    pub peers: Arc<PeerSeen>,
}

/// What the Helper serves, set up before the runtime starts: its XPC plan (started in [`run`]),
/// the connection settings and the Tunnel config. It has no other transport.
#[derive(Debug)]
pub struct Bound {
    xpc: XpcPlan,
    settings: Settings,
    tunnel: TunnelConfig,
    self_check: SelfCheckConfig,
}

impl Bound {
    /// The Helper of `xpc` and `settings`, with the production Tunnel config.
    pub(crate) fn new(xpc: XpcPlan, settings: Settings) -> Self {
        Bound {
            xpc,
            settings,
            tunnel: TunnelConfig::production(),
            self_check: SelfCheckConfig::Disabled(Refusal::NotRoot),
        }
    }

    /// The XPC plan.
    #[must_use]
    pub fn xpc(&self) -> &XpcPlan {
        &self.xpc
    }

    /// Replaces the Tunnel config (the production one by default).
    #[must_use]
    pub(crate) fn with_tunnel(mut self, tunnel: TunnelConfig) -> Self {
        self.tunnel = tunnel;
        self
    }

    /// Sets the self-check config (`Disabled(NotRoot)` by default; task 029.01).
    #[must_use]
    pub(crate) fn with_self_check(mut self, config: SelfCheckConfig) -> Self {
        self.self_check = config;
        self
    }
}

/// Runs the Helper on a multi-thread tokio runtime until SIGINT or SIGTERM, then stops the XPC
/// listener, closes the open connections, tears the Tunnel down (SIGINT → 10 s → SIGTERM → 5 s
/// → SIGKILL) and returns. The XPC listener starts after the kill switch is restored; its
/// `XPC_ERROR_CONNECTION_INVALID` (the name is not available from launchd) stops the Helper the
/// same way and returns an error (exit 1).
///
/// Task 029.01: after `ready` the self-check's timer starts (`self_check::run_checks`); its
/// removal decision stops the Helper the same way, then runs `self_check::remove_self`: done or
/// stopped by a signal → `Ok` (exit 0); deferred (the kill switch could not be cleared) → an
/// error (exit 1, every file left; launchd restarts the job and its next check retries); its
/// file steps' task ended without a report → an error (exit 1, no bootout).
///
/// # Errors
/// When the runtime or the signal handlers can't be set up, the Mach service is not available
/// from launchd, or a self-removal was deferred.
pub fn run(bound: Bound) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("cannot start the tokio runtime")?;
    runtime.block_on(serve(bound))
}

async fn serve(bound: Bound) -> Result<()> {
    let mut sigint = signal(SignalKind::interrupt()).context("cannot handle SIGINT")?;
    let mut sigterm = signal(SignalKind::terminate()).context("cannot handle SIGTERM")?;
    // Task 032: the kill switch is restored (or a leftover anchor flushed) before any peer is
    // served and before `ready`.
    bound.tunnel.kill_switch().restore().await;
    let kill_switch = bound.tunnel.kill_switch().clone();
    let (tunnel, actor) = tunnel::spawn(bound.tunnel);
    let mut connections = JoinSet::new();
    let (peers_tx, mut peers) = mpsc::channel(NEW_PEERS);
    let (errors_tx, mut errors) = mpsc::channel::<XpcErrorKind>(4);
    let xpc_listener = xpc::start_listener(
        &ListenOn::Service(&bound.xpc.name),
        &bound.xpc.check,
        bound.settings.policy,
        peers_tx.clone(),
        errors_tx.clone(),
    );
    drop((peers_tx, errors_tx));
    announce_ready()?;
    tracing::info!(event = "listening", "helper listening");
    // Task 029.01: the removal sender is made here and moved only into the check task.
    let (removal_tx, mut removal_rx) = oneshot::channel::<()>();
    let checker = start_checks(&bound.self_check, &bound.settings.peers, removal_tx);
    let mut removal_live = checker.is_some();
    let mut remove = false;
    let mut result = Ok(());
    loop {
        tokio::select! {
            r = &mut removal_rx, if removal_live => {
                if r.is_ok() {
                    remove = true;
                    break;
                }
                removal_live = false;
            }
            Some((conn, inbound)) = peers.recv() => {
                connections.spawn(xpc::serve_connection(conn, inbound, bound.settings.clone(), tunnel.clone()));
            }
            Some(kind) = errors.recv() => {
                if kind == XpcErrorKind::Invalid {
                    let name = &bound.xpc.name;
                    result = Err(anyhow!("the Mach service {name} is not available from launchd"));
                    break;
                }
                tracing::warn!(event = "xpc_listener_error", kind = kind.kind());
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            _ = sigint.recv() => break,
            _ = sigterm.recv() => break,
        }
    }
    xpc_listener.stop();
    drop(xpc_listener);
    connections.shutdown().await;
    tracing::info!(event = "stopping", "tearing the Tunnel down");
    tunnel.shutdown().await;
    drop(tunnel);
    let _ = actor.await;
    if let Some(checker) = checker {
        checker.abort();
    }
    if remove && let Some(paths) = bound.self_check.removal_paths() {
        let signal = async {
            tokio::select! {
                _ = sigint.recv() => {}
                _ = sigterm.recv() => {}
            }
        };
        let wait = kill_switch.arm_wait();
        match remove_self(
            paths,
            &kill_switch,
            wait,
            bound.self_check.launchctl(),
            signal,
        )
        .await
        {
            Ok(()) | Err(RemovalEnd::Aborted) => {}
            Err(e @ (RemovalEnd::Deferred(_) | RemovalEnd::Incomplete)) => {
                result = Err(anyhow!(e));
            }
        }
    }
    tracing::info!(event = "stopped", "helper stopped");
    result
}

/// Starts the self-check's timer task (task 029.01), or logs `self_check_disabled` once and
/// starts nothing (`None`).
fn start_checks(
    config: &SelfCheckConfig,
    peers: &Arc<PeerSeen>,
    removal_tx: oneshot::Sender<()>,
) -> Option<tokio::task::JoinHandle<()>> {
    if let SelfCheckConfig::Disabled(r) = config {
        tracing::info!(event = "self_check_disabled", reason = r.kind());
        return None;
    }
    let timing = Timing {
        grace: config.grace(),
        every: config.every(),
        deadline: CHECK_DEADLINE,
    };
    let job = production_job(SelfCheck::new(config.clone(), Arc::clone(peers)));
    Some(tokio::spawn(run_checks(job, timing, removal_tx)))
}

/// Prints the readiness line tests and scripts wait for.
#[expect(
    clippy::print_stdout,
    reason = "the readiness line is the binary's own stdout output"
)]
fn announce_ready() -> Result<()> {
    use std::io::Write as _;
    println!("ready");
    std::io::stdout().flush().context("cannot flush stdout")
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;
    use ocui_core::ipc::TeamId;

    /// T9 (task 030.02): all 8 combinations of team id × `--test-mach-service` ×
    /// `--test-peer-requirement`, each once, to its `XpcPlan`.
    #[test]
    fn xpc_plan_table() {
        let team = TeamId::parse("TESTTEAM01").unwrap();
        let svc: MachServiceName = "dev.ofsazib.openconnect-ui.test.t9".parse().unwrap();
        let text = CString::new("identifier \"x\"").unwrap();
        let release = XpcPeerCheck::Requirement(CString::new(requirement(team)).unwrap());
        let given = XpcPeerCheck::Requirement(text.clone());
        let prod = MachServiceName::production();
        let rows = [
            (true, false, false, &prod, &release),
            (true, true, false, &svc, &release),
            (true, false, true, &prod, &given),
            (true, true, true, &svc, &given),
            (false, false, false, &prod, &XpcPeerCheck::UidOnly),
            (false, true, false, &svc, &XpcPeerCheck::UidOnly),
            (false, false, true, &prod, &given),
            (false, true, true, &svc, &given),
        ];
        let mut seen = std::collections::HashSet::new();
        for (team_set, service, req, name, check) in rows {
            assert!(seen.insert((team_set, service, req)), "listed twice");
            let policy = if team_set {
                SignaturePolicy::Enforced(team)
            } else {
                SignaturePolicy::DevBuild
            };
            let got = xpc_plan(policy, service.then_some(&svc), req.then_some(&text));
            assert_eq!(
                got,
                XpcPlan {
                    name: name.clone(),
                    check: check.clone()
                },
                "{team_set} {service} {req}"
            );
        }
        assert_eq!(seen.len(), 8);
    }
}
