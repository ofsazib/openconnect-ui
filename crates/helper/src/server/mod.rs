//! The server: what the Helper serves ([`transports`], task 030.01), the XPC Mach service
//! listener ([`xpc`]) and, in dev builds until task 030.02, the socket (directory and listener
//! setup, the accept loop); one task per connection on either.

pub mod connection;
pub mod listener;
pub mod signature;
#[cfg(test)]
mod signature_tests;
pub mod socket_dir;
pub mod xpc;

use std::ffi::CString;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use ocui_core::ipc::{
    MachServiceName, PeerPolicy, SignaturePolicy, SocketPath, Version, XpcErrorKind, requirement,
};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::platform::xpc::ListenOn;
use crate::tunnel::{self, TunnelConfig};
use xpc::{NEW_PEERS, XpcPeerCheck, XpcPlan};

/// Where a dev build's socket is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocketPlan {
    /// The production path, whose directory the Helper creates or checks.
    Default,
    /// The `--socket` path.
    Given(SocketPath),
}

/// What the Helper serves (closed list, [`transports`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transports {
    /// A team-id build: the XPC Mach service only. There is no socket field: no code path of
    /// this value creates a socket directory or binds a socket.
    TeamId {
        /// The XPC listener.
        xpc: XpcPlan,
    },
    /// A dev build: the socket, and the XPC listener when planned.
    Dev {
        /// The socket.
        socket: SocketPlan,
        /// The XPC listener, if any.
        xpc: Option<XpcPlan>,
    },
}

/// Why [`transports`] refused a combination (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransportRefusal {
    /// TR2: `--socket` in a team-id build.
    #[error("a team-id build serves only the XPC Mach service")]
    TeamIdSocket,
    /// TR10: `--test-peer-requirement` with `--socket` and no XPC listener.
    #[error("--test-peer-requirement needs an XPC listener")]
    RequirementNeedsXpc,
}

/// What the Helper serves, from the build's `policy` and the flags (task 030.01 D4, rows
/// TR1–TR10; one exhaustive `match` over all 16 combinations of team id set / empty and each of
/// `socket`, `test_service`, `test_requirement` present / absent, with no wildcard arm):
///
/// | team id | `socket` | `test_service` | `test_requirement` | result |
/// | --- | --- | --- | --- | --- |
/// | set | given | any | any | TR2: refused, [`TransportRefusal::TeamIdSocket`] |
/// | set | — | name or — | — | TR1 / TR3: XPC only on the name (default [`MachServiceName::production`]), 030's requirement |
/// | set | — | name or — | text | TR4: XPC only, requirement `text` |
/// | empty | — | name or — | text or — | TR5 / TR8 / TR9: default socket + XPC, `UidOnly` or `text` |
/// | empty | given | — | — | TR6: that socket only |
/// | empty | given | — | text | TR10: refused, [`TransportRefusal::RequirementNeedsXpc`] |
/// | empty | given | name | text or — | TR7 / TR9: that socket + XPC on the name |
///
/// The uid is checked on every XPC message in every row that serves XPC.
///
/// # Errors
/// TR2 and TR10.
pub fn transports(
    policy: SignaturePolicy,
    socket: Option<&SocketPath>,
    test_service: Option<&MachServiceName>,
    test_requirement: Option<&CString>,
) -> Result<Transports, TransportRefusal> {
    let name =
        |svc: Option<&MachServiceName>| svc.cloned().unwrap_or_else(MachServiceName::production);
    let dev_check = |text: Option<&CString>| match text {
        Some(text) => XpcPeerCheck::Requirement(text.clone()),
        None => XpcPeerCheck::UidOnly,
    };
    match (policy, socket, test_service, test_requirement) {
        (SignaturePolicy::Enforced(_), Some(_), _, _) => Err(TransportRefusal::TeamIdSocket),
        (SignaturePolicy::Enforced(team), None, svc, None) => Ok(Transports::TeamId {
            xpc: XpcPlan {
                name: name(svc),
                // The text is built from the team id and the bundle id only, so it holds no NUL;
                // an empty requirement would fail D3's start-up probe (fails closed).
                check: XpcPeerCheck::Requirement(
                    CString::new(requirement(team)).unwrap_or_default(),
                ),
            },
        }),
        (SignaturePolicy::Enforced(_), None, svc, Some(text)) => Ok(Transports::TeamId {
            xpc: XpcPlan {
                name: name(svc),
                check: XpcPeerCheck::Requirement(text.clone()),
            },
        }),
        (SignaturePolicy::DevBuild, None, svc, text) => Ok(Transports::Dev {
            socket: SocketPlan::Default,
            xpc: Some(XpcPlan {
                name: name(svc),
                check: dev_check(text),
            }),
        }),
        (SignaturePolicy::DevBuild, Some(path), None, None) => Ok(Transports::Dev {
            socket: SocketPlan::Given(path.clone()),
            xpc: None,
        }),
        (SignaturePolicy::DevBuild, Some(_), None, Some(_)) => {
            Err(TransportRefusal::RequirementNeedsXpc)
        }
        (SignaturePolicy::DevBuild, Some(path), Some(svc), text) => Ok(Transports::Dev {
            socket: SocketPlan::Given(path.clone()),
            xpc: Some(XpcPlan {
                name: svc.clone(),
                check: dev_check(text),
            }),
        }),
    }
}

