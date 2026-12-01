//! The Tunnel actor (tasks 006, 007): one tokio task owns the [`Machine`] and the openconnect
//! child.
//!
//! Connections reach it only through a [`TunnelHandle`] (an `mpsc` sender), so two clients can't
//! race on the Tunnel. The actor's loop waits on the command channel, the in-flight start task,
//! the child's exit, the child's output signals, the drain grace and the one teardown timer, feeds
//! each event to the machine and carries out the effects it returns. Signals go only to the child
//! it holds (`RunningChild::signal`, and `RunningChild::reconnect` for a `Kick`, task 014). A
//! `Kick` is answered by the actor from the send result: `Kicked` when SIGUSR2 was sent,
//! `Refused { NotConnected }` when no unreaped child was left.
//!
//! When the child is reaped the actor disarms the teardown timer and feeds `ChildExited` only once
//! both output drains reached EOF (every signal of the run is in), or [`DRAIN_GRACE`] after the
//! reap. Each [`Effect::Publish`] and [`Effect::RequestOtp`] goes to a `broadcast` channel of
//! [`SUBSCRIBER_QUEUE`] events ([`StreamEvent`], in the machine's order);
//! [`TunnelHandle::subscribe`] takes the current state and a receiver in one actor step, and is
//! refused with [`IpcError::TooManySubscribers`] while [`MAX_SUBSCRIBERS`] receivers exist.
//!
//! The fingerprint probe (task 013): `Effect::StartProbe` spawns `probe::run` for the parked
//! Profile with a cancel channel; the actor feeds its [`ProbeEnd`] back as
//! `Input::ProbeFinished`; `Effect::StopProbe` (Helper shutdown) fires the cancel, and the probe
//! kills and reaps its child before it ends.
//!
//! Session cookies (task 008) never go on that `broadcast` channel (its ring buffer would keep a
//! copy until later sends overwrite it). Each [`Subscription`] gets its own cookie queue of
//! [`COOKIE_QUEUE`]; on [`Effect::IssueCookie`] the actor `try_send`s one clone to each live
//! queue, then drops its own copy. A cookie that finds no live queue, or a full one, adds one to
//! [`TunnelHandle::cookies_undelivered`] and is not logged.
//!
//! The code prompt (task 018): a password run's stdin stays with the actor after the password; it
//! is dropped (closed) on the first of: the answer written ([`Effect::WriteOtp`], in a spawned
//! task), any teardown signal sent, the child reaped. A `ProvideOtp`'s code is parked for the one
//! machine step and dropped (zeroized) right after it unless `WriteOtp` took it. The code timer is
//! its own slot of [`TunnelConfig`]'s `otp_wait` ([`OTP_WAIT`] in production).
//!
//! The kill switch (task 032): the actor sends the kill-switch worker
//! ([`crate::killswitch::KillSwitchHandle`]) an `Arm` (a Profile with `kill_switch`) or a
//! `Disarm` (one without) at [`Effect::Start`], whose reply the start task awaits before
//! `verify()`; a `Clear` before feeding each `Disconnect`; a `Reload` before feeding each
//! `Kick`; and a `Clear` for [`Effect::ClearKillSwitch`] (`KillSwitchOff`), answered by a spawned
//! task from its result. The worker's status reaches the machine as `Input::KillSwitch`, and each
//! [`Effect::PublishKillSwitch`] goes to the `broadcast` channel as [`StreamEvent::KillSwitch`].

#[cfg(test)]
mod killswitch_tests;
mod probe;
mod start;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use std::time::{SystemTime, UNIX_EPOCH};

use ocui_core::credentials::SessionCookie;
use ocui_core::ipc::{
    ExitKind, IpcError, MAX_SUBSCRIBERS, OtpCode, OtpLabel, Reply, SUBSCRIBER_QUEUE, Secret,
    TunnelCommand, TunnelState,
};
use ocui_core::killswitch::{ARM_WAIT, ArmRequest, KillSwitchStatus};
use ocui_core::openconnect::Signal;
use ocui_core::profile::{Profile, ProfileId};
use ocui_core::tunnel::{
    Effect, Input, Machine, OTP_WAIT, PROBE_DEADLINE, ProbeEnd, SIGHUP_WAIT, SIGINT_WAIT,
    SIGTERM_WAIT, Stage, StartResult, Ticket,
};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Sleep;

