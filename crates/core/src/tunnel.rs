//! The Helper's Tunnel state machine: pure, with no clock of its own and no process.
//!
//! The Helper's Tunnel actor feeds it [`Input`]s and carries out the [`Effect`]s it returns; the
//! machine decides every reply, signal, timer and published state, except `Kick`'s reply, which
//! the actor sends from the result of the SIGUSR2 send ([`Effect::Kick`]). Phases: `Idle` → `Starting`
//! (verify, spawn, stdin write) → `Running` → `Stopping` (SIGINT, then after [`SIGINT_WAIT`]
//! SIGTERM, then after [`SIGTERM_WAIT`] SIGKILL) → `Idle`; `Running` → `Exited` (with the Unix
//! time the actor read when it reaped the child, and `was_connected` = whether openconnect had
//! reported its address) when openconnect ends without a `Disconnect`, reported by one `Status`,
//! then `Idle`. A [`Effect::Signal`] names no process: the actor sends it to the one child it
//! holds.
//!
//! Suspend and Kick (task 014). `Suspend` in `Running` (or, parked, once `Starting` has started
//! the child) begins a suspend: SIGHUP, then after [`SIGHUP_WAIT`] SIGTERM, then after
//! [`SIGTERM_WAIT`] SIGKILL; when the child exits the phase becomes `Suspended { profile_id, at }`
//! and each suspender gets `Suspended { how }` (`Hangup`, `Terminated`, `Killed` by stage). A
//! `Suspend` joins a suspend in progress; in `Idle`, `Exited`, `Suspended` and a `Disconnect` or
//! shutdown teardown it is refused `NotConnected`. A `Disconnect` that joins a suspend refuses its
//! suspenders `NotConnected` and, at SIGHUP, sends SIGINT (the user action wins); the teardown
//! then ends `Idle`. `Suspended` is kept by `Status` (not read once), left by `Connect`
//! (→ `Starting`) and by `Disconnect` (→ `Idle`, `Disconnected { Clean }`, no signal). `Kick`
//! yields [`Effect::Kick`] only in `Running` with an address and at least [`KICK_INTERVAL`] after
//! the last one (by the `now` the actor passes); a sooner one gets `Busy`, every other phase
//! `NotConnected`.
//!
//! openconnect's output reaches the machine as [`Input::Signal`]s (task 007). Only `Running`
//! takes them: `Connected { ip }` sets the reported address and its time; the first failure
//! signal of the run (`AuthFailed`, `CertUntrusted`, `CertMismatch`, `CookieRejected`) becomes the
//! `Exited` reason when the child ends on its own; `SessionCookie` (task 008) yields
//! [`Effect::IssueCookie`] and changes nothing else. Every other (phase, signal) pair — including
//! `Starting` (before the password is written), `Stopping`, `Idle`, `Exited` and a second failure
//! signal, and `Suspended` — changes nothing and adds one to [`Machine::ignored_signals`].
//!
//! The fingerprint probe (task 013) shares the one slot: `Idle` / `Exited` / `Suspended` (task
//! 014: left as by a `Connect`) + `Probe` → `Probing`
//! ([`Effect::StartProbe`]); `Probe` in `Starting` / `Running` / `Stopping` → `AlreadyConnected`;
//! `Probe` or `Connect` in `Probing` → `Busy`; `Disconnect`, `Suspend` and `Kick` in `Probing` →
//! `NotConnected` (task 014: no Tunnel to suspend or kick);
//! `Status` in `Probing` → `Idle`; `Shutdown` in `Probing` → [`Effect::StopProbe`], and its
//! `ProbeFinished` then replies `ProbeFailed { Shutdown }` and ends the shutdown;
//! `ProbeFinished` replies `Fingerprint`, `ProbeFailed` or `Refused` by [`ProbeEnd`] and goes to
//! `Idle`. Signals, deadlines, start results and child exits in `Probing`, and `ProbeFinished` in
//! any other phase, change nothing. `Probing`'s wire state is `Idle`.
//!
//! The code prompt (task 018). A `Connect` carries its [`AuthInput`]. `Signal::Prompt` is
//! answered in exactly one cell: `Running` of a password run with no prompt yet, no failure
//! signal recorded and no address, and a prompt of kind [`PromptKind::Code`] with a label, whose
//! line was not read before the secret write began → `RequestOtp { profile_id, label }`,
//! `SetOtpTimer`, wire state `AwaitingOtp`. Every other prompt in `Running` starts a Helper-side teardown (`Stopping`
//! with an exit reason: the recorded failure, else `UnexpectedPrompt`) that ends `Exited { reason }`
//! instead of `Idle`; a prompt in `Starting` marks the run, which is torn down the same way once
//! started; `Stopping`, `Idle` and `Exited` ignore it. `ProvideOtp` is taken only in
//! `AwaitingOtp` (`CancelOtpTimer`, `WriteOtp`, reply `Connecting`, wire state back to
//! `Connecting`); anywhere else it gets `Refused { NotAwaitingOtp }`. `OtpDeadline` in
//! `AwaitingOtp` tears down with `OtpTimeout`; anywhere else it changes nothing. Leaving
//! `AwaitingOtp` by `Disconnect`, `Suspend` (task 014: the suspend runs as from `Running`), `Shutdown`
//! or the child's exit adds `CancelOtpTimer`.
//!
//! Kill switch (task 032). [`StartResult::KillSwitchFailed`] (the arm before the spawn failed)
//! ends a start like `SpawnFailed`: `Refused { KillSwitchFailed }`, `Idle`. The machine holds the
//! kill switch's [`KillSwitchStatus`] (initially `Inactive`), carried by every `Status` reply;
//! [`Input::KillSwitch`] in any phase sets it and yields one [`Effect::PublishKillSwitch`] only
//! when it changed (no tunnel-state publish); [`Input::KillSwitchOff`] in any phase yields
//! [`Effect::ClearKillSwitch`] and changes nothing else (the actor answers from the kill-switch
//! worker's result).
//!
//! Wire states ([`Machine::status`]): `Idle`; `Starting` and `Running` without an address →
//! `Connecting`; `Running` with one → `Connected`; `Running` awaiting a code → `AwaitingOtp` (task 018); `Stopping` → `Disconnecting`; `Exited`;
//! `Suspended`. After
//! each input whose transition changes the wire state, [`Machine::handle`] returns
//! [`Effect::Publish`] with the new state as its last effect, and only then.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use crate::credentials::SessionCookie;
use crate::ipc::OtpLabel;
use crate::ipc::{
    ExitKind, ExitReason, ProbeFailure, Reply, SuspendHow, Teardown, TunnelError, TunnelState,
    UnavailableReason,
};
use crate::killswitch::KillSwitchStatus;
use crate::openconnect::{AuthInput, PromptKind, Signal};
use crate::profile::{Fingerprint, ProfileId};

/// How long the teardown waits after SIGINT before sending SIGTERM.
pub const SIGINT_WAIT: Duration = Duration::from_secs(10);

/// How long the Helper waits for `ProvideOtp` after the code prompt (task 018).
pub const OTP_WAIT: Duration = Duration::from_secs(60);

/// How long the teardown waits after SIGTERM before sending SIGKILL.
pub const SIGTERM_WAIT: Duration = Duration::from_secs(5);

/// How long a fingerprint probe waits for openconnect's mismatch line after the spawn (task 013).
pub const PROBE_DEADLINE: Duration = Duration::from_secs(20);

/// How a fingerprint probe ended (closed list, task 013).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeEnd {
    /// openconnect printed the server's pin on a `--servercert` mismatch.
    Pin(Fingerprint),
    /// No pin was read.
    Failed(ProbeFailure),
    /// `verify()` refused.
    Unavailable(UnavailableReason),
    /// The spawn failed; no child exists.
    SpawnFailed,
}
/// How long a `Suspend` waits after SIGHUP before sending SIGTERM (task 014).
pub const SIGHUP_WAIT: Duration = Duration::from_secs(5);

/// A `Kick` within this time of the last SIGUSR2 is refused with `Busy` (task 014).
pub const KICK_INTERVAL: Duration = Duration::from_secs(2);

/// Identifies the caller of one command; its reply carries the same ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket(pub u64);

/// A teardown stage: which signal was sent last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// SIGHUP sent (a `Suspend`, task 014).
    Hup,
    /// SIGINT sent.
    Int,
    /// SIGTERM sent.
    Term,
    /// SIGKILL sent.
    Kill,
}

impl Stage {
    const fn teardown(self) -> Teardown {
        match self {
            Self::Hup | Self::Int => Teardown::Clean,
            Self::Term => Teardown::Terminated,
            Self::Kill => Teardown::Killed,
        }
    }

    /// A `Suspend`'s answer at this stage. A suspend starts at `Hup`; `Int` never holds a
    /// suspender (a Disconnect refuses them), and maps like `Hup`.
    const fn suspend_how(self) -> SuspendHow {
        match self {
            Self::Hup | Self::Int => SuspendHow::Hangup,
            Self::Term => SuspendHow::Terminated,
            Self::Kill => SuspendHow::Killed,
        }
    }
}

/// How the start of a `Connect` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartResult {
    /// openconnect runs: the secret and `\n` were written (stdin closed for a cookie run, held
    /// for a password run's one OTP answer).
    Started,
    /// `verify()` refused.
    Unavailable(UnavailableReason),
    /// The spawn failed; no child exists.
    SpawnFailed,
    /// The child was spawned but its stdin could not be written; the child exists.
    StdinFailed,
    /// The kill switch could not be armed before the spawn (task 032); no child exists.
    KillSwitchFailed,
}

