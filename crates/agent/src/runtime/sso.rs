//! The SSO sign-in (task 020): runs `openconnect --authenticate` as the user through a
//! [`Launcher`], reads the Session cookie from its stdout (`ocui_core::openconnect::sso`), then
//! sends 008's `Connect { secret: Cookie }` to the Helper.
//!
//! [`sso_task`] steps and outcomes (closed table):
//!
//! | step result | outcome | Helper frame | keeper |
//! | --- | --- | --- | --- |
//! | `launch` → `Unavailable(_)` (the pinned binary failed the pin check) | `Notice(OpenconnectUnavailable)` | none | none |
//! | `launch` → `Spawn(_)`, or the blocking task failed | `Notice(SpawnFailed)` | none | none |
//! | `launch` → `Closed` (the [`KillCell`] was closed: the Agent quits) | `SignInCancelled` | none | none |
//! | (after a launch) | `UiMsg::SignInStarted(click)` | — | — |
//! | cancel (checked first in each poll) | `SignInCancelled`, child killed | none | none |
//! | the deadline (from the launch) | `Notice(SignInTimedOut)`, child killed | none | none |
//! | stdout EOF, no cookie | `Notice(SignInFailed)`, child killed | none | none |
//! | a cookie → child killed, frame encoded | encode error → `Failed` | none | none |
//! | then the cancel is set (or its sender gone), or the cell closed | `SignInCancelled` | none | none |
//! | then | `connect::outcome_of(reply)` | one `Connect { Secret::Cookie }` | `UserConnect`, then `Issued`, before the write |
//!
//! The cancel is a `oneshot`: a sent value or a dropped sender both cancel. The child is killed
//! (one `ChildControl::kill`, idempotent) on every end, and again when the [`SignInChild`] is
//! dropped (the task itself dropped: runtime shutdown).
//!
//! [`KillCell`]: the controller's handle on the running child (plan fix F1). [`KillCell::spawn_with`]
//! runs the spawn under the cell's lock unless the cell is closed (then nothing is spawned:
//! `Closed`) and registers the new child before the lock is released; [`KillCell::close`] sets
//! `closed` and kills a registered child. So a child spawned before `close` is killed by it,
//! and no child is spawned after it. The lock is held for the spawn itself (`fork`/`exec`) and
//! for a flag and `Option` update; `close` on the main thread may wait for a spawn in progress.
//!
//! Log lines (closed): `sso_started` (id), `sso_ended` (id, `end` kind, `dropped_lines`),
//! `sso_openconnect_refused` (id, the pin reason label), `sso_spawn_failed` (id, error kind).
//! No line, outcome or error holds the cookie, a URL or an output line.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::runtime::link::HelperEndpoint;
use ocui_core::ipc::Secret;
use ocui_core::openconnect::PinReason;
use ocui_core::openconnect::sso::{AuthArgs, SignInEnd, SignInReader, authenticate_args};
use ocui_core::profile::{ProfileId, SsoProfile};
use ocui_core::ui_model::{ConnectOutcome, Notice};
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::sync::oneshot;

use super::connect::{ClickResult, connect_frame, outcome_kind, outcome_of};
use super::cookies::{KeeperMsg, KeeperSender};
use super::helper_client;
use super::{UiMsg, UiSink, spawn_blocking_traced};

/// Stops a sign-in child: `kill` sends it (and its process group) `SIGKILL`; calling it again
/// does nothing new.
pub trait ChildControl: Send + Sync {
    /// Kills the child and its process group (idempotent).
    fn kill(&self);
}

/// A running sign-in process: its stdout and its control. Dropping it kills the child.
pub struct SignInChild {
    pub(crate) stdout: Box<dyn AsyncRead + Send + Unpin>,
    control: Arc<dyn ChildControl>,
}

impl SignInChild {
    /// A child from its stdout and control.
    #[must_use]
    pub fn new(stdout: Box<dyn AsyncRead + Send + Unpin>, control: Arc<dyn ChildControl>) -> Self {
        Self { stdout, control }
    }
}

impl Drop for SignInChild {
    fn drop(&mut self) {
        self.control.kill();
    }
}

impl std::fmt::Debug for SignInChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignInChild")
    }
}

/// Why a launch started nothing (closed list). `Display` names the kind only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    /// The pinned openconnect failed the pin check.
    #[error("pinned openconnect refused: {0}")]
    Unavailable(PinReason),
    /// The spawn failed.
    #[error("sign-in process could not start ({0:?})")]
    Spawn(io::ErrorKind),
    /// The [`KillCell`] was closed before the spawn (the Agent quits).
    #[error("sign-in closed before it started")]
    Closed,
}

