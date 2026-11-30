//! The socket server: socket directory and listener setup, the accept loop, and one task per
//! connection.

pub mod connection;
pub mod listener;
pub mod signature;
#[cfg(test)]
mod signature_tests;
pub mod socket_dir;

use std::time::Duration;

use anyhow::{Context, Result};
use ocui_core::ipc::{PeerPolicy, SocketPath, Version};
use tokio::signal::unix::{SignalKind, signal};
use tokio::task::JoinSet;

use crate::tunnel::{self, TunnelConfig};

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

/// A bound, listening socket, before the runtime starts.
#[derive(Debug)]
pub struct Bound {
    listener: std::os::unix::net::UnixListener,
    path: SocketPath,
    file_id: (u64, u64),
    settings: Settings,
    tunnel: TunnelConfig,
}

impl Bound {
    /// Replaces the Tunnel config (the production one by default).
    #[must_use]
    pub(crate) fn with_tunnel(mut self, tunnel: TunnelConfig) -> Self {
        self.tunnel = tunnel;
        self
    }

    /// Closes the listener and removes the socket file while it is still the one bound here.
    pub(crate) fn discard(self) {
        drop(self.listener);
        listener::remove_if_ours(&self.path, self.file_id);
    }
}

/// Runs the Helper on a multi-thread tokio runtime until SIGINT or SIGTERM, then stops
/// accepting, removes the socket file if it is still the one this process bound, closes the open
/// connections, tears the Tunnel down (SIGINT → 10 s → SIGTERM → 5 s → SIGKILL) and returns.
///
/// # Errors
/// When the runtime, the signal handlers or the async listener can't be set up.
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
    let listener = tokio::net::UnixListener::from_std(bound.listener)
        .context("cannot register the listener")?;
    // Task 032: the kill switch is restored (or a leftover anchor flushed) before any peer is
    // served and before `ready`.
    bound.tunnel.kill_switch().restore().await;
    let (tunnel, actor) = tunnel::spawn(bound.tunnel);
    let mut connections = JoinSet::new();
    announce_ready()?;
    tracing::info!(event = "listening", "helper listening");
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    connections.spawn(connection::handle(stream, bound.settings.clone(), tunnel.clone()));
                }
                Err(e) => tracing::warn!(event = "accept_failed", kind = ?e.kind()),
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            _ = sigint.recv() => break,
            _ = sigterm.recv() => break,
        }
    }
    drop(listener);
    listener::remove_if_ours(&bound.path, bound.file_id);
    connections.shutdown().await;
    tracing::info!(event = "stopping", "tearing the Tunnel down");
    tunnel.shutdown().await;
    drop(tunnel);
    let _ = actor.await;
    tracing::info!(event = "stopped", "helper stopped");
    Ok(())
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