/// What the machine reacts to (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A `Connect` for this Profile.
    Connect {
        /// The caller.
        ticket: Ticket,
        /// The Profile.
        profile_id: ProfileId,
        /// Which secret openconnect reads (task 018: only a password run is asked a code).
        auth: AuthInput,
    },
    /// A `Disconnect`.
    Disconnect {
        /// The caller.
        ticket: Ticket,
    },
    /// A `Status`.
    Status {
        /// The caller.
        ticket: Ticket,
    },
    /// A `Suspend` (task 014).
    Suspend {
        /// The caller.
        ticket: Ticket,
    },
    /// A `Kick` (task 014).
    Kick {
        /// The caller.
        ticket: Ticket,
        /// The actor's monotonic now.
        now: Instant,
    },
    /// The Helper is stopping (SIGINT/SIGTERM).
    Shutdown,
    /// The start task ended.
    StartFinished(StartResult),
    /// The child exited and was reaped.
    ChildExited {
        /// How it ended.
        kind: ExitKind,
        /// When it was reaped, in seconds since the Unix epoch.
        at: u64,
    },
    /// The teardown timer for this stage ran out.
    Deadline(Stage),
    /// A `ProbeFingerprint` (task 013).
    Probe {
        /// The caller.
        ticket: Ticket,
    },
    /// The probe task ended (task 013).
    ProbeFinished(ProbeEnd),
    /// A `ProvideOtp` (task 018); the code stays with the actor.
    ProvideOtp {
        /// The caller.
        ticket: Ticket,
    },
    /// The code prompt's timer ran out (task 018).
    OtpDeadline,
    /// openconnect printed a line the parser recognized.
    Signal {
        /// What it means.
        signal: Signal,
        /// When it was read, in seconds since the Unix epoch.
        at: u64,
    },
    /// The kill-switch worker reports this status (task 032).
    KillSwitch(KillSwitchStatus),
    /// A `KillSwitchOff` (task 032).
    KillSwitchOff {
        /// The caller.
        ticket: Ticket,
    },
}

/// What the actor does (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Send `reply` to `ticket`'s caller.
    Reply {
        /// The caller.
        ticket: Ticket,
        /// The reply.
        reply: Reply,
    },
    /// Start the parked `Connect`: verify, spawn, write the secret.
    Start,
    /// Start the parked probe: verify, spawn with no secret (task 013).
    StartProbe,
    /// Stop the running probe (the Helper is stopping; task 013).
    StopProbe,
    /// Send this stage's signal to the child the actor holds.
    Signal(Stage),
    /// Arm the one teardown timer for this stage (replacing any other).
    SetTimer(Stage),
    /// Disarm the teardown timer.
    CancelTimer,
    /// Send SIGUSR2 to the child the actor holds and answer `ticket`: `Kicked` when it was
    /// sent, `Refused { NotConnected }` when no child was left to signal (task 014).
    Kick {
        /// The caller.
        ticket: Ticket,
    },
    /// Log the SIGKILL as a warning.
    WarnKilled,
    /// Shutdown finished: no child is left.
    ShutdownDone,
    /// The wire state changed to this: send it to the subscribers.
    Publish(TunnelState),
    /// openconnect asks for a one-time code: send `OtpRequested` to the subscribers (task 018).
    RequestOtp {
        /// The Profile the Tunnel runs.
        profile_id: ProfileId,
        /// The prompt's label.
        label: OtpLabel,
    },
    /// Write the parked code and `\n` to openconnect's stdin, then close it (task 018).
    WriteOtp,
    /// Arm the code prompt's timer (task 018).
    SetOtpTimer,
    /// Disarm the code prompt's timer (task 018).
    CancelOtpTimer,
    /// openconnect printed this Session cookie for the running Profile: send it to the
    /// subscribers as `CookieIssued`, then drop it.
    IssueCookie {
        /// The Profile the Tunnel runs.
        profile_id: ProfileId,
        /// The cookie.
        cookie: SessionCookie,
    },
    /// The kill switch changed to this: send `KillSwitchChanged` to the subscribers (task 032).
    PublishKillSwitch(KillSwitchStatus),
    /// Turn the kill switch off and answer `ticket` from the result (task 032).
    ClearKillSwitch {
        /// The caller.
        ticket: Ticket,
    },
}

/// Where a run stands with the code prompt (task 018).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Otp {
    None,
    Awaiting,
    Answered,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Idle,
    Starting {
        profile_id: ProfileId,
        connector: Ticket,
        waiters: Vec<Ticket>,
        suspenders: Vec<Ticket>,
        shutdown: bool,
        failed: bool,
        auth: AuthInput,
        prompted: bool,
    },
    Running {
        profile_id: ProfileId,
        link: Option<(IpAddr, u64)>,
        failure: Option<ExitReason>,
        auth: AuthInput,
        otp: Otp,
    },
    Stopping {
        profile_id: ProfileId,
        stage: Stage,
        waiters: Vec<Ticket>,
        suspenders: Vec<Ticket>,
        shutdown: bool,
        exit: Option<(ExitReason, bool)>,
    },
    Exited {
        profile_id: ProfileId,
        reason: ExitReason,
        at: u64,
        was_connected: bool,
    },
    Probing {
        connector: Ticket,
        shutdown: bool,
    },
    Suspended {
        profile_id: ProfileId,
        at: u64,
    },
}

/// The Tunnel state machine. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    phase: Phase,
    ignored_signals: u64,
    last_kick: Option<Instant>,
    kill_switch: KillSwitchStatus,
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

fn reply(ticket: Ticket, reply: Reply) -> Effect {
    Effect::Reply { ticket, reply }
}

fn refused(ticket: Ticket, error: TunnelError) -> Effect {
    reply(ticket, Reply::Refused { error })
}