use crate::killswitch::{KillSwitchConfig, KillSwitchHandle};
use crate::platform::openconnect::{Verified, VerifyError};
use crate::platform::process::{self, GatedStdin, RunningChild, Signalled};
use start::{KsWait, StartOutcome};

/// How long each teardown stage waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeardownTimers {
    /// After SIGHUP (a `Suspend`, task 014), before SIGTERM.
    pub sighup_wait: Duration,
    /// After SIGINT, before SIGTERM.
    pub sigint_wait: Duration,
    /// After SIGTERM, before SIGKILL.
    pub sigterm_wait: Duration,
}

impl TeardownTimers {
    /// 5 s (SIGHUP), 10 s (SIGINT) and 5 s (SIGTERM).
    pub const PRODUCTION: Self = Self {
        sighup_wait: SIGHUP_WAIT,
        sigint_wait: SIGINT_WAIT,
        sigterm_wait: SIGTERM_WAIT,
    };

    const fn after(self, stage: Stage) -> Option<Duration> {
        match stage {
            Stage::Hup => Some(self.sighup_wait),
            Stage::Int => Some(self.sigint_wait),
            Stage::Term => Some(self.sigterm_wait),
            Stage::Kill => None,
        }
    }
}

/// How long after the child's reap the actor waits for its output drains before it reports the
/// exit.
pub const DRAIN_GRACE: Duration = Duration::from_secs(1);

/// The verify step: the production [`crate::verify`], or a test directory's.
pub type VerifyFn = Arc<dyn Fn() -> Result<Verified, VerifyError> + Send + Sync>;

/// What the actor needs.
pub struct TunnelConfig {
    verify: VerifyFn,
    timers: TeardownTimers,
    drain_grace: Duration,
    otp_wait: Duration,
    probe_deadline: Duration,
    kill_switch: KillSwitchHandle,
    arm_wait: Duration,
    #[cfg(test)]
    before_stdin: Option<Arc<dyn Fn(u32) + Send + Sync>>,
}

impl fmt::Debug for TunnelConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TunnelConfig")
            .field("timers", &self.timers)
            .field("drain_grace", &self.drain_grace)
            .field("otp_wait", &self.otp_wait)
            .field("probe_deadline", &self.probe_deadline)
            .finish_non_exhaustive()
    }
}

impl TunnelConfig {
    /// The production copy (`/Library/PrivilegedHelperTools/<bundle id>/openconnect/`, owner
    /// root:wheel; task 031) and 10 s / 5 s.
    #[must_use]
    pub fn production() -> Self {
        Self::new(
            Arc::new(crate::platform::openconnect::verify),
            TeardownTimers::PRODUCTION,
        )
    }

    /// A config with this verify step and these timers, [`DRAIN_GRACE`], [`PROBE_DEADLINE`] and
    /// [`OTP_WAIT`].
    #[must_use]
    pub(crate) fn new(verify: VerifyFn, timers: TeardownTimers) -> Self {
        Self {
            verify,
            timers,
            drain_grace: DRAIN_GRACE,
            otp_wait: OTP_WAIT,
            probe_deadline: PROBE_DEADLINE,
            kill_switch: crate::killswitch::spawn(&KillSwitchConfig::Unavailable),
            arm_wait: ARM_WAIT,
            #[cfg(test)]
            before_stdin: None,
        }
    }

    /// This config with the kill-switch worker `handle` (task 032; the default has none) and
    /// its arm wait ([`KillSwitchHandle::arm_wait`]), so the start task never gives up before
    /// the worker's own operation budgets run out.
    #[must_use]
    pub fn with_kill_switch(mut self, handle: KillSwitchHandle) -> Self {
        self.arm_wait = handle.arm_wait();
        self.kill_switch = handle;
        self
    }

