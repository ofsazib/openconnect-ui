//! The Tunnel actor (task 006): one tokio task owns the [`Machine`] and the openconnect child.
//!
//! Connections reach it only through a [`TunnelHandle`] (an `mpsc` sender), so two clients can't
//! race on the Tunnel. The actor's loop waits on the command channel, the in-flight start task,
//! the child's exit and the one teardown timer, feeds each event to the machine and carries out
//! the effects it returns. Signals go only to the child it holds (`RunningChild::signal`).

mod start;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ocui_core::ipc::{ExitKind, Reply, Secret, TunnelCommand};
use ocui_core::profile::{Profile, ProfileId};
use ocui_core::tunnel::{
    Effect, Input, Machine, SIGINT_WAIT, SIGTERM_WAIT, Stage, StartResult, Ticket,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Sleep;

use crate::platform::openconnect::{Verified, VerifyError};
use crate::platform::process::{RunningChild, Signalled};
use start::StartOutcome;

/// How long each teardown stage waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeardownTimers {
    /// After SIGINT, before SIGTERM.
    pub sigint_wait: Duration,
    /// After SIGTERM, before SIGKILL.
    pub sigterm_wait: Duration,
}

impl TeardownTimers {
    /// 10 s and 5 s.
    pub const PRODUCTION: Self = Self {
        sigint_wait: SIGINT_WAIT,
        sigterm_wait: SIGTERM_WAIT,
    };

    const fn after(self, stage: Stage) -> Option<Duration> {
        match stage {
            Stage::Int => Some(self.sigint_wait),
            Stage::Term => Some(self.sigterm_wait),
            Stage::Kill => None,
        }
    }
}

/// The verify step: the production [`crate::verify`], or a test directory's.
pub type VerifyFn = Arc<dyn Fn() -> Result<Verified, VerifyError> + Send + Sync>;

/// What the actor needs.
pub struct TunnelConfig {
    verify: VerifyFn,
    timers: TeardownTimers,
    #[cfg(test)]
    before_stdin: Option<Arc<dyn Fn(u32) + Send + Sync>>,
}

impl fmt::Debug for TunnelConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TunnelConfig")
            .field("timers", &self.timers)
            .finish_non_exhaustive()
    }
}

impl TunnelConfig {
    /// The production pins (`/Library/PrivilegedHelperTools/…`, owner root) and 10 s / 5 s.
    #[must_use]
    pub fn production() -> Self {
        Self::new(
            Arc::new(crate::platform::openconnect::verify),
            TeardownTimers::PRODUCTION,
        )
    }

    /// A config with this verify step and these timers.
    #[must_use]
    pub(crate) fn new(verify: VerifyFn, timers: TeardownTimers) -> Self {
        Self {
            verify,
            timers,
            #[cfg(test)]
            before_stdin: None,
        }
    }
}

enum Envelope {
    Command {
        cmd: TunnelCommand,
        reply: oneshot::Sender<Reply>,
    },
    Shutdown {
        done: oneshot::Sender<()>,
    },
}

/// A connection's way to the Tunnel actor.
#[derive(Debug, Clone)]
pub struct TunnelHandle {
    tx: mpsc::Sender<Envelope>,
}

impl fmt::Debug for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Command { cmd, .. } => f.debug_tuple("Command").field(cmd).finish(),
            Self::Shutdown { .. } => f.write_str("Shutdown"),
        }
    }
}

impl TunnelHandle {
    /// Sends `cmd` and waits for its reply; `None` when the actor has stopped.
    pub async fn call(&self, cmd: TunnelCommand) -> Option<Reply> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Envelope::Command { cmd, reply }).await.ok()?;
        rx.await.ok()
    }

    /// Tears the Tunnel down (if one runs) and waits until no child is left.
    pub async fn shutdown(&self) {
        let (done, rx) = oneshot::channel();
        if self.tx.send(Envelope::Shutdown { done }).await.is_ok() {
            let _ = rx.await;
        }
    }
}

/// Spawns the actor on the current tokio runtime.
#[must_use]
pub fn spawn(config: TunnelConfig) -> (TunnelHandle, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel(64);
    let actor = tokio::spawn(run(Arc::new(config), rx));
    (TunnelHandle { tx }, actor)
}

/// The actor's state outside the machine.
struct Actor {
    cfg: Arc<TunnelConfig>,
    machine: Machine,
    next_ticket: u64,
    waiting: HashMap<Ticket, oneshot::Sender<Reply>>,
    parked: Option<(Profile, Secret)>,
    profile_id: Option<ProfileId>,
    start: Option<JoinHandle<StartOutcome>>,
    child: Option<RunningChild>,
    timer: Option<(Stage, Pin<Box<Sleep>>)>,
    shutdown_waiters: Vec<oneshot::Sender<()>>,
    finished: bool,
}