impl Machine {
    /// A machine in `Idle`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            ignored_signals: 0,
            last_kick: None,
            kill_switch: KillSwitchStatus::Inactive,
        }
    }

    /// The signals that changed nothing (saturating).
    #[must_use]
    pub const fn ignored_signals(&self) -> u64 {
        self.ignored_signals
    }

    /// The kill switch as last reported to the machine (task 032).
    #[must_use]
    pub const fn kill_switch(&self) -> KillSwitchStatus {
        self.kill_switch
    }

    /// What `Status` would report now (without the read-once effect of `Exited`).
    #[must_use]
    pub fn status(&self) -> TunnelState {
        state_of(&self.phase)
    }

    /// Feeds one input; returns the effects in the order the actor carries them out, with
    /// [`Effect::Publish`] last when the wire state changed.
    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        match input {
            Input::KillSwitch(status) => {
                if status == self.kill_switch {
                    return Vec::new();
                }
                self.kill_switch = status;
                return vec![Effect::PublishKillSwitch(status)];
            }
            Input::KillSwitchOff { ticket } => return vec![Effect::ClearKillSwitch { ticket }],
            _ => {}
        }
        let before = state_of(&self.phase);
        let mut effects = self.transition(input);
        let after = state_of(&self.phase);
        if after != before {
            effects.push(Effect::Publish(after));
        }
        effects
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat match: the transition table of the module docs"
    )]
    fn transition(&mut self, input: Input) -> Vec<Effect> {
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        let (next, effects) = match (phase, input) {
            // Connect.
            (
                Phase::Idle | Phase::Exited { .. } | Phase::Suspended { .. },
                Input::Connect {
                    ticket,
                    profile_id,
                    auth,
                },
            ) => (
                Phase::Starting {
                    profile_id,
                    connector: ticket,
                    waiters: Vec::new(),
                    suspenders: Vec::new(),
                    shutdown: false,
                    failed: false,
                    auth,
                    prompted: false,
                },
                vec![Effect::Start],
            ),
            (
                p @ (Phase::Starting { .. } | Phase::Running { .. } | Phase::Stopping { .. }),
                Input::Connect { ticket, .. } | Input::Probe { ticket },
            ) => (p, vec![refused(ticket, TunnelError::AlreadyConnected)]),

            // The fingerprint probe (task 013). A parked `Suspended` session (task 014) is left
            // by a probe as by a `Connect`.
            (
                Phase::Idle | Phase::Exited { .. } | Phase::Suspended { .. },
                Input::Probe { ticket },
            ) => (
                Phase::Probing {
                    connector: ticket,
                    shutdown: false,
                },
                vec![Effect::StartProbe],
            ),
            (
                p @ Phase::Probing { .. },
                Input::Probe { ticket } | Input::Connect { ticket, .. },
            ) => (p, vec![refused(ticket, TunnelError::Busy)]),
            (Phase::Probing { connector, .. }, Input::Shutdown) => (
                Phase::Probing {
                    connector,
                    shutdown: true,
                },
                vec![Effect::StopProbe],
            ),
            (
                Phase::Probing {
                    connector,
                    shutdown: false,
                },
                Input::ProbeFinished(end),
            ) => (Phase::Idle, vec![reply(connector, probe_reply(end))]),
            (
                Phase::Probing {
                    connector,
                    shutdown: true,
                },
                Input::ProbeFinished(_),
            ) => (
                Phase::Idle,
                vec![
                    reply(
                        connector,
                        Reply::ProbeFailed {
                            reason: ProbeFailure::Shutdown,
                        },
                    ),
                    Effect::ShutdownDone,
                ],
            ),

            // The start finished.
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    shutdown,
                    failed: false,
                    auth,
                    prompted,
                },
                Input::StartFinished(StartResult::Started),
            ) => {
                let mut effects = vec![reply(connector, Reply::Connecting { profile_id })];
                if waiters.is_empty() && !shutdown && !prompted {
                    if suspenders.is_empty() {
                        (
                            Phase::Running {
                                profile_id,
                                link: None,
                                failure: None,
                                auth,
                                otp: Otp::None,
                            },
                            effects,
                        )
                    } else {
                        effects.push(Effect::Signal(Stage::Hup));
                        effects.push(Effect::SetTimer(Stage::Hup));
                        (
                            Phase::Stopping {
                                profile_id,
                                stage: Stage::Hup,
                                waiters,
                                suspenders,
                                shutdown,
                                exit: None,
                            },
                            effects,
                        )
                    }
                } else {
                    effects.extend(not_connected(&suspenders));
                    effects.push(Effect::Signal(Stage::Int));
                    effects.push(Effect::SetTimer(Stage::Int));
                    (
                        Phase::Stopping {
                            profile_id,
                            stage: Stage::Int,
                            waiters,
                            suspenders: Vec::new(),
                            shutdown,
                            exit: prompted.then_some((ExitReason::UnexpectedPrompt, false)),
                        },
                        effects,
                    )
                }
            }
            (
                Phase::Starting {
                    connector,
                    waiters,
                    suspenders,
                    shutdown,
                    failed: false,
                    ..
                },
                Input::StartFinished(
                    result @ (StartResult::Unavailable(_)
                    | StartResult::SpawnFailed
                    | StartResult::KillSwitchFailed),
                ),
            ) => {
                let error = match result {
                    StartResult::Unavailable(reason) => {
                        TunnelError::OpenconnectUnavailable { reason }
                    }
                    StartResult::KillSwitchFailed => TunnelError::KillSwitchFailed,
                    _ => TunnelError::SpawnFailed,
                };
                let mut effects = vec![refused(connector, error)];
                effects.extend(not_connected(&waiters));
                effects.extend(not_connected(&suspenders));
                if shutdown {
                    effects.push(Effect::ShutdownDone);
                }
                (Phase::Idle, effects)
            }
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    shutdown,
                    failed: false,
                    auth,
                    prompted,
                },
                Input::StartFinished(StartResult::StdinFailed),
            ) => (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    shutdown,
                    failed: true,
                    auth,
                    prompted,
                },
                vec![
                    refused(connector, TunnelError::SpawnFailed),
                    Effect::Signal(Stage::Kill),
                ],
            ),
            (
                Phase::Starting {
                    profile_id,
                    waiters,
                    suspenders,
                    shutdown,
                    failed: true,
                    ..
                },
                Input::ChildExited {
                    kind: code_or_signal,
                    at,
                },
            ) => {
                let mut effects = not_connected(&waiters);
                effects.extend(not_connected(&suspenders));
                if shutdown {
                    effects.push(Effect::ShutdownDone);
                }
                (
                    Phase::Exited {
                        profile_id,
                        reason: ExitReason::Exited { code_or_signal },
                        at,
                        was_connected: false,
                    },
                    effects,
                )
            }

            // Disconnect.
            (
                Phase::Running {
                    profile_id, otp, ..
                },
                Input::Disconnect { ticket },
            ) => {
                let mut effects = cancel_otp_timer(otp);
                effects.extend([Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)]);
                (
                    Phase::Stopping {
                        profile_id,
                        stage: Stage::Int,
                        waiters: vec![ticket],
                        suspenders: Vec::new(),
                        shutdown: false,
                        exit: None,
                    },
                    effects,
                )
            }
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    mut waiters,
                    suspenders,
                    shutdown,
                    failed,
                    auth,
                    prompted,
                },
                Input::Disconnect { ticket },
            ) => {
                waiters.push(ticket);
                (
                    Phase::Starting {
                        profile_id,
                        connector,
                        waiters,
                        suspenders,
                        shutdown,
                        failed,
                        auth,
                        prompted,
                    },
                    vec![],
                )
            }
            // A Disconnect joining a suspend still at SIGHUP: the user action wins; the
            // suspend is abandoned and the logoff signal is sent.
            (
                Phase::Stopping {
                    profile_id,
                    stage: Stage::Hup,
                    waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                Input::Disconnect { ticket },
            ) if waiters.is_empty() => {
                let mut effects = not_connected(&suspenders);
                effects.push(Effect::Signal(Stage::Int));
                effects.push(Effect::SetTimer(Stage::Int));
                (
                    Phase::Stopping {
                        profile_id,
                        stage: Stage::Int,
                        waiters: vec![ticket],
                        suspenders: Vec::new(),
                        shutdown,
                        exit,
                    },
                    effects,
                )
            }
            (
                Phase::Stopping {
                    profile_id,
                    stage,
                    mut waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                Input::Disconnect { ticket },
            ) => {
                waiters.push(ticket);
                (
                    Phase::Stopping {
                        profile_id,
                        stage,
                        waiters,
                        suspenders: Vec::new(),
                        shutdown,
                        exit,
                    },
                    not_connected(&suspenders),
                )
            }
            // No child runs; the user action ends the suspend (task 014, D5).
            (Phase::Suspended { .. }, Input::Disconnect { ticket }) => (
                Phase::Idle,
                vec![reply(
                    ticket,
                    Reply::Disconnected {
                        how: Teardown::Clean,
                    },
                )],
            ),

            // Suspend (task 014).
            // Task 018 (D16): a suspend while a code is asked runs as from `Running`; the code
            // timer stops.
            (
                Phase::Running {
                    profile_id, otp, ..
                },
                Input::Suspend { ticket },
            ) => {
                let mut effects = cancel_otp_timer(otp);
                effects.extend([Effect::Signal(Stage::Hup), Effect::SetTimer(Stage::Hup)]);
                (
                    Phase::Stopping {
                        profile_id,
                        stage: Stage::Hup,
                        waiters: Vec::new(),
                        suspenders: vec![ticket],
                        shutdown: false,
                        exit: None,
                    },
                    effects,
                )
            }
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    mut suspenders,
                    shutdown,
                    failed,
                    auth,
                    prompted,
                },
                Input::Suspend { ticket },
            ) => {
                suspenders.push(ticket);
                (
                    Phase::Starting {
                        profile_id,
                        connector,
                        waiters,
                        suspenders,
                        shutdown,
                        failed,
                        auth,
                        prompted,
                    },
                    vec![],
                )
            }
            (
                Phase::Stopping {
                    profile_id,
                    stage,
                    waiters,
                    mut suspenders,
                    shutdown,
                    exit,
                },
                Input::Suspend { ticket },
            ) if waiters.is_empty() && !suspenders.is_empty() => {
                suspenders.push(ticket);
                (
                    Phase::Stopping {
                        profile_id,
                        stage,
                        waiters,
                        suspenders,
                        shutdown,
                        exit,
                    },
                    vec![],
                )
            }
            // Kick (task 014): only with an address, at most once per `KICK_INTERVAL`.
            (p @ Phase::Running { link: Some(_), .. }, Input::Kick { ticket, now }) => {
                let busy = self
                    .last_kick
                    .is_some_and(|last| now.saturating_duration_since(last) < KICK_INTERVAL);
                if busy {
                    (p, vec![refused(ticket, TunnelError::Busy)])
                } else {
                    self.last_kick = Some(now);
                    (p, vec![Effect::Kick { ticket }])
                }
            }
            // Kick in every other phase (the default branch refuses, `Probing` included);
            // Suspend and Disconnect with no Tunnel to act on.
            (
                p @ (Phase::Idle
                | Phase::Exited { .. }
                | Phase::Suspended { .. }
                | Phase::Stopping { .. }
                | Phase::Probing { .. }),
                Input::Suspend { ticket },
            )
            | (p, Input::Kick { ticket, .. })
            | (
                p @ (Phase::Idle | Phase::Exited { .. } | Phase::Probing { .. }),
                Input::Disconnect { ticket },
            ) => (p, vec![refused(ticket, TunnelError::NotConnected)]),

            // The child exited.
            (
                Phase::Running {
                    profile_id,
                    failure,
                    link,
                    otp,
                    ..
                },
                Input::ChildExited {
                    kind: code_or_signal,
                    at,
                },
            ) => (
                Phase::Exited {
                    profile_id,
                    reason: failure.unwrap_or(ExitReason::Exited { code_or_signal }),
                    at,
                    was_connected: link.is_some(),
                },
                cancel_otp_timer(otp),
            ),
            (
                Phase::Stopping {
                    profile_id,
                    stage,
                    waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                Input::ChildExited { at, .. },
            ) => {
                let mut effects = vec![Effect::CancelTimer];
                effects.extend(waiters.iter().map(|&t| {
                    reply(
                        t,
                        Reply::Disconnected {
                            how: stage.teardown(),
                        },
                    )
                }));
                effects.extend(suspenders.iter().map(|&t| {
                    reply(
                        t,
                        Reply::Suspended {
                            how: stage.suspend_how(),
                        },
                    )
                }));
                if shutdown {
                    effects.push(Effect::ShutdownDone);
                }
                // Suspenders are only kept while no Disconnect waits; a Helper-side teardown
                // (task 018) holds none and ends `Exited` with its reason.
                let next = match exit {
                    Some((reason, was_connected)) => Phase::Exited {
                        profile_id,
                        reason,
                        at,
                        was_connected,
                    },
                    None if suspenders.is_empty() => Phase::Idle,
                    None => Phase::Suspended { profile_id, at },
                };
                (next, effects)
            }

            // Teardown deadlines.
            (
                Phase::Stopping {
                    profile_id,
                    stage: Stage::Int | Stage::Hup,
                    waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                Input::Deadline(Stage::Int | Stage::Hup),
            ) => (
                Phase::Stopping {
                    profile_id,
                    stage: Stage::Term,
                    waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                vec![Effect::Signal(Stage::Term), Effect::SetTimer(Stage::Term)],
            ),
            (
                Phase::Stopping {
                    profile_id,
                    stage: Stage::Term,
                    waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                Input::Deadline(Stage::Term),
            ) => (
                Phase::Stopping {
                    profile_id,
                    stage: Stage::Kill,
                    waiters,
                    suspenders,
                    shutdown,
                    exit,
                },
                vec![Effect::Signal(Stage::Kill), Effect::WarnKilled],
            ),

            // Status.
            (p @ Phase::Exited { .. }, Input::Status { ticket }) => {
                let state = state_of(&p);
                let kill_switch = self.kill_switch;
                (
                    Phase::Idle,
                    vec![reply(ticket, Reply::Status { state, kill_switch })],
                )
            }
            (p, Input::Status { ticket }) => {
                let state = state_of(&p);
                let kill_switch = self.kill_switch;
                (p, vec![reply(ticket, Reply::Status { state, kill_switch })])
            }
            // Taken by `handle` before the phase table (task 032).
            (p, Input::KillSwitch(_) | Input::KillSwitchOff { .. }) => (p, Vec::new()),

            // Shutdown.
            (
                p @ (Phase::Idle | Phase::Exited { .. } | Phase::Suspended { .. }),
                Input::Shutdown,
            ) => (p, vec![Effect::ShutdownDone]),
            (
                Phase::Running {
                    profile_id, otp, ..
                },
                Input::Shutdown,
            ) => {
                let mut effects = cancel_otp_timer(otp);
                effects.extend([Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)]);
                (
                    Phase::Stopping {
                        profile_id,
                        stage: Stage::Int,
                        waiters: Vec::new(),
                        suspenders: Vec::new(),
                        shutdown: true,
                        exit: None,
                    },
                    effects,
                )
            }
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    failed,
                    auth,
                    prompted,
                    ..
                },
                Input::Shutdown,
            ) => (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    shutdown: true,
                    failed,
                    auth,
                    prompted,
                },
                vec![],
            ),
            (
                Phase::Stopping {
                    profile_id,
                    stage,
                    waiters,
                    suspenders,
                    exit,
                    ..
                },
                Input::Shutdown,
            ) => (
                Phase::Stopping {
                    profile_id,
                    stage,
                    waiters,
                    suspenders,
                    shutdown: true,
                    exit,
                },
                vec![],
            ),

            // The code prompt (task 018).
            (
                Phase::Running {
                    profile_id,
                    link,
                    failure,
                    auth,
                    otp,
                },
                Input::Signal {
                    signal: Signal::Prompt(prompt),
                    ..
                },
            ) => {
                let first_code_prompt = auth == AuthInput::Password
                    && otp == Otp::None
                    && failure.is_none()
                    && link.is_none()
                    && !prompt.before_secret;
                match (prompt.kind, prompt.label) {
                    (PromptKind::Code, Some(label)) if first_code_prompt => (
                        Phase::Running {
                            profile_id,
                            link,
                            failure,
                            auth,
                            otp: Otp::Awaiting,
                        },
                        vec![
                            Effect::RequestOtp { profile_id, label },
                            Effect::SetOtpTimer,
                        ],
                    ),
                    // Every other kind, cell or a prompt with no label refuses (Guard 1's
                    // default branch).
                    _ => self_teardown(
                        profile_id,
                        link.is_some(),
                        failure.unwrap_or(ExitReason::UnexpectedPrompt),
                        otp,
                    ),
                }
            }
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    shutdown,
                    failed,
                    auth,
                    ..
                },
                Input::Signal {
                    signal: Signal::Prompt(_),
                    ..
                },
            ) => (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    suspenders,
                    shutdown,
                    failed,
                    auth,
                    prompted: true,
                },
                vec![],
            ),
            (
                Phase::Running {
                    profile_id,
                    link,
                    failure,
                    auth,
                    otp: Otp::Awaiting,
                },
                Input::ProvideOtp { ticket },
            ) => (
                Phase::Running {
                    profile_id,
                    link,
                    failure,
                    auth,
                    otp: Otp::Answered,
                },
                vec![
                    Effect::CancelOtpTimer,
                    Effect::WriteOtp,
                    reply(ticket, Reply::Connecting { profile_id }),
                ],
            ),
            (p, Input::ProvideOtp { ticket }) => {
                (p, vec![refused(ticket, TunnelError::NotAwaitingOtp)])
            }
            (
                Phase::Running {
                    profile_id,
                    link,
                    otp: Otp::Awaiting,
                    ..
                },
                Input::OtpDeadline,
            ) => self_teardown(
                profile_id,
                link.is_some(),
                ExitReason::OtpTimeout,
                // The timer has fired: nothing to cancel.
                Otp::None,
            ),

            // openconnect's signals: only `Running` takes them.
            (
                Phase::Running {
                    profile_id,
                    link,
                    failure,
                    auth,
                    otp,
                },
                Input::Signal {
                    signal: Signal::SessionCookie(cookie),
                    ..
                },
            ) => (
                Phase::Running {
                    profile_id,
                    link,
                    failure,
                    auth,
                    otp,
                },
                vec![Effect::IssueCookie { profile_id, cookie }],
            ),
            (
                Phase::Running {
                    profile_id,
                    link,
                    failure,
                    auth,
                    otp,
                },
                Input::Signal { signal, at },
            ) => {
                let (link, failure) = match (signal, failure) {
                    (Signal::Connected { ip }, failure) => (Some((ip, at)), failure),
                    (signal, None) => (link, reason_of(signal)),
                    (_, Some(first)) => {
                        self.ignored_signals = self.ignored_signals.saturating_add(1);
                        (link, Some(first))
                    }
                };
                (
                    Phase::Running {
                        profile_id,
                        link,
                        failure,
                        auth,
                        otp,
                    },
                    vec![],
                )
            }
            (p, Input::Signal { .. }) => {
                self.ignored_signals = self.ignored_signals.saturating_add(1);
                (p, vec![])
            }

            // Everything else (stale deadlines, start results or exits in another phase): ignored.
            (
                p,
                Input::Deadline(_)
                | Input::StartFinished(_)
                | Input::ChildExited { .. }
                | Input::OtpDeadline
                | Input::ProbeFinished(_),
            ) => (p, vec![]),
        };
        self.phase = next;
        effects
    }
}