    /// The kill-switch worker.
    #[must_use]
    pub const fn kill_switch(&self) -> &KillSwitchHandle {
        &self.kill_switch
    }

    /// This config with the arm wait `d` (tests shorten it).
    #[cfg(test)]
    pub(crate) const fn with_arm_wait(mut self, d: Duration) -> Self {
        self.arm_wait = d;
        self
    }

    /// This config with the probe deadline `d` (tests shorten it).
    #[cfg(test)]
    pub(crate) const fn with_probe_deadline(mut self, d: Duration) -> Self {
        self.probe_deadline = d;
        self
    }
}

#[allow(
    clippy::large_enum_variant,
    reason = "one envelope per IPC command on a bounded channel; `Command` holds the Profile, which grew with task 025's routing lists"
)]
enum Envelope {
    Command {
        cmd: TunnelCommand,
        reply: oneshot::Sender<Reply>,
    },
    Subscribe {
        reply: oneshot::Sender<Result<Subscription, IpcError>>,
    },
    Shutdown {
        done: oneshot::Sender<()>,
    },
}

/// How many Session cookies one subscriber's queue holds before a new one is dropped (counted).
pub const COOKIE_QUEUE: usize = 4;

/// A Session cookie openconnect printed for the running Profile (task 008).
#[derive(Debug)]
pub struct CookieIssued {
    /// The Profile the Tunnel runs.
    pub profile_id: ProfileId,
    /// The cookie.
    pub cookie: SessionCookie,
}

/// An event of the `broadcast` channel (task 018): a published state, or a code request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// The wire state changed to this.
    State(TunnelState),
    /// openconnect asks for a one-time code for this Profile.
    OtpRequested {
        /// The Profile the Tunnel runs.
        profile_id: ProfileId,
        /// The prompt's label.
        label: OtpLabel,
    },
    /// The kill switch changed to this (task 032).
    KillSwitch(KillSwitchStatus),
}

/// A subscription: the state when it was taken, then every published state in order, and every
/// Session cookie issued after it.
#[derive(Debug)]
pub struct Subscription {
    /// The state when the subscription was taken.
    pub first: TunnelState,
    /// The kill switch when the subscription was taken (task 032).
    pub first_kill_switch: KillSwitchStatus,
    /// Each state and code request published after it; `Lagged` once more than
    /// [`SUBSCRIBER_QUEUE`] are unread.
    pub events: broadcast::Receiver<StreamEvent>,
    /// Each Session cookie issued after it (at most [`COOKIE_QUEUE`] unread).
    pub cookies: mpsc::Receiver<CookieIssued>,
}

/// A connection's way to the Tunnel actor.
#[derive(Debug, Clone)]
pub struct TunnelHandle {
    tx: mpsc::Sender<Envelope>,
    undelivered: Arc<AtomicU64>,
}

impl fmt::Debug for Envelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Command { cmd, .. } => f.debug_tuple("Command").field(cmd).finish(),
            Self::Subscribe { .. } => f.write_str("Subscribe"),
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

    /// Subscribes to the Tunnel's state; `None` when the actor has stopped.
    pub async fn subscribe(&self) -> Option<Result<Subscription, IpcError>> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Envelope::Subscribe { reply }).await.ok()?;
        rx.await.ok()
    }

    /// The Session cookies that reached no subscriber (none subscribed, or its queue was full),
    /// saturating.
    #[must_use]
    pub fn cookies_undelivered(&self) -> u64 {
        self.undelivered.load(Ordering::SeqCst)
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
    let undelivered = Arc::new(AtomicU64::new(0));
    let actor = tokio::spawn(run(Arc::new(config), rx, Arc::clone(&undelivered)));
    (TunnelHandle { tx, undelivered }, actor)
}