/// What every connection task needs (besides the Tunnel handle).
#[derive(Debug, Clone)]
pub struct Settings {
    /// The peer uid check.
    pub policy: PeerPolicy,
    /// The peer signature check, run after the uid check (task 030).
    pub signature: signature::SignatureCheck,
    /// The version `Pong` carries.
    pub version: Version,
    /// Deadline for each frame read (header, then body) and each event write to a subscriber; a
    /// subscribed connection waits for its next header without one.
    pub read_timeout: Duration,
}

/// A bound, listening socket.
#[derive(Debug)]
pub(crate) struct SocketBound {
    listener: std::os::unix::net::UnixListener,
    path: SocketPath,
    file_id: (u64, u64),
}

/// What the Helper serves, set up before the runtime starts: the bound socket (dev builds) and
/// the XPC plan (started in [`run`]).
#[derive(Debug)]
pub struct Bound {
    socket: Option<SocketBound>,
    xpc: Option<XpcPlan>,
    settings: Settings,
    tunnel: TunnelConfig,
}

impl Bound {
    /// An XPC-only Helper (a team-id build): no socket.
    pub(crate) fn xpc_only(xpc: XpcPlan, settings: Settings) -> Self {
        Bound {
            socket: None,
            xpc: Some(xpc),
            settings,
            tunnel: TunnelConfig::production(),
        }
    }

    /// Adds the XPC plan to a bound socket.
    #[must_use]
    pub(crate) fn with_xpc(mut self, xpc: Option<XpcPlan>) -> Self {
        self.xpc = xpc;
        self
    }

    /// Whether a socket is bound.
    #[must_use]
    pub fn has_socket(&self) -> bool {
        self.socket.is_some()
    }

    /// The XPC plan, if any.
    #[must_use]
    pub fn xpc(&self) -> Option<&XpcPlan> {
        self.xpc.as_ref()
    }

    /// Replaces the Tunnel config (the production one by default).
    #[must_use]
    pub(crate) fn with_tunnel(mut self, tunnel: TunnelConfig) -> Self {
        self.tunnel = tunnel;
        self
    }

    /// Closes the listener and removes the socket file while it is still the one bound here.
    pub(crate) fn discard(self) {
        if let Some(socket) = self.socket {
            drop(socket.listener);
            listener::remove_if_ours(&socket.path, socket.file_id);
        }
    }
}