/// `CancelOtpTimer` when a code is asked for, else nothing.
fn cancel_otp_timer(otp: Otp) -> Vec<Effect> {
    if otp == Otp::Awaiting {
        vec![Effect::CancelOtpTimer]
    } else {
        Vec::new()
    }
}

/// A Helper-side teardown of a running child (task 018): it ends `Exited { reason }`.
fn self_teardown(
    profile_id: ProfileId,
    was_connected: bool,
    reason: ExitReason,
    otp: Otp,
) -> (Phase, Vec<Effect>) {
    let mut effects = cancel_otp_timer(otp);
    effects.extend([Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)]);
    (
        Phase::Stopping {
            profile_id,
            stage: Stage::Int,
            waiters: Vec::new(),
            suspenders: Vec::new(),
            shutdown: false,
            exit: Some((reason, was_connected)),
        },
        effects,
    )
}

/// The reply to a probe's caller by how it ended (closed: no default arm).
fn probe_reply(end: ProbeEnd) -> Reply {
    match end {
        ProbeEnd::Pin(pin) => Reply::Fingerprint { pin },
        ProbeEnd::Failed(reason) => Reply::ProbeFailed { reason },
        ProbeEnd::Unavailable(reason) => Reply::Refused {
            error: TunnelError::OpenconnectUnavailable { reason },
        },
        ProbeEnd::SpawnFailed => Reply::Refused {
            error: TunnelError::SpawnFailed,
        },
    }
}

/// The `Exited` reason a failure signal sets; `None` for `Connected` (closed: no default arm).
fn reason_of(signal: Signal) -> Option<ExitReason> {
    match signal {
        Signal::Connected { .. } | Signal::SessionCookie(_) | Signal::Prompt(_) => None,
        Signal::AuthFailed => Some(ExitReason::AuthFailed),
        Signal::CookieRejected => Some(ExitReason::CookieRejected),
        Signal::CertUntrusted { pin } => Some(ExitReason::CertUntrusted { pin }),
        Signal::CertMismatch { pin } => Some(ExitReason::CertMismatch { pin }),
    }
}

fn state_of(phase: &Phase) -> TunnelState {
    match phase {
        Phase::Idle | Phase::Probing { .. } => TunnelState::Idle {},
        Phase::Running {
            profile_id,
            otp: Otp::Awaiting,
            ..
        } => TunnelState::AwaitingOtp {
            profile_id: *profile_id,
        },
        Phase::Starting { profile_id, .. }
        | Phase::Running {
            profile_id,
            link: None,
            ..
        } => TunnelState::Connecting {
            profile_id: *profile_id,
        },
        Phase::Running {
            profile_id,
            link: Some((ip, since)),
            ..
        } => TunnelState::Connected {
            profile_id: *profile_id,
            ip: *ip,
            since: *since,
        },
        Phase::Stopping { .. } => TunnelState::Disconnecting {},
        Phase::Exited {
            profile_id,
            reason,
            at,
            was_connected,
        } => TunnelState::Exited {
            profile_id: *profile_id,
            reason: reason.clone(),
            at: *at,
            was_connected: *was_connected,
        },
        Phase::Suspended { profile_id, at } => TunnelState::Suspended {
            profile_id: *profile_id,
            at: *at,
        },
    }
}