/// The actor's state outside the machine.
struct Actor {
    cfg: Arc<TunnelConfig>,
    machine: Machine,
    next_ticket: u64,
    waiting: HashMap<Ticket, oneshot::Sender<Reply>>,
    parked: Option<(Profile, Secret)>,
    parked_probe: Option<Profile>,
    probe: Option<JoinHandle<ProbeEnd>>,
    probe_cancel: Option<oneshot::Sender<()>>,
    profile_id: Option<ProfileId>,
    start: Option<JoinHandle<StartOutcome>>,
    child: Option<RunningChild>,
    signals: Option<mpsc::Receiver<Signal>>,
    exit_pending: Option<ExitKind>,
    grace: Option<Pin<Box<Sleep>>>,
    events: broadcast::Sender<StreamEvent>,
    stdin: Option<GatedStdin>,
    otp_code: Option<OtpCode>,
    otp_timer: Option<Pin<Box<Sleep>>>,
    cookie_queues: Vec<mpsc::Sender<CookieIssued>>,
    undelivered: Arc<AtomicU64>,
    timer: Option<(Stage, Pin<Box<Sleep>>)>,
    shutdown_waiters: Vec<oneshot::Sender<()>>,
    finished: bool,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[allow(
    clippy::too_many_lines,
    reason = "one select loop over every event source of the actor (task 032 added the kill switch's)"
)]
async fn run(
    cfg: Arc<TunnelConfig>,
    mut rx: mpsc::Receiver<Envelope>,
    undelivered: Arc<AtomicU64>,
) {
    let mut a = Actor {
        cfg,
        machine: Machine::new(),
        next_ticket: 0,
        waiting: HashMap::new(),
        parked: None,
        parked_probe: None,
        probe: None,
        probe_cancel: None,
        profile_id: None,
        start: None,
        child: None,
        signals: None,
        exit_pending: None,
        grace: None,
        events: broadcast::channel(SUBSCRIBER_QUEUE).0,
        stdin: None,
        otp_code: None,
        otp_timer: None,
        cookie_queues: Vec::new(),
        undelivered,
        timer: None,
        shutdown_waiters: Vec::new(),
        finished: false,
    };
    let mut ks_status = Some(a.cfg.kill_switch.status_rx());
    if let Some(rx) = ks_status.as_mut() {
        let first = *rx.borrow_and_update();
        a.feed(Input::KillSwitch(first));
    }
    while !a.finished {
        tokio::select! {
            changed = wait_kill_switch(&mut ks_status) => match changed {
                Some(status) => a.feed(Input::KillSwitch(status)),
                None => ks_status = None,
            },
            envelope = rx.recv() => match envelope {
                Some(Envelope::Command { cmd, reply }) => a.on_command(cmd, reply),
                Some(Envelope::Subscribe { reply }) => {
                    let _ = reply.send(a.subscribe());
                }
                Some(Envelope::Shutdown { done }) => {
                    a.shutdown_waiters.push(done);
                    a.feed(Input::Shutdown);
                }
                None => break,
            },
            end = wait_probe(&mut a.probe) => {
                a.probe = None;
                a.probe_cancel = None;
                a.feed(Input::ProbeFinished(end.unwrap_or(ProbeEnd::SpawnFailed)));
            }
            outcome = wait_start(&mut a.start) => {
                a.start = None;
                a.on_started(outcome.unwrap_or(StartOutcome::SpawnFailed));
            }
            kind = wait_child(&mut a.child) => {
                a.child = None;
                a.timer = None;
                a.stdin = None;
                tracing::info!(
                    event = "tunnel_exited",
                    profile_id = ?a.profile_id,
                    code_or_signal = ?kind
                );
                a.exit_pending = Some(kind);
                if a.signals.is_some() {
                    a.grace = Some(Box::pin(tokio::time::sleep(a.cfg.drain_grace)));
                } else {
                    a.finish_exit();
                }
            }
            signal = recv_signal(&mut a.signals) => {
                if let Some(signal) = signal {
                    a.feed(Input::Signal { signal, at: now_unix_secs() });
                } else {
                    a.signals = None;
                    a.finish_exit();
                }
            }
            () = wait_grace(&mut a.grace) => {
                tracing::debug!(event = "drain_grace_expired", profile_id = ?a.profile_id);
                a.signals = None;
                a.finish_exit();
            }
            stage = wait_timer(&mut a.timer) => {
                a.timer = None;
                a.feed(Input::Deadline(stage));
            }
            () = wait_grace(&mut a.otp_timer) => {
                a.otp_timer = None;
                tracing::info!(event = "otp_timeout", profile_id = ?a.profile_id);
                a.feed(Input::OtpDeadline);
            }
        }
    }
    for done in a.shutdown_waiters.drain(..) {
        let _ = done.send(());
    }
}

/// The kill switch's next status; `None` once the worker is gone.
async fn wait_kill_switch(
    rx: &mut Option<watch::Receiver<KillSwitchStatus>>,
) -> Option<KillSwitchStatus> {
    match rx {
        Some(rx) => rx.changed().await.ok().map(|()| *rx.borrow_and_update()),
        None => std::future::pending().await,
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

async fn wait_probe(
    probe: &mut Option<JoinHandle<ProbeEnd>>,
) -> Result<ProbeEnd, tokio::task::JoinError> {
    match probe {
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

async fn recv_signal(signals: &mut Option<mpsc::Receiver<Signal>>) -> Option<Signal> {
    match signals {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn wait_grace(grace: &mut Option<Pin<Box<Sleep>>>) {
    match grace {
        Some(sleep) => sleep.as_mut().await,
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

    fn subscribe(&mut self) -> Result<Subscription, IpcError> {
        if self.events.receiver_count() >= MAX_SUBSCRIBERS {
            tracing::warn!(event = "too_many_subscribers");
            return Err(IpcError::TooManySubscribers);
        }
        self.cookie_queues.retain(|q| !q.is_closed());
        let (queue, cookies) = mpsc::channel(COOKIE_QUEUE);
        self.cookie_queues.push(queue);
        Ok(Subscription {
            first: self.machine.status(),
            first_kill_switch: self.machine.kill_switch(),
            events: self.events.subscribe(),
            cookies,
        })
    }

    /// Sends one clone of `cookie` to each live subscriber queue; `cookie` itself is dropped
    /// (zeroized) on return. No live queue, or each full queue, counts one undelivered.
    fn issue_cookie(&mut self, profile_id: ProfileId, cookie: SessionCookie) {
        self.cookie_queues.retain(|q| !q.is_closed());
        let mut missed = u64::from(self.cookie_queues.is_empty());
        for queue in &self.cookie_queues {
            let issued = CookieIssued {
                profile_id,
                cookie: cookie.clone(),
            };
            if queue.try_send(issued).is_err() {
                missed += 1;
            }
        }
        drop(cookie);
        if missed > 0 {
            // The actor is the only writer.
            let n = self.undelivered.load(Ordering::SeqCst);
            self.undelivered
                .store(n.saturating_add(missed), Ordering::SeqCst);
        }
    }

    /// Writes the parked code to the held stdin in a spawned task, which closes it; logs one
    /// `otp_write_failed` (error kind only) when there is nothing to write to or the write fails.
    fn write_otp(&mut self) {
        let profile_id = self.profile_id;
        match (self.stdin.take(), self.otp_code.take()) {
            (Some(stdin), Some(code)) => {
                tracing::info!(event = "otp_provided", profile_id = ?profile_id);
                tokio::spawn(async move {
                    if let Err(e) = process::write_answer(stdin, code).await {
                        tracing::warn!(event = "otp_write_failed", profile_id = ?profile_id, error = ?e.kind());
                    }
                });
            }
            (None, _) | (_, None) => {
                tracing::warn!(event = "otp_write_failed", profile_id = ?profile_id, error = "no_stdin");
            }
        }
    }

    /// Feeds the pending `ChildExited` (once).
    fn finish_exit(&mut self) {
        if let Some(kind) = self.exit_pending.take() {
            self.grace = None;
            self.feed(Input::ChildExited {
                kind,
                at: now_unix_secs(),
            });
        }
    }

    fn on_command(&mut self, cmd: TunnelCommand, reply: oneshot::Sender<Reply>) {
        let ticket = self.ticket(reply);
        let input = match cmd {
            TunnelCommand::Connect { profile, secret } => {
                let profile_id = profile.id();
                let auth = secret.auth();
                // Parked for `Effect::Start`; dropped (the secret zeroized) below when the
                // machine refuses the Connect.
                self.parked = Some((profile, secret));
                Input::Connect {
                    ticket,
                    profile_id,
                    auth,
                }
            }
            TunnelCommand::Disconnect => {
                // D6 (task 032): every Disconnect clears the kill switch, queued before it.
                drop(self.cfg.kill_switch.clear());
                Input::Disconnect { ticket }
            }
            TunnelCommand::Status => Input::Status { ticket },
            TunnelCommand::Probe { profile } => {
                // Parked for `Effect::StartProbe`; dropped below when the machine refuses.
                self.parked_probe = Some(profile);
                Input::Probe { ticket }
            }
            TunnelCommand::Suspend => Input::Suspend { ticket },
            TunnelCommand::Kick => {
                // Task 032: a network change recomputes the local subnets (or retries a
                // degraded switch).
                self.cfg.kill_switch.reload();
                Input::Kick {
                    ticket,
                    now: std::time::Instant::now(),
                }
            }
            TunnelCommand::KillSwitchOff => Input::KillSwitchOff { ticket },
            TunnelCommand::ProvideOtp { code } => {
                // Parked for `Effect::WriteOtp`; dropped (zeroized) below when refused.
                self.otp_code = Some(code);
                Input::ProvideOtp { ticket }
            }
        };
        self.feed(input);
        self.parked = None;
        self.parked_probe = None;
        self.otp_code = None;
    }

    fn on_started(&mut self, outcome: StartOutcome) {
        let result = match outcome {
            StartOutcome::Started(child, signals, stdin) => {
                tracing::info!(
                    event = "tunnel_started",
                    profile_id = ?self.profile_id,
                    pid = child.id()
                );
                self.child = Some(child);
                self.signals = Some(signals);
                self.stdin = stdin;
                StartResult::Started
            }
            StartOutcome::StdinFailed(child, signals) => {
                tracing::warn!(event = "tunnel_stdin_failed", profile_id = ?self.profile_id);
                self.child = Some(child);
                self.signals = Some(signals);
                StartResult::StdinFailed
            }
            StartOutcome::Unavailable(reason) => StartResult::Unavailable(reason),
            StartOutcome::KillSwitchFailed => {
                tracing::warn!(event = "kill_switch_failed", profile_id = ?self.profile_id);
                StartResult::KillSwitchFailed
            }
            StartOutcome::SpawnFailed => {
                tracing::warn!(event = "tunnel_spawn_failed", profile_id = ?self.profile_id);
                StartResult::SpawnFailed
            }
        };
        self.feed(Input::StartFinished(result));
    }

    fn feed(&mut self, input: Input) {
        let kind = match &input {
            Input::Signal { signal, .. } => Some(signal.kind()),
            _ => None,
        };
        let prompt_kind = match &input {
            Input::Signal {
                signal: Signal::Prompt(p),
                ..
            } => Some(p.kind.as_str()),
            _ => None,
        };
        let ignored = self.machine.ignored_signals();
        let effects = self.machine.handle(input);
        if let Some(prompt) = prompt_kind
            && effects.iter().any(|e| matches!(e, Effect::Signal(_)))
        {
            tracing::warn!(event = "unexpected_prompt", profile_id = ?self.profile_id, kind = prompt);
        }
        for effect in effects {
            self.apply(effect);
        }
        if let Some(signal) = kind
            && self.machine.ignored_signals() != ignored
        {
            tracing::debug!(event = "signal_ignored", profile_id = ?self.profile_id, signal);
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat match: an arm per machine effect (closed list)"
    )]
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
                    let ks = self.kill_switch_step(&profile);
                    let cfg = Arc::clone(&self.cfg);
                    self.start = Some(tokio::spawn(start::start(cfg, profile, secret, ks)));
                }
                // Only a `Connect` parks a request and only a `Connect` yields `Start`; should
                // that ever not hold, the start fails instead of leaving the machine `Starting`.
                None => self.feed(Input::StartFinished(StartResult::SpawnFailed)),
            },
            Effect::StartProbe => match self.parked_probe.take() {
                Some(profile) => {
                    let (cancel, rx) = oneshot::channel();
                    let cfg = Arc::clone(&self.cfg);
                    self.probe_cancel = Some(cancel);
                    self.probe = Some(tokio::spawn(probe::run(cfg, profile, rx)));
                }
                // Only a `Probe` parks a Profile and only a `Probe` yields `StartProbe`; should
                // that ever not hold, the probe fails instead of leaving the machine `Probing`.
                None => self.feed(Input::ProbeFinished(ProbeEnd::SpawnFailed)),
            },
            Effect::StopProbe => {
                if let Some(cancel) = self.probe_cancel.take() {
                    let _ = cancel.send(());
                }
            }
            Effect::Kick { ticket } => {
                let sent = self
                    .child
                    .as_ref()
                    .map_or(Signalled::NoChild, RunningChild::reconnect);
                let reply = match sent {
                    Signalled::Sent => {
                        tracing::info!(event = "kick_signal", profile_id = ?self.profile_id);
                        Reply::Kicked {}
                    }
                    Signalled::NoChild => {
                        tracing::debug!(event = "signal_skipped", signal = "Usr2");
                        Reply::Refused {
                            error: ocui_core::ipc::TunnelError::NotConnected,
                        }
                    }
                };
                if let Some(tx) = self.waiting.remove(&ticket) {
                    let _ = tx.send(reply);
                }
            }
            Effect::Signal(stage) => {
                // A teardown closes a password run's stdin first (task 018).
                self.stdin = None;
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
            // A reaped child whose exit is not reported yet (drain grace) needs no teardown
            // timer: its exit is fed at the stage it was reaped in.
            Effect::SetTimer(_) if self.exit_pending.is_some() => self.timer = None,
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
            Effect::IssueCookie { profile_id, cookie } => self.issue_cookie(profile_id, cookie),
            Effect::Publish(state) => {
                tracing::info!(
                    event = "state_changed",
                    profile_id = ?self.profile_id,
                    state = state.kind()
                );
                // No receiver is not an error: nobody subscribed.
                let _ = self.events.send(StreamEvent::State(state));
            }
            Effect::RequestOtp { profile_id, label } => {
                tracing::info!(event = "otp_requested", profile_id = %profile_id);
                let _ = self
                    .events
                    .send(StreamEvent::OtpRequested { profile_id, label });
            }
            Effect::SetOtpTimer => {
                self.otp_timer = Some(Box::pin(tokio::time::sleep(self.cfg.otp_wait)));
            }
            Effect::CancelOtpTimer => self.otp_timer = None,
            Effect::WriteOtp => self.write_otp(),
            Effect::PublishKillSwitch(status) => {
                tracing::info!(event = "kill_switch_changed", status = ?status);
                let _ = self.events.send(StreamEvent::KillSwitch(status));
            }
            Effect::ClearKillSwitch { ticket } => {
                let rx = self.cfg.kill_switch.clear();
                if let Some(tx) = self.waiting.remove(&ticket) {
                    tokio::spawn(async move {
                        let reply = match rx.await {
                            Ok(Ok(())) => Reply::KillSwitchCleared {},
                            _ => Reply::Refused {
                                error: ocui_core::ipc::TunnelError::KillSwitchFailed,
                            },
                        };
                        let _ = tx.send(reply);
                    });
                }
            }
        }
    }

    /// The kill-switch step of a start (task 032): an `Arm` for a Profile with `kill_switch`,
    /// else a `Disarm`; sent now, in this actor step, so it is queued before any later command.
    fn kill_switch_step(&self, profile: &Profile) -> KsWait {
        let f = profile.fields();
        if f.kill_switch() {
            let (host, port) = f.server_url().endpoint();
            KsWait::Arm(self.cfg.kill_switch.arm(ArmRequest {
                profile_id: profile.id(),
                host,
                port,
                allow_lan: f.allow_lan(),
            }))
        } else {
            KsWait::Disarm(self.cfg.kill_switch.disarm())
        }
    }
}