#[derive(Default)]
struct CellState {
    control: Option<Arc<dyn ChildControl>>,
    closed: bool,
}

/// The controller's handle on one sign-in's child (see the module docs).
#[derive(Default)]
pub struct KillCell(Mutex<CellState>);

impl std::fmt::Debug for KillCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KillCell")
    }
}

impl KillCell {
    /// An open cell with no child.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, CellState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `spawn` under the lock unless the cell is closed, and registers the child it
    /// returns before the lock is released.
    ///
    /// # Errors
    /// [`LaunchError::Closed`] when the cell is closed (`spawn` is not called); `spawn`'s error.
    pub fn spawn_with(
        &self,
        spawn: impl FnOnce() -> Result<SignInChild, LaunchError>,
    ) -> Result<SignInChild, LaunchError> {
        let mut state = self.state();
        if state.closed {
            return Err(LaunchError::Closed);
        }
        let child = spawn()?;
        state.control = Some(Arc::clone(&child.control));
        Ok(child)
    }

    /// Registers `child`'s control when it is not yet; `false` when the cell is closed (the child
    /// is then killed).
    pub fn register(&self, child: &SignInChild) -> bool {
        let mut state = self.state();
        if state.closed {
            drop(state);
            child.control.kill();
            return false;
        }
        state.control = Some(Arc::clone(&child.control));
        true
    }

    /// Closes the cell: kills a registered child, and no later spawn runs (idempotent).
    pub fn close(&self) {
        let control = {
            let mut state = self.state();
            state.closed = true;
            state.control.clone()
        };
        if let Some(c) = control {
            c.kill();
        }
    }

    /// Whether the cell is closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.state().closed
    }
}

/// Starts the sign-in process. Blocking (a pin check and a spawn): [`sso_task`] calls it in
/// `spawn_blocking`.
pub trait Launcher: Send + Sync + 'static {
    /// Checks the pinned openconnect, then spawns it with `args` through
    /// [`KillCell::spawn_with`] of `cell`.
    ///
    /// # Errors
    /// The [`LaunchError`]; nothing runs then.
    fn launch(&self, args: &AuthArgs, cell: &KillCell) -> Result<SignInChild, LaunchError>;
}

/// What [`sso_task`] needs besides the Profile and its click.
#[derive(Clone)]
pub struct SignInDeps {
    /// The Helper endpoint.
    pub helper: HelperEndpoint,
    /// The launcher.
    pub launcher: Arc<dyn Launcher>,
    /// The cookie keeper.
    pub keeper: KeeperSender,
    /// Where the task announces `SignInStarted` (and `connect_frame` its `ConnectBuilt`).
    pub sink: Arc<dyn UiSink>,
    /// The sign-in deadline ([`ocui_core::openconnect::sso::SSO_DEADLINE`] in the app).
    pub deadline: Duration,
}

impl std::fmt::Debug for SignInDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInDeps")
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}

/// Reads `stdout` until a cookie, EOF, the deadline or the cancel (checked first).
async fn read_until(
    stdout: &mut (dyn AsyncRead + Send + Unpin),
    reader: &mut SignInReader,
    deadline: Duration,
    cancel: &mut oneshot::Receiver<()>,
) -> SignInEnd {
    let timer = tokio::time::sleep(deadline);
    tokio::pin!(timer);
    let mut buf = vec![0u8; 8192];
    loop {
        tokio::select! {
            biased;
            _ = &mut *cancel => return SignInEnd::Cancelled,
            () = &mut timer => return SignInEnd::TimedOut,
            read = stdout.read(&mut buf) => match read {
                Ok(0) | Err(_) => {
                    reader.finish();
                    return SignInEnd::Exited;
                }
                Ok(n) => {
                    let got = reader.feed(&buf[..n]);
                    ocui_core::redact::Zeroize::zeroize(&mut buf[..n]);
                    if let Some(cookie) = got {
                        return SignInEnd::Cookie(cookie);
                    }
                }
            },
        }
    }
}