fn not_connected(waiters: &[Ticket]) -> Vec<Effect> {
    waiters
        .iter()
        .map(|&t| refused(t, TunnelError::NotConnected))
        .collect()
}

#[cfg(test)]
#[path = "tunnel_suspend_tests.rs"]
mod suspend_tests;

#[cfg(test)]
#[path = "tunnel_otp_tests.rs"]
mod otp_tests;

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::ipc::{ExitKind, TunnelState};
    use crate::profile::Fingerprint;

    const T1: Ticket = Ticket(1);
    const T2: Ticket = Ticket(2);
    const T3: Ticket = Ticket(3);
    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

    fn id() -> ProfileId {
        ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap()
    }

    fn pin() -> Fingerprint {
        Fingerprint::try_from(PIN).unwrap()
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn connect(t: Ticket) -> Input {
        Input::Connect {
            ticket: t,
            profile_id: id(),
            auth: AuthInput::Password,
        }
    }

    fn started() -> Input {
        Input::StartFinished(StartResult::Started)
    }

    fn sig(signal: Signal, at: u64) -> Input {
        Input::Signal { signal, at }
    }

    fn up(addr: &str, at: u64) -> Input {
        sig(Signal::Connected { ip: ip(addr) }, at)
    }

    fn r(t: Ticket, reply: Reply) -> Effect {
        Effect::Reply { ticket: t, reply }
    }

    fn no(t: Ticket, e: TunnelError) -> Effect {
        r(t, Reply::Refused { error: e })
    }

    fn status_reply(t: Ticket, state: TunnelState) -> Effect {
        r(
            t,
            Reply::Status {
                state,
                kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
            },
        )
    }

    fn connecting(t: Ticket) -> Effect {
        r(t, Reply::Connecting { profile_id: id() })
    }

    fn conn() -> TunnelState {
        TunnelState::Connecting { profile_id: id() }
    }

    fn linked(addr: &str, since: u64) -> TunnelState {
        TunnelState::Connected {
            profile_id: id(),
            ip: ip(addr),
            since,
        }
    }

    /// The Unix time every test's `ChildExited` carries.
    const AT: u64 = 1_700_000_042;

    fn gone(kind: ExitKind) -> Input {
        Input::ChildExited { kind, at: AT }
    }

    /// `Exited` of a run that never reported its address.
    fn exited_with(reason: ExitReason) -> TunnelState {
        TunnelState::Exited {
            profile_id: id(),
            reason,
            at: AT,
            was_connected: false,
        }
    }

    /// `Exited` of a run that had reported its address.
    fn exited_up(reason: ExitReason) -> TunnelState {
        TunnelState::Exited {
            profile_id: id(),
            reason,
            at: AT,
            was_connected: true,
        }
    }

    fn exited(k: ExitKind) -> TunnelState {
        exited_with(ExitReason::Exited { code_or_signal: k })
    }

    fn disconnected(t: Ticket, how: Teardown) -> Effect {
        r(t, Reply::Disconnected { how })
    }

    fn p(state: TunnelState) -> Effect {
        Effect::Publish(state)
    }

    const IDLE: TunnelState = TunnelState::Idle {};
    const DISC: TunnelState = TunnelState::Disconnecting {};

    fn int_on() -> Vec<Effect> {
        vec![
            Effect::Signal(Stage::Int),
            Effect::SetTimer(Stage::Int),
            p(DISC),
        ]
    }

    type Steps = Vec<(Input, Vec<Effect>)>;
    type Case = (&'static str, Steps, TunnelState);

    fn run_from_running() -> Steps {
        vec![
            (connect(T1), vec![Effect::Start, p(conn())]),
            (started(), vec![connecting(T1)]),
        ]
    }

    fn with_prefix(mut prefix: Steps, rest: Steps) -> Steps {
        prefix.extend(rest);
        prefix
    }

    fn check(cases: Vec<Case>) {
        for (name, steps, want) in cases {
            let mut m = Machine::new();
            for (i, (input, effects)) in steps.into_iter().enumerate() {
                assert_eq!(m.handle(input), effects, "{name}, step {i}");
            }
            assert_eq!(m.status(), want, "{name}: final state");
        }
    }

    /// T10 (006's T10 rows with the task 007 states and `Publish` effects).
    #[test]
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    fn machine_table() {
        let cases: Vec<Case> = vec![
            (
                "idle status",
                vec![(Input::Status { ticket: T1 }, vec![status_reply(T1, IDLE)])],
                IDLE,
            ),
            (
                "idle disconnect",
                vec![(
                    Input::Disconnect { ticket: T1 },
                    vec![no(T1, TunnelError::NotConnected)],
                )],
                IDLE,
            ),
            (
                "idle shutdown",
                vec![(Input::Shutdown, vec![Effect::ShutdownDone])],
                IDLE,
            ),
            (
                "idle connect starts",
                vec![(connect(T1), vec![Effect::Start, p(conn())])],
                conn(),
            ),
            (
                "starting status and second connect",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (Input::Status { ticket: T2 }, vec![status_reply(T2, conn())]),
                    (connect(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                ],
                conn(),
            ),
            ("started → running", run_from_running(), conn()),
            (
                "running connect refused, status",
                with_prefix(
                    run_from_running(),
                    vec![
                        (connect(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                        (Input::Status { ticket: T2 }, vec![status_reply(T2, conn())]),
                    ],
                ),
                conn(),
            ),
            (
                "unavailable",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (
                        Input::StartFinished(StartResult::Unavailable(
                            UnavailableReason::CopyInvalid,
                        )),
                        vec![
                            no(
                                T1,
                                TunnelError::OpenconnectUnavailable {
                                    reason: UnavailableReason::CopyInvalid,
                                },
                            ),
                            p(IDLE),
                        ],
                    ),
                ],
                IDLE,
            ),
            (
                "spawn failed",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (
                        Input::StartFinished(StartResult::SpawnFailed),
                        vec![no(T1, TunnelError::SpawnFailed), p(IDLE)],
                    ),
                ],
                IDLE,
            ),
            (
                "stdin failed → kill → exited",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (
                        Input::StartFinished(StartResult::StdinFailed),
                        vec![
                            no(T1, TunnelError::SpawnFailed),
                            Effect::Signal(Stage::Kill),
                        ],
                    ),
                    (Input::Status { ticket: T2 }, vec![status_reply(T2, conn())]),
                    (connect(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                    (Input::Disconnect { ticket: T3 }, vec![]),
                    (started(), vec![]),
                    (
                        gone(ExitKind::Code(7)),
                        vec![
                            no(T3, TunnelError::NotConnected),
                            p(exited(ExitKind::Code(7))),
                        ],
                    ),
                ],
                exited(ExitKind::Code(7)),
            ),
            (
                "disconnect clean",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Disconnect { ticket: T2 }, int_on()),
                        (Input::Status { ticket: T3 }, vec![status_reply(T3, DISC)]),
                        (connect(T3), vec![no(T3, TunnelError::AlreadyConnected)]),
                        (
                            gone(ExitKind::Signal(2)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                p(IDLE),
                            ],
                        ),
                        (Input::Deadline(Stage::Int), vec![]),
                    ],
                ),
                IDLE,
            ),
            (
                "two disconnects: one SIGINT, both replied",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Disconnect { ticket: T2 }, int_on()),
                        (Input::Disconnect { ticket: T3 }, vec![]),
                        (
                            gone(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                disconnected(T3, Teardown::Clean),
                                p(IDLE),
                            ],
                        ),
                    ],
                ),
                IDLE,
            ),
            (
                "terminated",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Disconnect { ticket: T2 }, int_on()),
                        (Input::Deadline(Stage::Term), vec![]),
                        (
                            Input::Deadline(Stage::Int),
                            vec![Effect::Signal(Stage::Term), Effect::SetTimer(Stage::Term)],
                        ),
                        (Input::Deadline(Stage::Int), vec![]),
                        (
                            gone(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Terminated),
                                p(IDLE),
                            ],
                        ),
                    ],
                ),
                IDLE,
            ),
            (
                "killed",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Disconnect { ticket: T2 }, int_on()),
                        (
                            Input::Deadline(Stage::Int),
                            vec![Effect::Signal(Stage::Term), Effect::SetTimer(Stage::Term)],
                        ),
                        (
                            Input::Deadline(Stage::Term),
                            vec![Effect::Signal(Stage::Kill), Effect::WarnKilled],
                        ),
                        (Input::Deadline(Stage::Term), vec![]),
                        (Input::Deadline(Stage::Kill), vec![]),
                        (Input::Status { ticket: T3 }, vec![status_reply(T3, DISC)]),
                        (
                            gone(ExitKind::Signal(9)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Killed),
                                p(IDLE),
                            ],
                        ),
                    ],
                ),
                IDLE,
            ),
            (
                "unexpected exit, status read once, reconnect",
                with_prefix(
                    run_from_running(),
                    vec![
                        (gone(ExitKind::Code(2)), vec![p(exited(ExitKind::Code(2)))]),
                        (Input::Deadline(Stage::Int), vec![]),
                        (
                            Input::Disconnect { ticket: T2 },
                            vec![no(T2, TunnelError::NotConnected)],
                        ),
                        (
                            Input::Status { ticket: T2 },
                            vec![status_reply(T2, exited(ExitKind::Code(2))), p(IDLE)],
                        ),
                        (Input::Status { ticket: T2 }, vec![status_reply(T2, IDLE)]),
                    ],
                ),
                IDLE,
            ),
            (
                "exited then connect",
                with_prefix(
                    run_from_running(),
                    vec![
                        (
                            gone(ExitKind::Signal(11)),
                            vec![p(exited(ExitKind::Signal(11)))],
                        ),
                        (connect(T2), vec![Effect::Start, p(conn())]),
                    ],
                ),
                conn(),
            ),
            (
                "exited shutdown",
                with_prefix(
                    run_from_running(),
                    vec![
                        (gone(ExitKind::Other), vec![p(exited(ExitKind::Other))]),
                        (Input::Shutdown, vec![Effect::ShutdownDone]),
                    ],
                ),
                exited(ExitKind::Other),
            ),
            (
                "disconnect while starting, then started",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (Input::Disconnect { ticket: T2 }, vec![]),
                    (
                        started(),
                        vec![
                            connecting(T1),
                            Effect::Signal(Stage::Int),
                            Effect::SetTimer(Stage::Int),
                            p(DISC),
                        ],
                    ),
                    (
                        gone(ExitKind::Code(0)),
                        vec![
                            Effect::CancelTimer,
                            disconnected(T2, Teardown::Clean),
                            p(IDLE),
                        ],
                    ),
                ],
                IDLE,
            ),
            (
                "disconnect while starting, then unavailable",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (Input::Disconnect { ticket: T2 }, vec![]),
                    (
                        Input::StartFinished(StartResult::Unavailable(
                            UnavailableReason::VersionTimeout,
                        )),
                        vec![
                            no(
                                T1,
                                TunnelError::OpenconnectUnavailable {
                                    reason: UnavailableReason::VersionTimeout,
                                },
                            ),
                            no(T2, TunnelError::NotConnected),
                            p(IDLE),
                        ],
                    ),
                ],
                IDLE,
            ),
            (
                "shutdown while running",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Shutdown, int_on()),
                        (Input::Disconnect { ticket: T2 }, vec![]),
                        (Input::Shutdown, vec![]),
                        (
                            gone(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                Effect::ShutdownDone,
                                p(IDLE),
                            ],
                        ),
                    ],
                ),
                IDLE,
            ),
            (
                "shutdown while stopping",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Disconnect { ticket: T2 }, int_on()),
                        (Input::Shutdown, vec![]),
                        (
                            gone(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                Effect::ShutdownDone,
                                p(IDLE),
                            ],
                        ),
                    ],
                ),
                IDLE,
            ),
            (
                "shutdown while starting, then started",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (Input::Shutdown, vec![]),
                    (
                        started(),
                        vec![
                            connecting(T1),
                            Effect::Signal(Stage::Int),
                            Effect::SetTimer(Stage::Int),
                            p(DISC),
                        ],
                    ),
                    (
                        gone(ExitKind::Code(0)),
                        vec![Effect::CancelTimer, Effect::ShutdownDone, p(IDLE)],
                    ),
                ],
                IDLE,
            ),
            (
                "shutdown while starting, then spawn failed",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (Input::Shutdown, vec![]),
                    (
                        Input::StartFinished(StartResult::SpawnFailed),
                        vec![
                            no(T1, TunnelError::SpawnFailed),
                            Effect::ShutdownDone,
                            p(IDLE),
                        ],
                    ),
                ],
                IDLE,
            ),
            (
                "shutdown while starting, then stdin failed",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (Input::Shutdown, vec![]),
                    (
                        Input::StartFinished(StartResult::StdinFailed),
                        vec![
                            no(T1, TunnelError::SpawnFailed),
                            Effect::Signal(Stage::Kill),
                        ],
                    ),
                    (
                        gone(ExitKind::Signal(9)),
                        vec![Effect::ShutdownDone, p(exited(ExitKind::Signal(9)))],
                    ),
                ],
                exited(ExitKind::Signal(9)),
            ),
            (
                "stray inputs in idle and running",
                with_prefix(
                    vec![
                        (started(), vec![]),
                        (gone(ExitKind::Code(1)), vec![]),
                        (Input::Deadline(Stage::Int), vec![]),
                    ],
                    with_prefix(
                        run_from_running(),
                        vec![
                            (started(), vec![]),
                            (Input::StartFinished(StartResult::SpawnFailed), vec![]),
                            (Input::Deadline(Stage::Term), vec![]),
                        ],
                    ),
                ),
                conn(),
            ),
        ];
        check(cases);
    }

    fn every_signal() -> Vec<Signal> {
        vec![
            Signal::Connected { ip: ip("10.0.0.1") },
            Signal::Connected {
                ip: ip("2001:db8::1"),
            },
            Signal::CertUntrusted { pin: pin() },
            Signal::CertMismatch { pin: pin() },
            Signal::AuthFailed,
            Signal::CookieRejected,
        ]
    }

    fn every_reason() -> Vec<ExitReason> {
        vec![
            ExitReason::AuthFailed,
            ExitReason::CertUntrusted { pin: pin() },
            ExitReason::CertMismatch { pin: pin() },
            ExitReason::CookieRejected,
            ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
        ]
    }

    /// Machines in each phase that takes no signal, with their name.
    fn deaf_phases() -> Vec<(String, Machine)> {
        let mut out = Vec::new();
        out.push(("idle".to_owned(), Machine::new()));
        let mut m = Machine::new();
        m.handle(connect(T1));
        out.push(("starting".to_owned(), m.clone()));
        m.handle(Input::StartFinished(StartResult::StdinFailed));
        out.push(("starting, stdin failed".to_owned(), m));
        for deadlines in 0..3 {
            let mut m = Machine::new();
            m.handle(connect(T1));
            m.handle(started());
            m.handle(Input::Disconnect { ticket: T2 });
            for stage in [Stage::Int, Stage::Term].iter().take(deadlines) {
                m.handle(Input::Deadline(*stage));
            }
            out.push((format!("stopping after {deadlines} deadlines"), m));
        }
        for reason in every_reason() {
            let mut m = Machine::new();
            m.handle(connect(T1));
            m.handle(started());
            if let Some(s) = match &reason {
                ExitReason::AuthFailed => Some(Signal::AuthFailed),
                ExitReason::CookieRejected => Some(Signal::CookieRejected),
                ExitReason::CertUntrusted { pin } => {
                    Some(Signal::CertUntrusted { pin: pin.clone() })
                }
                ExitReason::CertMismatch { pin } => Some(Signal::CertMismatch { pin: pin.clone() }),
                // Not in `every_reason` (Helper-side teardowns, task 018's tests).
                ExitReason::Exited { .. }
                | ExitReason::UnexpectedPrompt
                | ExitReason::OtpTimeout => None,
            } {
                m.handle(sig(s, 1));
            }
            m.handle(gone(ExitKind::Code(1)));
            assert_eq!(m.status(), exited_with(reason.clone()));
            out.push((format!("exited {}", reason.kind()), m));
        }
        out
    }

    /// T11: every (phase, signal) pair. Only `Running` takes a signal; every other pair changes
    /// nothing and is counted.
    #[test]
    fn every_phase_signal_pair() {
        for (name, base) in deaf_phases() {
            for signal in every_signal() {
                let mut m = base.clone();
                let before = m.status();
                assert_eq!(
                    m.handle(sig(signal.clone(), 9)),
                    vec![],
                    "{name} {signal:?}"
                );
                assert_eq!(m.status(), before, "{name} {signal:?}");
                assert_eq!(m.ignored_signals(), base.ignored_signals() + 1, "{name}");
            }
        }
        // Running without an address, with one, and with a failure recorded.
        let running = || {
            let mut m = Machine::new();
            m.handle(connect(T1));
            m.handle(started());
            m
        };
        for signal in every_signal() {
            let mut m = running();
            let effects = m.handle(sig(signal.clone(), 9));
            if let Signal::Connected { ip } = &signal {
                let want = TunnelState::Connected {
                    profile_id: id(),
                    ip: *ip,
                    since: 9,
                };
                assert_eq!(effects, vec![p(want.clone())]);
                assert_eq!(m.status(), want);
            } else {
                assert_eq!(effects, vec![], "{signal:?}");
                assert_eq!(m.status(), conn());
            }
            assert_eq!(m.ignored_signals(), 0);
            // A failure first, then the same signal again.
            let mut f = running();
            f.handle(sig(Signal::AuthFailed, 1));
            let effects = f.handle(sig(signal.clone(), 9));
            let counted = u64::from(!matches!(signal, Signal::Connected { .. }));
            assert_eq!(f.ignored_signals(), counted, "{signal:?}");
            assert_eq!(effects.len(), usize::from(counted == 0), "{signal:?}");
            f.handle(gone(ExitKind::Code(1)));
            // Task 010: an address reported after the failure still counts as connected.
            let want = if matches!(signal, Signal::Connected { .. }) {
                exited_up(ExitReason::AuthFailed)
            } else {
                exited_with(ExitReason::AuthFailed)
            };
            assert_eq!(f.status(), want, "{signal:?}");
        }
    }

    /// T12: the scripted sequence and "one Publish per change".
    #[test]
    fn connect_signal_disconnect_sequence() {
        check(vec![(
            "connect, two addresses, disconnect",
            vec![
                (connect(T1), vec![Effect::Start, p(conn())]),
                (started(), vec![connecting(T1)]),
                (up("10.0.0.1", 5), vec![p(linked("10.0.0.1", 5))]),
                (up("10.0.0.1", 5), vec![]),
                (up("10.0.0.1", 6), vec![p(linked("10.0.0.1", 6))]),
                (up("10.0.0.2", 6), vec![p(linked("10.0.0.2", 6))]),
                (
                    Input::Status { ticket: T2 },
                    vec![status_reply(T2, linked("10.0.0.2", 6))],
                ),
                (Input::Disconnect { ticket: T2 }, int_on()),
                (up("10.0.0.3", 7), vec![]),
                (
                    gone(ExitKind::Code(0)),
                    vec![
                        Effect::CancelTimer,
                        disconnected(T2, Teardown::Clean),
                        p(IDLE),
                    ],
                ),
            ],
            IDLE,
        )]);
    }

    /// T13: the exit reasons.
    #[test]
    fn exit_reasons() {
        let pairs = [
            (Signal::AuthFailed, ExitReason::AuthFailed),
            (Signal::CookieRejected, ExitReason::CookieRejected),
            (
                Signal::CertUntrusted { pin: pin() },
                ExitReason::CertUntrusted { pin: pin() },
            ),
            (
                Signal::CertMismatch { pin: pin() },
                ExitReason::CertMismatch { pin: pin() },
            ),
        ];
        for (signal, reason) in pairs {
            for connected_first in [false, true] {
                let mut m = Machine::new();
                m.handle(connect(T1));
                m.handle(started());
                if connected_first {
                    m.handle(up("10.0.0.1", 1));
                }
                assert_eq!(m.handle(sig(signal.clone(), 2)), vec![]);
                for second in every_signal() {
                    if !matches!(second, Signal::Connected { .. }) {
                        m.handle(sig(second, 3));
                    }
                }
                assert_eq!(m.ignored_signals(), 4, "{signal:?}");
                let want = if connected_first {
                    exited_up(reason.clone())
                } else {
                    exited_with(reason.clone())
                };
                assert_eq!(m.handle(gone(ExitKind::Code(1))), vec![p(want)]);
            }
            // A teardown ends in `Idle` whatever was recorded.
            let mut m = Machine::new();
            m.handle(connect(T1));
            m.handle(started());
            m.handle(sig(signal.clone(), 2));
            m.handle(Input::Disconnect { ticket: T2 });
            m.handle(gone(ExitKind::Code(1)));
            assert_eq!(m.status(), IDLE);
        }
        let mut m = Machine::new();
        m.handle(connect(T1));
        m.handle(started());
        m.handle(up("10.0.0.1", 1));
        m.handle(gone(ExitKind::Signal(11)));
        assert_eq!(
            m.status(),
            exited_up(ExitReason::Exited {
                code_or_signal: ExitKind::Signal(11)
            })
        );
    }

    /// T14: `Configured as` before the password was written is ignored.
    #[test]
    fn connected_before_auth_is_ignored() {
        let mut m = Machine::new();
        m.handle(connect(T1));
        assert_eq!(m.handle(up("1.2.3.4", 1)), vec![]);
        assert_eq!(m.status(), conn());
        assert_eq!(m.ignored_signals(), 1);
        m.handle(started());
        assert_eq!(m.handle(up("1.2.3.4", 2)), vec![p(linked("1.2.3.4", 2))]);
    }

    fn every_input() -> Vec<Input> {
        let mut v = vec![
            connect(T1),
            Input::Disconnect { ticket: T1 },
            Input::Status { ticket: T1 },
            Input::Shutdown,
            gone(ExitKind::Code(0)),
            gone(ExitKind::Signal(9)),
            gone(ExitKind::Other),
        ];
        for s in [Stage::Int, Stage::Term, Stage::Kill] {
            v.push(Input::Deadline(s));
        }
        for r in [
            StartResult::Started,
            StartResult::Unavailable(UnavailableReason::CopyInvalid),
            StartResult::SpawnFailed,
            StartResult::StdinFailed,
        ] {
            v.push(Input::StartFinished(r));
        }
        for (i, s) in every_signal().into_iter().enumerate() {
            v.push(sig(s, i as u64 % 2));
        }
        v.push(Input::Probe { ticket: T2 });
        // Task 014 inputs (merge): the one-slot proptests also cover them with `Probing`.
        v.push(Input::Suspend { ticket: T3 });
        v.push(Input::Kick {
            ticket: T3,
            now: Instant::now(),
        });
        v.push(Input::Deadline(Stage::Hup));
        for e in every_probe_end() {
            v.push(Input::ProbeFinished(e));
        }
        v
    }

    fn every_probe_end() -> Vec<ProbeEnd> {
        vec![
            ProbeEnd::Pin(pin()),
            ProbeEnd::Failed(ProbeFailure::Network),
            ProbeEnd::Failed(ProbeFailure::Timeout),
            ProbeEnd::Failed(ProbeFailure::Shutdown),
            ProbeEnd::Unavailable(UnavailableReason::CopyInvalid),
            ProbeEnd::SpawnFailed,
        ]
    }

    fn probe(t: Ticket) -> Input {
        Input::Probe { ticket: t }
    }

    /// Task 013 T10: the probe rows of the module docs, each from its phase.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    fn probe_transition_table() {
        let fp = |p: Fingerprint| Reply::Fingerprint { pin: p };
        let failed = |reason| Reply::ProbeFailed { reason };
        let mut cases: Vec<Case> = vec![
            (
                "idle probe, pin",
                vec![
                    (probe(T1), vec![Effect::StartProbe]),
                    (
                        Input::ProbeFinished(ProbeEnd::Pin(pin())),
                        vec![r(T1, fp(pin()))],
                    ),
                ],
                IDLE,
            ),
            (
                "probe slot: busy, not connected, idle status",
                vec![
                    (probe(T1), vec![Effect::StartProbe]),
                    (probe(T2), vec![no(T2, TunnelError::Busy)]),
                    (connect(T3), vec![no(T3, TunnelError::Busy)]),
                    (
                        Input::Disconnect { ticket: T2 },
                        vec![no(T2, TunnelError::NotConnected)],
                    ),
                    (Input::Status { ticket: T3 }, vec![status_reply(T3, IDLE)]),
                    (sig(Signal::AuthFailed, 1), vec![]),
                    (Input::Deadline(Stage::Int), vec![]),
                    (started(), vec![]),
                    (gone(ExitKind::Code(1)), vec![]),
                    (
                        Input::ProbeFinished(ProbeEnd::Failed(ProbeFailure::Timeout)),
                        vec![r(T1, failed(ProbeFailure::Timeout))],
                    ),
                    // The slot is free again.
                    (connect(T2), vec![Effect::Start, p(conn())]),
                ],
                conn(),
            ),
            (
                "shutdown during probe",
                vec![
                    (probe(T1), vec![Effect::StartProbe]),
                    (Input::Shutdown, vec![Effect::StopProbe]),
                    (
                        Input::ProbeFinished(ProbeEnd::Failed(ProbeFailure::Network)),
                        vec![r(T1, failed(ProbeFailure::Shutdown)), Effect::ShutdownDone],
                    ),
                ],
                IDLE,
            ),
            (
                "probe while starting, running, stopping",
                vec![
                    (connect(T1), vec![Effect::Start, p(conn())]),
                    (probe(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                    (started(), vec![connecting(T1)]),
                    (probe(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                    (Input::Disconnect { ticket: T3 }, int_on()),
                    (probe(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                ],
                DISC,
            ),
            (
                "exited then probe publishes idle",
                with_prefix(
                    run_from_running(),
                    vec![
                        (gone(ExitKind::Code(1)), vec![p(exited(ExitKind::Code(1)))]),
                        (probe(T2), vec![Effect::StartProbe, p(IDLE)]),
                    ],
                ),
                IDLE,
            ),
            (
                "probe finished outside probing: ignored",
                vec![(Input::ProbeFinished(ProbeEnd::Pin(pin())), vec![])],
                IDLE,
            ),
        ];
        for (end, want) in [
            (
                ProbeEnd::Failed(ProbeFailure::Network),
                failed(ProbeFailure::Network),
            ),
            (
                ProbeEnd::Unavailable(UnavailableReason::VersionTimeout),
                Reply::Refused {
                    error: TunnelError::OpenconnectUnavailable {
                        reason: UnavailableReason::VersionTimeout,
                    },
                },
            ),
            (
                ProbeEnd::SpawnFailed,
                Reply::Refused {
                    error: TunnelError::SpawnFailed,
                },
            ),
        ] {
            cases.push((
                "probe end mapping",
                vec![
                    (probe(T1), vec![Effect::StartProbe]),
                    (Input::ProbeFinished(end), vec![r(T1, want)]),
                ],
                IDLE,
            ));
        }
        check(cases);
        // A signal in `Probing` is counted as ignored.
        let mut m = Machine::new();
        m.handle(probe(T1));
        m.handle(sig(Signal::CertMismatch { pin: pin() }, 1));
        assert_eq!(m.ignored_signals(), 1);
    }

    /// T11 (006): `Idle` and `Exited` never emit a signal, whatever comes in.
    #[test]
    fn idle_and_exited_never_signal() {
        for input in every_input() {
            let mut idle = Machine::new();
            let mut ex = Machine::new();
            ex.handle(connect(T1));
            ex.handle(started());
            ex.handle(gone(ExitKind::Code(2)));
            for m in [&mut idle, &mut ex] {
                let effects = m.handle(input.clone());
                assert!(
                    !effects.iter().any(|e| matches!(e, Effect::Signal(_))),
                    "{input:?}: {effects:?}"
                );
            }
        }
    }

    /// T12 (006).
    #[test]
    fn teardown_waits_are_10_and_5_seconds() {
        assert_eq!(SIGINT_WAIT, Duration::from_secs(10));
        assert_eq!(SIGTERM_WAIT, Duration::from_secs(5));
    }

    proptest! {
        /// T15: each input yields `Publish(s)` exactly when the wire state changed, `s` is the new
        /// state, and it is the last effect.
        #[test]
        /// Task 013 T11: one child at a time — `StartProbe` only from `Idle`/`Exited`, and
        /// neither `Start` nor `StartProbe` while the other's run holds the slot.
        #[test]
        fn proptest_one_child_at_a_time(
            picks in proptest::collection::vec(0usize..64, 0..80),
        ) {
            let inputs = every_input();
            let mut m = Machine::new();
            for i in picks {
                let before = m.status();
                let probing = matches!(m.phase, Phase::Probing { .. });
                let tunnel = matches!(
                    m.phase,
                    Phase::Starting { .. } | Phase::Running { .. } | Phase::Stopping { .. }
                );
                let effects = m.handle(inputs[i % inputs.len()].clone());
                if effects.contains(&Effect::StartProbe) {
                    prop_assert!(!probing && !tunnel, "{:?}", before);
                }
                if effects.contains(&Effect::Start) {
                    prop_assert!(!probing && !tunnel, "{:?}", before);
                }
            }
        }

        #[test]
        fn proptest_publish_iff_changed(
            picks in proptest::collection::vec(0usize..24, 0..60),
        ) {
            let inputs = every_input();
            let mut m = Machine::new();
            for i in picks {
                let before = m.status();
                let effects = m.handle(inputs[i % inputs.len()].clone());
                let after = m.status();
                let publishes: Vec<&Effect> =
                    effects.iter().filter(|e| matches!(e, Effect::Publish(_))).collect();
                if before == after {
                    prop_assert!(publishes.is_empty(), "{:?}", effects);
                } else {
                    let want = Effect::Publish(after.clone());
                    prop_assert_eq!(publishes, vec![&want]);
                    prop_assert_eq!(effects.last(), Some(&Effect::Publish(after)));
                }
            }
        }
    }

    /// T23: a `SessionCookie` signal is issued only in `Running` (every sub-state), never
    /// published, and ignored (counted) in every other phase.
    #[test]
    fn session_cookie_only_in_running() {
        let ck = || SessionCookie::from_bytes(b"ck").unwrap();
        let cookie_sig = || sig(Signal::SessionCookie(ck()), 9);
        let running = || {
            let mut m = Machine::new();
            m.handle(connect(T1));
            m.handle(started());
            m
        };
        let mut phases: Vec<(&str, Machine, bool)> = Vec::new();
        phases.push(("idle", Machine::new(), false));
        let mut m = Machine::new();
        m.handle(connect(T1));
        phases.push(("starting", m, false));
        phases.push(("running", running(), true));
        let mut m = running();
        m.handle(up("10.0.0.1", 5));
        phases.push(("running linked", m, true));
        let mut m = running();
        m.handle(sig(Signal::AuthFailed, 5));
        phases.push(("running failed", m, true));
        let mut m = running();
        m.handle(Input::Disconnect { ticket: T2 });
        phases.push(("stopping", m, false));
        let mut m = running();
        m.handle(gone(ExitKind::Code(1)));
        phases.push(("exited", m, false));
        for (name, mut m, issues) in phases {
            let before = m.clone();
            let effects = m.handle(cookie_sig());
            let ignored = before.ignored_signals();
            if issues {
                assert_eq!(
                    effects,
                    vec![Effect::IssueCookie {
                        profile_id: id(),
                        cookie: ck()
                    }],
                    "{name}"
                );
                assert_eq!(m.ignored_signals(), ignored, "{name}");
            } else {
                assert_eq!(effects, vec![], "{name}");
                assert_eq!(m.ignored_signals(), ignored + 1, "{name}");
            }
            assert_eq!(m.status(), before.status(), "{name}");
        }
        // A cookie never sets the failure reason: the child's exit stays `Exited { code }`.
        let mut m = running();
        m.handle(cookie_sig());
        m.handle(gone(ExitKind::Code(0)));
        assert_eq!(m.status(), exited(ExitKind::Code(0)));
    }

    /// Review r1 finding 2: `Effect::IssueCookie`'s `Debug` hides the cookie.
    #[test]
    fn issue_cookie_debug_redacts() {
        let e = Effect::IssueCookie {
            profile_id: id(),
            cookie: SessionCookie::from_bytes(b"PLANTED-eff-ck").unwrap(),
        };
        let i = Input::Signal {
            signal: Signal::SessionCookie(SessionCookie::from_bytes(b"PLANTED-in-ck").unwrap()),
            at: 1,
        };
        for text in [
            format!("{e:?}"),
            format!("{e:#?}"),
            format!("{i:?}"),
            format!("{i:#?}"),
        ] {
            assert!(!text.contains("PLANTED"), "{text}");
            assert!(text.contains("SessionCookie([REDACTED])"), "{text}");
        }
    }

    /// Task 010 T12b: `Exited` carries the reap time it was fed and `was_connected` = whether
    /// the run had reported its address: `Running` with an address → `true`; `Running` without
    /// one (also after an `AuthFailed` line) and a failed start → `false`.
    #[test]
    fn exited_carries_at_and_was_connected() {
        type Setup = Box<dyn Fn(&mut Machine)>;
        let feed = |setup: &dyn Fn(&mut Machine)| {
            let mut m = Machine::new();
            m.handle(connect(T1));
            setup(&mut m);
            m.handle(Input::ChildExited {
                kind: ExitKind::Code(1),
                at: 42,
            });
            m.status()
        };
        let state = |reason: ExitReason, was_connected: bool| TunnelState::Exited {
            profile_id: id(),
            reason,
            at: 42,
            was_connected,
        };
        let code1 = || ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        };
        let rows: Vec<(&str, Setup, TunnelState)> = vec![
            (
                "running with an address",
                Box::new(|m| {
                    m.handle(started());
                    m.handle(up("10.0.0.1", 5));
                }),
                state(code1(), true),
            ),
            (
                "running without an address",
                Box::new(|m| {
                    m.handle(started());
                }),
                state(code1(), false),
            ),
            (
                "auth failed before an address",
                Box::new(|m| {
                    m.handle(started());
                    m.handle(sig(Signal::AuthFailed, 3));
                }),
                state(ExitReason::AuthFailed, false),
            ),
            (
                "failed start (stdin)",
                Box::new(|m| {
                    m.handle(Input::StartFinished(StartResult::StdinFailed));
                }),
                state(code1(), false),
            ),
        ];
        for (name, setup, want) in rows {
            assert_eq!(feed(&*setup), want, "{name}");
        }
    }

    /// T11 (task 032): the kill-switch rows of the machine.
    #[test]
    fn kill_switch_rows() {
        use crate::killswitch::KillSwitchStatus as K;
        type Setup = fn(&mut Machine);
        // StartFinished(KillSwitchFailed) → Refused, Idle, publish.
        let mut m = Machine::new();
        m.handle(connect(T1));
        assert_eq!(
            m.handle(Input::StartFinished(StartResult::KillSwitchFailed)),
            vec![
                r(
                    T1,
                    Reply::Refused {
                        error: TunnelError::KillSwitchFailed
                    }
                ),
                Effect::Publish(TunnelState::Idle {}),
            ]
        );
        // a waiter of the failed start is refused NotConnected
        let mut m = Machine::new();
        m.handle(connect(T1));
        m.handle(Input::Disconnect { ticket: T2 });
        let fx = m.handle(Input::StartFinished(StartResult::KillSwitchFailed));
        assert!(fx.contains(&r(
            T1,
            Reply::Refused {
                error: TunnelError::KillSwitchFailed
            }
        )));
        assert_eq!(m.status(), TunnelState::Idle {});

        // Status carries the kill switch; each change publishes once, a repeat nothing.
        let mut m = Machine::new();
        assert_eq!(
            m.handle(Input::Status { ticket: T1 }),
            vec![r(
                T1,
                Reply::Status {
                    state: TunnelState::Idle {},
                    kill_switch: K::Inactive
                }
            )]
        );
        assert_eq!(m.handle(Input::KillSwitch(K::Inactive)), vec![]);
        assert_eq!(
            m.handle(Input::KillSwitch(K::Active)),
            vec![Effect::PublishKillSwitch(K::Active)]
        );
        assert_eq!(m.handle(Input::KillSwitch(K::Active)), vec![]);
        assert_eq!(
            m.handle(Input::KillSwitch(K::Degraded)),
            vec![Effect::PublishKillSwitch(K::Degraded)]
        );
        assert_eq!(
            m.handle(Input::Status { ticket: T2 }),
            vec![r(
                T2,
                Reply::Status {
                    state: TunnelState::Idle {},
                    kill_switch: K::Degraded
                }
            )]
        );
        assert_eq!(
            m.handle(Input::KillSwitch(K::Active)),
            vec![Effect::PublishKillSwitch(K::Active)]
        );

        // KillSwitchOff in each phase → ClearKillSwitch, phase unchanged.
        let phases: [(&str, Setup); 5] = [
            ("idle", |_| {}),
            ("starting", |m| {
                m.handle(connect(T1));
            }),
            ("running", |m| {
                m.handle(connect(T1));
                m.handle(started());
            }),
            ("stopping", |m| {
                m.handle(connect(T1));
                m.handle(started());
                m.handle(Input::Disconnect { ticket: T2 });
            }),
            ("suspended", |m| {
                m.handle(connect(T1));
                m.handle(started());
                m.handle(Input::Suspend { ticket: T2 });
                m.handle(Input::ChildExited {
                    kind: ExitKind::Code(0),
                    at: 9,
                });
            }),
        ];
        for (name, setup) in phases {
            let mut m = Machine::new();
            setup(&mut m);
            let before = m.clone();
            assert_eq!(
                m.handle(Input::KillSwitchOff { ticket: T3 }),
                vec![Effect::ClearKillSwitch { ticket: T3 }],
                "{name}"
            );
            assert_eq!(m, before, "{name}");
        }
    }
}
