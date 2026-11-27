//! The fingerprint probe (task 013): verify, spawn openconnect with 005's `AuthInput::None` argv
//! (no secret flag, `--servercert=PROBE_PIN`), close its stdin unwritten, and wait for 007's
//! `CertMismatch` line.
//!
//! Outcomes (closed): the first `CertMismatch { pin }` → [`ProbeEnd::Pin`] (`pin = PROBE_PIN` →
//! `Failed(Network)`); every other signal is ignored; the signal channel ending (both output
//! streams at EOF), or the child exiting and then [`DRAIN_GRACE`] passing, with no mismatch →
//! `Failed(Network)`; the deadline (from the spawn) → `Failed(Timeout)`; the cancel (the Helper
//! stops) → `Failed(Shutdown)`. `verify()` refused → `Unavailable`; the spawn failed →
//! `SpawnFailed`. Then the child, if still unreaped, gets SIGKILL and is reaped before this
//! returns (it holds no Tunnel: its TLS check never passed). The probe holds no secret: its
//! command has none and it never writes stdin.

use std::sync::Arc;

use ocui_core::ipc::ProbeFailure;
use ocui_core::openconnect::{AuthInput, OutputMode, PROBE_PIN, ProfileEnv, Signal, args};
use ocui_core::profile::Profile;
use ocui_core::tunnel::{ProbeEnd, Stage};
use tokio::sync::oneshot;

use super::{DRAIN_GRACE, TunnelConfig};
use crate::platform::process::{self, Spawned};

/// Runs one probe of `profile`; see the module docs.
pub(crate) async fn run(
    cfg: Arc<TunnelConfig>,
    profile: Profile,
    mut cancel: oneshot::Receiver<()>,
) -> ProbeEnd {
    let verify = Arc::clone(&cfg.verify);
    let verified = match tokio::task::spawn_blocking(move || verify()).await {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return ProbeEnd::Unavailable(super::start::reason_of(e)),
        Err(_) => return ProbeEnd::SpawnFailed,
    };
    let argv = args::build(profile.fields(), AuthInput::None);
    // The same environment as a `Connect` (task 025, D10; task 026: with DNS): one spawn path.
    let env = ProfileEnv::of(profile.fields());
    let Ok(Spawned {
        mut child,
        stdin,
        mut signals,
    }) = process::spawn(&verified, argv, &env, OutputMode::of(AuthInput::None))
    else {
        return ProbeEnd::SpawnFailed;
    };
    // Nothing is written: openconnect reads EOF on stdin.
    drop(stdin);
    tracing::info!(event = "probe_started", profile_id = %profile.id(), pid = child.id());
    let deadline = tokio::time::sleep(cfg.probe_deadline);
    tokio::pin!(deadline);
    let mut exited = false;
    let mut grace: Option<std::pin::Pin<Box<tokio::time::Sleep>>> = None;
    let end = loop {
        tokio::select! {
            signal = signals.recv() => match signal {
                Some(Signal::CertMismatch { pin }) => {
                    break if pin.as_str() == PROBE_PIN {
                        ProbeEnd::Failed(ProbeFailure::Network)
                    } else {
                        ProbeEnd::Pin(pin)
                    };
                }
                Some(_) => {}
                None => break ProbeEnd::Failed(ProbeFailure::Network),
            },
            _ = child.wait(), if !exited => {
                exited = true;
                grace = Some(Box::pin(tokio::time::sleep(DRAIN_GRACE)));
            }
            () = async {
                match grace.as_mut() {
                    Some(g) => g.as_mut().await,
                    None => std::future::pending().await,
                }
            } => break ProbeEnd::Failed(ProbeFailure::Network),
            () = &mut deadline => break ProbeEnd::Failed(ProbeFailure::Timeout),
            _ = &mut cancel => break ProbeEnd::Failed(ProbeFailure::Shutdown),
        }
    };
    if !exited {
        child.signal(Stage::Kill);
        let _ = child.wait().await;
    }
    let kind = match &end {
        ProbeEnd::Pin(_) => "pin",
        ProbeEnd::Failed(r) => r.kind(),
        ProbeEnd::Unavailable(_) => "unavailable",
        ProbeEnd::SpawnFailed => "spawn_failed",
    };
    tracing::info!(event = "probe_ended", profile_id = %profile.id(), outcome = kind);
    end
}