/// Runs the sign-in of `profile` for its click and sends its outcome through `result` (see the
/// module docs).
pub async fn sso_task(
    deps: SignInDeps,
    profile: SsoProfile,
    cell: Arc<KillCell>,
    cancel: oneshot::Receiver<()>,
    result: ClickResult,
) {
    let id = profile.pinned().profile().id();
    let outcome = sign_in(&deps, profile, &cell, cancel, &result).await;
    tracing::info!(event = "connect_outcome", profile_id = %id, outcome = outcome_kind(outcome));
    result.send(outcome);
}

async fn sign_in(
    deps: &SignInDeps,
    profile: SsoProfile,
    cell: &Arc<KillCell>,
    mut cancel: oneshot::Receiver<()>,
    result: &ClickResult,
) -> ConnectOutcome {
    let id = profile.pinned().profile().id();
    let args = authenticate_args(&profile);
    let launcher = Arc::clone(&deps.launcher);
    let task_cell = Arc::clone(cell);
    let spawned = spawn_blocking_traced(move || launcher.launch(&args, &task_cell)).await;
    let mut child = match spawned {
        Ok(Ok(child)) => child,
        Ok(Err(LaunchError::Unavailable(reason))) => {
            tracing::warn!(event = "sso_openconnect_refused", profile_id = %id, reason = reason.as_str());
            return ended(
                id,
                "unavailable",
                0,
                ConnectOutcome::Notice(Notice::OpenconnectUnavailable),
            );
        }
        Ok(Err(LaunchError::Spawn(kind))) => {
            tracing::warn!(event = "sso_spawn_failed", profile_id = %id, error = ?kind);
            return ended(
                id,
                "spawn_failed",
                0,
                ConnectOutcome::Notice(Notice::SpawnFailed),
            );
        }
        Ok(Err(LaunchError::Closed)) => {
            return ended(id, "cancelled", 0, ConnectOutcome::SignInCancelled);
        }
        Err(_) => {
            tracing::warn!(event = "sso_spawn_failed", profile_id = %id, error = "task_failed");
            return ended(
                id,
                "spawn_failed",
                0,
                ConnectOutcome::Notice(Notice::SpawnFailed),
            );
        }
    };
    if !cell.register(&child) {
        return ended(id, "cancelled", 0, ConnectOutcome::SignInCancelled);
    }
    tracing::info!(event = "sso_started", profile_id = %id);
    let _ = deps.sink.send(UiMsg::SignInStarted(result.click()));
    let mut reader = SignInReader::new();
    let end = read_until(&mut *child.stdout, &mut reader, deps.deadline, &mut cancel).await;
    child.control.kill();
    let dropped = reader.dropped_lines();
    let cookie = match end {
        SignInEnd::Cookie(c) => c,
        SignInEnd::Exited => {
            return ended(
                id,
                "exited",
                dropped,
                ConnectOutcome::Notice(Notice::SignInFailed),
            );
        }
        SignInEnd::TimedOut => {
            return ended(
                id,
                "timed_out",
                dropped,
                ConnectOutcome::Notice(Notice::SignInTimedOut),
            );
        }
        SignInEnd::Cancelled => {
            return ended(id, "cancelled", dropped, ConnectOutcome::SignInCancelled);
        }
    };
    drop(child);
    let Ok(frame) = connect_frame(
        profile.into_pinned(),
        Secret::Cookie(cookie.clone()),
        &*deps.sink,
    ) else {
        return ended(id, "cookie", dropped, ConnectOutcome::Failed);
    };
    if !matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty)) || cell.is_closed() {
        return ended(id, "cancelled", dropped, ConnectOutcome::SignInCancelled);
    }
    let _ = deps.keeper.send(KeeperMsg::UserConnect { profile_id: id });
    let _ = deps.keeper.send(KeeperMsg::Issued {
        profile_id: id,
        cookie,
    });
    tracing::info!(event = "sso_ended", profile_id = %id, end = "cookie", dropped_lines = dropped);
    tracing::info!(event = "connect_sent", profile_id = %id);
    let reply = helper_client::command_frame(&deps.helper, &frame).await;
    if let Err(e) = &reply {
        tracing::warn!(event = "connect_failed", profile_id = %id, error = e.kind());
    }
    outcome_of(&reply)
}

/// Logs `sso_ended` and returns `outcome`.
fn ended(
    id: ProfileId,
    end: &'static str,
    dropped: u64,
    outcome: ConnectOutcome,
) -> ConnectOutcome {
    tracing::info!(event = "sso_ended", profile_id = %id, end, dropped_lines = dropped);
    outcome
}

#[cfg(test)]
#[path = "sso_tests.rs"]
mod tests;