/// Runs the Helper on a multi-thread tokio runtime until SIGINT or SIGTERM, then stops
/// accepting, removes the socket file if it is still the one this process bound, closes the open
/// connections, tears the Tunnel down (SIGINT → 10 s → SIGTERM → 5 s → SIGKILL) and returns.
/// The XPC listener (when planned) starts after the kill switch is restored; its
/// `XPC_ERROR_CONNECTION_INVALID` (the name is not available from launchd) stops the Helper the
/// same way and returns an error (exit 1).
///
/// # Errors
/// When the runtime, the signal handlers or the async listener can't be set up, or the Mach
/// service is not available from launchd.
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
    let socket = match bound.socket {
        Some(s) => Some((
            tokio::net::UnixListener::from_std(s.listener)
                .context("cannot register the listener")?,
            s.path,
            s.file_id,
        )),
        None => None,
    };
    // Task 032: the kill switch is restored (or a leftover anchor flushed) before any peer is
    // served and before `ready`.
    bound.tunnel.kill_switch().restore().await;
    let (tunnel, actor) = tunnel::spawn(bound.tunnel);
    let mut connections = JoinSet::new();
    let (peers_tx, mut peers) = mpsc::channel(NEW_PEERS);
    let (errors_tx, mut errors) = mpsc::channel::<XpcErrorKind>(4);
    let xpc_listener = bound.xpc.as_ref().map(|plan| {
        xpc::start_listener(
            &ListenOn::Service(&plan.name),
            &plan.check,
            bound.settings.policy,
            peers_tx.clone(),
            errors_tx.clone(),
        )
    });
    drop((peers_tx, errors_tx));
    announce_ready()?;
    tracing::info!(event = "listening", "helper listening");
    let mut result = Ok(());
    loop {
        tokio::select! {
            accepted = accept(socket.as_ref().map(|(l, _, _)| l)) => match accepted {
                Ok((stream, _)) => {
                    connections.spawn(connection::handle(stream, bound.settings.clone(), tunnel.clone()));
                }
                Err(e) => tracing::warn!(event = "accept_failed", kind = ?e.kind()),
            },
            Some((conn, inbound)) = peers.recv() => {
                connections.spawn(xpc::serve_connection(conn, inbound, bound.settings.clone(), tunnel.clone()));
            }
            Some(kind) = errors.recv() => {
                if kind == XpcErrorKind::Invalid {
                    let name = bound.xpc.as_ref().map_or_else(String::new, |p| p.name.to_string());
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
    if let Some(l) = &xpc_listener {
        l.stop();
    }
    drop(xpc_listener);
    if let Some((listener, path, file_id)) = socket {
        drop(listener);
        listener::remove_if_ours(&path, file_id);
    }
    connections.shutdown().await;
    tracing::info!(event = "stopping", "tearing the Tunnel down");
    tunnel.shutdown().await;
    drop(tunnel);
    let _ = actor.await;
    tracing::info!(event = "stopped", "helper stopped");
    result
}

/// The next connection on `listener`; never ready without one.
async fn accept(
    listener: Option<&tokio::net::UnixListener>,
) -> std::io::Result<(tokio::net::UnixStream, tokio::net::unix::SocketAddr)> {
    match listener {
        Some(l) => l.accept().await,
        None => std::future::pending().await,
    }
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

    /// T11 (AC 4, D4): all 16 combinations of team id × `--socket` × `--test-mach-service` ×
    /// `--test-peer-requirement`, each to its row TR1–TR10; team-id rows have no socket.
    #[test]
    #[expect(clippy::too_many_lines, reason = "one table of the 16 combinations")]
    fn transports_table() {
        type Row = (
            &'static str,
            bool,
            bool,
            bool,
            bool,
            Result<Transports, TransportRefusal>,
        );
        let team = TeamId::parse("TESTTEAM01").unwrap();
        let path: SocketPath = "/tmp/ocui-t11.sock".parse().unwrap();
        let svc: MachServiceName = "dev.ofsazib.openconnect-ui.test.t11".parse().unwrap();
        let text = CString::new("identifier \"x\"").unwrap();
        let release = XpcPeerCheck::Requirement(CString::new(requirement(team)).unwrap());
        let given = XpcPeerCheck::Requirement(text.clone());
        let plan = |name: &MachServiceName, check: &XpcPeerCheck| XpcPlan {
            name: name.clone(),
            check: check.clone(),
        };
        let prod = MachServiceName::production();
        let team_xpc = |xpc| Ok(Transports::TeamId { xpc });
        let dev = |socket, xpc| Ok(Transports::Dev { socket, xpc });
        let given_socket = || SocketPlan::Given(path.clone());
        let uid = XpcPeerCheck::UidOnly;
        let rows: Vec<Row> = vec![
            (
                "TR1",
                true,
                false,
                false,
                false,
                team_xpc(plan(&prod, &release)),
            ),
            (
                "TR2",
                true,
                true,
                false,
                false,
                Err(TransportRefusal::TeamIdSocket),
            ),
            (
                "TR2",
                true,
                true,
                true,
                false,
                Err(TransportRefusal::TeamIdSocket),
            ),
            (
                "TR2",
                true,
                true,
                false,
                true,
                Err(TransportRefusal::TeamIdSocket),
            ),
            (
                "TR2",
                true,
                true,
                true,
                true,
                Err(TransportRefusal::TeamIdSocket),
            ),
            (
                "TR3",
                true,
                false,
                true,
                false,
                team_xpc(plan(&svc, &release)),
            ),
            (
                "TR4",
                true,
                false,
                false,
                true,
                team_xpc(plan(&prod, &given)),
            ),
            ("TR4", true, false, true, true, team_xpc(plan(&svc, &given))),
            (
                "TR5",
                false,
                false,
                false,
                false,
                dev(SocketPlan::Default, Some(plan(&prod, &uid))),
            ),
            ("TR6", false, true, false, false, dev(given_socket(), None)),
            (
                "TR7",
                false,
                true,
                true,
                false,
                dev(given_socket(), Some(plan(&svc, &uid))),
            ),
            (
                "TR8",
                false,
                false,
                true,
                false,
                dev(SocketPlan::Default, Some(plan(&svc, &uid))),
            ),
            (
                "TR9",
                false,
                false,
                false,
                true,
                dev(SocketPlan::Default, Some(plan(&prod, &given))),
            ),
            (
                "TR9",
                false,
                true,
                true,
                true,
                dev(given_socket(), Some(plan(&svc, &given))),
            ),
            (
                "TR9",
                false,
                false,
                true,
                true,
                dev(SocketPlan::Default, Some(plan(&svc, &given))),
            ),
            (
                "TR10",
                false,
                true,
                false,
                true,
                Err(TransportRefusal::RequirementNeedsXpc),
            ),
        ];
        let mut seen = std::collections::HashSet::new();
        for (tr, team_set, socket, service, req, want) in rows {
            assert!(
                seen.insert((team_set, socket, service, req)),
                "{tr}: listed twice"
            );
            let policy = if team_set {
                SignaturePolicy::Enforced(team)
            } else {
                SignaturePolicy::DevBuild
            };
            let got = transports(
                policy,
                socket.then_some(&path),
                service.then_some(&svc),
                req.then_some(&text),
            );
            assert_eq!(got, want, "{tr}");
            if team_set && let Ok(t) = &got {
                assert!(
                    matches!(t, Transports::TeamId { .. }),
                    "{tr}: a socket field"
                );
            }
        }
        assert_eq!(seen.len(), 16, "every combination is listed");
        assert_eq!(
            TransportRefusal::TeamIdSocket.to_string(),
            "a team-id build serves only the XPC Mach service"
        );
        assert_eq!(
            TransportRefusal::RequirementNeedsXpc.to_string(),
            "--test-peer-requirement needs an XPC listener"
        );
    }
}