async fn run(cfg: Arc<TunnelConfig>, mut rx: mpsc::Receiver<Envelope>) {
    let mut a = Actor {
        cfg,
        machine: Machine::new(),
        next_ticket: 0,
        waiting: HashMap::new(),
        parked: None,
        profile_id: None,
        start: None,
        child: None,
        timer: None,
        shutdown_waiters: Vec::new(),
        finished: false,
    };
    while !a.finished {
        tokio::select! {
            envelope = rx.recv() => match envelope {
                Some(Envelope::Command { cmd, reply }) => a.on_command(cmd, reply),
                Some(Envelope::Shutdown { done }) => {
                    a.shutdown_waiters.push(done);
                    a.feed(Input::Shutdown);
                }
                None => break,
            },
            outcome = wait_start(&mut a.start) => {
                a.start = None;
                a.on_started(outcome.unwrap_or(StartOutcome::SpawnFailed));
            }
            kind = wait_child(&mut a.child) => {
                a.child = None;
                tracing::info!(
                    event = "tunnel_exited",
                    profile_id = ?a.profile_id,
                    code_or_signal = ?kind
                );
                a.feed(Input::ChildExited(kind));
            }
            stage = wait_timer(&mut a.timer) => {
                a.timer = None;
                a.feed(Input::Deadline(stage));
            }
        }
    }
    for done in a.shutdown_waiters.drain(..) {
        let _ = done.send(());
    }
}

async fn wait_start(
    start: &mut Option<JoinHandle<StartOutcome>>,
) -> Result<StartOutcome, tokio::task::JoinError> {
    match start {
        Some(handle) => handle.await,
        None => std::future::pending().await,
    }
}

async fn wait_child(child: &mut Option<RunningChild>) -> ExitKind {
    match child {
        Some(child) => child.wait().await,
        None => std::future::pending().await,
    }
}

async fn wait_timer(timer: &mut Option<(Stage, Pin<Box<Sleep>>)>) -> Stage {
    match timer {
        Some((stage, sleep)) => {
            sleep.as_mut().await;
            *stage
        }
        None => std::future::pending().await,
    }
}

impl Actor {
    fn ticket(&mut self, reply: oneshot::Sender<Reply>) -> Ticket {
        self.next_ticket += 1;
        let ticket = Ticket(self.next_ticket);
        self.waiting.insert(ticket, reply);
        ticket
    }

    fn on_command(&mut self, cmd: TunnelCommand, reply: oneshot::Sender<Reply>) {
        let ticket = self.ticket(reply);
        let input = match cmd {
            TunnelCommand::Connect { profile, secret } => {
                let profile_id = profile.id();
                // Parked for `Effect::Start`; dropped (the secret zeroized) below when the
                // machine refuses the Connect.
                self.parked = Some((profile, secret));
                Input::Connect { ticket, profile_id }
            }
            TunnelCommand::Disconnect => Input::Disconnect { ticket },
            TunnelCommand::Status => Input::Status { ticket },
        };
        self.feed(input);
        self.parked = None;
    }

    fn on_started(&mut self, outcome: StartOutcome) {
        let result = match outcome {
            StartOutcome::Started(child, since) => {
                tracing::info!(
                    event = "tunnel_started",
                    profile_id = ?self.profile_id,
                    pid = child.id()
                );
                self.child = Some(child);
                StartResult::Started { since }
            }
            StartOutcome::StdinFailed(child) => {
                tracing::warn!(event = "tunnel_stdin_failed", profile_id = ?self.profile_id);
                self.child = Some(child);
                StartResult::StdinFailed
            }
            StartOutcome::Unavailable(reason) => StartResult::Unavailable(reason),
            StartOutcome::SpawnFailed => {
                tracing::warn!(event = "tunnel_spawn_failed", profile_id = ?self.profile_id);
                StartResult::SpawnFailed
            }
        };
        self.feed(Input::StartFinished(result));
    }

    fn feed(&mut self, input: Input) {
        for effect in self.machine.handle(input) {
            self.apply(effect);
        }
    }

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::Reply { ticket, reply } => {
                if let Some(tx) = self.waiting.remove(&ticket) {
                    let _ = tx.send(reply);
                }
            }
            Effect::Start => match self.parked.take() {
                Some((profile, secret)) => {
                    self.profile_id = Some(profile.id());
                    let cfg = Arc::clone(&self.cfg);
                    self.start = Some(tokio::spawn(start::start(cfg, profile, secret)));
                }
                // Only a `Connect` parks a request and only a `Connect` yields `Start`; should
                // that ever not hold, the start fails instead of leaving the machine `Starting`.
                None => self.feed(Input::StartFinished(StartResult::SpawnFailed)),
            },
            Effect::Signal(stage) => {
                let sent = self
                    .child
                    .as_ref()
                    .map_or(Signalled::NoChild, |c| c.signal(stage));
                match sent {
                    Signalled::Sent => tracing::info!(
                        event = "teardown_signal",
                        profile_id = ?self.profile_id,
                        signal = ?stage
                    ),
                    Signalled::NoChild => {
                        tracing::debug!(event = "signal_skipped", signal = ?stage);
                    }
                }
            }
            Effect::SetTimer(stage) => {
                self.timer = self
                    .cfg
                    .timers
                    .after(stage)
                    .map(|d| (stage, Box::pin(tokio::time::sleep(d))));
            }
            Effect::CancelTimer => self.timer = None,
            Effect::WarnKilled => {
                tracing::warn!(event = "teardown_killed", profile_id = ?self.profile_id);
            }
            Effect::ShutdownDone => self.finished = true,
        }
    }
}
