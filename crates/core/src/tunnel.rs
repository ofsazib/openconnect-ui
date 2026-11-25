//! The Helper's Tunnel state machine: pure, with no clock and no process.
//!
//! The Helper's Tunnel actor feeds it [`Input`]s and carries out the [`Effect`]s it returns; the
//! machine decides every reply, signal and timer. Phases: `Idle` → `Starting` (verify, spawn,
//! stdin write) → `Running` → `Stopping` (SIGINT, then after [`SIGINT_WAIT`] SIGTERM, then after
//! [`SIGTERM_WAIT`] SIGKILL) → `Idle`; `Running` → `Exited` when openconnect ends without a
//! `Disconnect`, reported by one `Status`, then `Idle`. A [`Effect::Signal`] names no process: the
//! actor sends it to the one child it holds.

use std::time::Duration;

use crate::ipc::{ExitKind, Reply, Teardown, TunnelError, TunnelState, UnavailableReason};
use crate::profile::ProfileId;

/// How long the teardown waits after SIGINT before sending SIGTERM.
pub const SIGINT_WAIT: Duration = Duration::from_secs(10);

/// How long the teardown waits after SIGTERM before sending SIGKILL.
pub const SIGTERM_WAIT: Duration = Duration::from_secs(5);

/// Identifies the caller of one command; its reply carries the same ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket(pub u64);

/// A teardown stage: which signal was sent last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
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
            Self::Int => Teardown::Clean,
            Self::Term => Teardown::Terminated,
            Self::Kill => Teardown::Killed,
        }
    }
}

/// How the start of a `Connect` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartResult {
    /// openconnect runs and has read nothing more: the secret and `\n` were written, stdin closed.
    Started {
        /// When it was spawned, in seconds since the Unix epoch.
        since: u64,
    },
    /// `verify()` refused.
    Unavailable(UnavailableReason),
    /// The spawn failed; no child exists.
    SpawnFailed,
    /// The child was spawned but its stdin could not be written; the child exists.
    StdinFailed,
}

/// What the machine reacts to (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A `Connect` for this Profile.
    Connect {
        /// The caller.
        ticket: Ticket,
        /// The Profile.
        profile_id: ProfileId,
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
    /// The Helper is stopping (SIGINT/SIGTERM).
    Shutdown,
    /// The start task ended.
    StartFinished(StartResult),
    /// The child exited and was reaped.
    ChildExited(ExitKind),
    /// The teardown timer for this stage ran out.
    Deadline(Stage),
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
    /// Send this stage's signal to the child the actor holds.
    Signal(Stage),
    /// Arm the one teardown timer for this stage (replacing any other).
    SetTimer(Stage),
    /// Disarm the teardown timer.
    CancelTimer,
    /// Log the SIGKILL as a warning.
    WarnKilled,
    /// Shutdown finished: no child is left.
    ShutdownDone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Idle,
    Starting {
        profile_id: ProfileId,
        connector: Ticket,
        waiters: Vec<Ticket>,
        shutdown: bool,
        failed: bool,
    },
    Running {
        profile_id: ProfileId,
        since: u64,
    },
    Stopping {
        profile_id: ProfileId,
        since: u64,
        stage: Stage,
        waiters: Vec<Ticket>,
        shutdown: bool,
    },
    Exited {
        profile_id: ProfileId,
        code_or_signal: ExitKind,
    },
}

/// The Tunnel state machine. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    phase: Phase,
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
        Self { phase: Phase::Idle }
    }

    /// What `Status` would report now (without the read-once effect of `Exited`).
    #[must_use]
    pub fn status(&self) -> TunnelState {
        state_of(&self.phase)
    }

    /// Feeds one input; returns the effects in the order the actor carries them out.
    #[allow(
        clippy::too_many_lines,
        reason = "one flat match: the transition table of the module docs"
    )]
    pub fn handle(&mut self, input: Input) -> Vec<Effect> {
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        let (next, effects) = match (phase, input) {
            // Connect.
            (Phase::Idle | Phase::Exited { .. }, Input::Connect { ticket, profile_id }) => (
                Phase::Starting {
                    profile_id,
                    connector: ticket,
                    waiters: Vec::new(),
                    shutdown: false,
                    failed: false,
                },
                vec![Effect::Start],
            ),
            (
                p @ (Phase::Starting { .. } | Phase::Running { .. } | Phase::Stopping { .. }),
                Input::Connect { ticket, .. },
            ) => (p, vec![refused(ticket, TunnelError::AlreadyConnected)]),

            // The start finished.
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    shutdown,
                    failed: false,
                },
                Input::StartFinished(StartResult::Started { since }),
            ) => {
                let mut effects = vec![reply(connector, Reply::Connecting { profile_id })];
                if waiters.is_empty() && !shutdown {
                    (Phase::Running { profile_id, since }, effects)
                } else {
                    effects.push(Effect::Signal(Stage::Int));
                    effects.push(Effect::SetTimer(Stage::Int));
                    (
                        Phase::Stopping {
                            profile_id,
                            since,
                            stage: Stage::Int,
                            waiters,
                            shutdown,
                        },
                        effects,
                    )
                }
            }
            (
                Phase::Starting {
                    connector,
                    waiters,
                    shutdown,
                    failed: false,
                    ..
                },
                Input::StartFinished(
                    result @ (StartResult::Unavailable(_) | StartResult::SpawnFailed),
                ),
            ) => {
                let error = match result {
                    StartResult::Unavailable(reason) => {
                        TunnelError::OpenconnectUnavailable { reason }
                    }
                    _ => TunnelError::SpawnFailed,
                };
                let mut effects = vec![refused(connector, error)];
                effects.extend(not_connected(&waiters));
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
                    shutdown,
                    failed: false,
                },
                Input::StartFinished(StartResult::StdinFailed),
            ) => (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    shutdown,
                    failed: true,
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
                    shutdown,
                    failed: true,
                    ..
                },
                Input::ChildExited(code_or_signal),
            ) => {
                let mut effects = not_connected(&waiters);
                if shutdown {
                    effects.push(Effect::ShutdownDone);
                }
                (
                    Phase::Exited {
                        profile_id,
                        code_or_signal,
                    },
                    effects,
                )
            }

            // Disconnect.
            (Phase::Running { profile_id, since }, Input::Disconnect { ticket }) => (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage: Stage::Int,
                    waiters: vec![ticket],
                    shutdown: false,
                },
                vec![Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)],
            ),
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    mut waiters,
                    shutdown,
                    failed,
                },
                Input::Disconnect { ticket },
            ) => {
                waiters.push(ticket);
                (
                    Phase::Starting {
                        profile_id,
                        connector,
                        waiters,
                        shutdown,
                        failed,
                    },
                    vec![],
                )
            }
            (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage,
                    mut waiters,
                    shutdown,
                },
                Input::Disconnect { ticket },
            ) => {
                waiters.push(ticket);
                (
                    Phase::Stopping {
                        profile_id,
                        since,
                        stage,
                        waiters,
                        shutdown,
                    },
                    vec![],
                )
            }
            (p @ (Phase::Idle | Phase::Exited { .. }), Input::Disconnect { ticket }) => {
                (p, vec![refused(ticket, TunnelError::NotConnected)])
            }

            // The child exited.
            (Phase::Running { profile_id, .. }, Input::ChildExited(code_or_signal)) => (
                Phase::Exited {
                    profile_id,
                    code_or_signal,
                },
                vec![],
            ),
            (
                Phase::Stopping {
                    stage,
                    waiters,
                    shutdown,
                    ..
                },
                Input::ChildExited(_),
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
                if shutdown {
                    effects.push(Effect::ShutdownDone);
                }
                (Phase::Idle, effects)
            }

            // Teardown deadlines.
            (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage: Stage::Int,
                    waiters,
                    shutdown,
                },
                Input::Deadline(Stage::Int),
            ) => (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage: Stage::Term,
                    waiters,
                    shutdown,
                },
                vec![Effect::Signal(Stage::Term), Effect::SetTimer(Stage::Term)],
            ),
            (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage: Stage::Term,
                    waiters,
                    shutdown,
                },
                Input::Deadline(Stage::Term),
            ) => (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage: Stage::Kill,
                    waiters,
                    shutdown,
                },
                vec![Effect::Signal(Stage::Kill), Effect::WarnKilled],
            ),

            // Status.
            (p @ Phase::Exited { .. }, Input::Status { ticket }) => {
                let state = state_of(&p);
                (Phase::Idle, vec![reply(ticket, Reply::Status { state })])
            }
            (p, Input::Status { ticket }) => {
                let state = state_of(&p);
                (p, vec![reply(ticket, Reply::Status { state })])
            }

            // Shutdown.
            (p @ (Phase::Idle | Phase::Exited { .. }), Input::Shutdown) => {
                (p, vec![Effect::ShutdownDone])
            }
            (Phase::Running { profile_id, since }, Input::Shutdown) => (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage: Stage::Int,
                    waiters: Vec::new(),
                    shutdown: true,
                },
                vec![Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)],
            ),
            (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    failed,
                    ..
                },
                Input::Shutdown,
            ) => (
                Phase::Starting {
                    profile_id,
                    connector,
                    waiters,
                    shutdown: true,
                    failed,
                },
                vec![],
            ),
            (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage,
                    waiters,
                    ..
                },
                Input::Shutdown,
            ) => (
                Phase::Stopping {
                    profile_id,
                    since,
                    stage,
                    waiters,
                    shutdown: true,
                },
                vec![],
            ),

            // Everything else (stale deadlines, start results or exits in another phase): ignored.
            (p, Input::Deadline(_) | Input::StartFinished(_) | Input::ChildExited(_)) => {
                (p, vec![])
            }
        };
        self.phase = next;
        effects
    }
}

fn state_of(phase: &Phase) -> TunnelState {
    match phase {
        Phase::Idle => TunnelState::Idle {},
        Phase::Starting { profile_id, .. } => TunnelState::Starting {
            profile_id: *profile_id,
        },
        Phase::Running { profile_id, since }
        | Phase::Stopping {
            profile_id, since, ..
        } => TunnelState::Running {
            profile_id: *profile_id,
            since: *since,
        },
        Phase::Exited {
            profile_id,
            code_or_signal,
        } => TunnelState::Exited {
            profile_id: *profile_id,
            code_or_signal: *code_or_signal,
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
mod tests {
    use super::*;
    use crate::ipc::{ExitKind, TunnelState};

    const T1: Ticket = Ticket(1);
    const T2: Ticket = Ticket(2);
    const T3: Ticket = Ticket(3);

    fn id() -> ProfileId {
        ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap()
    }

    fn connect(t: Ticket) -> Input {
        Input::Connect {
            ticket: t,
            profile_id: id(),
        }
    }

    fn started() -> Input {
        Input::StartFinished(StartResult::Started { since: 100 })
    }

    fn r(t: Ticket, reply: Reply) -> Effect {
        Effect::Reply { ticket: t, reply }
    }

    fn no(t: Ticket, e: TunnelError) -> Effect {
        r(t, Reply::Refused { error: e })
    }

    fn status_reply(t: Ticket, state: TunnelState) -> Effect {
        r(t, Reply::Status { state })
    }

    fn connecting(t: Ticket) -> Effect {
        r(t, Reply::Connecting { profile_id: id() })
    }

    fn running() -> TunnelState {
        TunnelState::Running {
            profile_id: id(),
            since: 100,
        }
    }

    fn exited(k: ExitKind) -> TunnelState {
        TunnelState::Exited {
            profile_id: id(),
            code_or_signal: k,
        }
    }

    fn disconnected(t: Ticket, how: Teardown) -> Effect {
        r(t, Reply::Disconnected { how })
    }

    const IDLE: TunnelState = TunnelState::Idle {};
    const INT_ON: [Effect; 2] = [Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)];

    type Case = (&'static str, Vec<(Input, Vec<Effect>)>, TunnelState);

    fn run_from_running() -> Vec<(Input, Vec<Effect>)> {
        vec![
            (connect(T1), vec![Effect::Start]),
            (started(), vec![connecting(T1)]),
        ]
    }

    fn with_prefix(
        mut prefix: Vec<(Input, Vec<Effect>)>,
        rest: Vec<(Input, Vec<Effect>)>,
    ) -> Vec<(Input, Vec<Effect>)> {
        prefix.extend(rest);
        prefix
    }

    /// T10: every row of the transition table.
    #[test]
    #[allow(clippy::too_many_lines, reason = "one flat table")]
    fn machine_table() {
        let id = id();
        let starting = TunnelState::Starting { profile_id: id };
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
                vec![(connect(T1), vec![Effect::Start])],
                starting,
            ),
            (
                "starting status and second connect",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (
                        Input::Status { ticket: T2 },
                        vec![status_reply(T2, starting)],
                    ),
                    (connect(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                ],
                starting,
            ),
            ("started → running", run_from_running(), running()),
            (
                "running connect refused, status",
                with_prefix(
                    run_from_running(),
                    vec![
                        (connect(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                        (
                            Input::Status { ticket: T2 },
                            vec![status_reply(T2, running())],
                        ),
                    ],
                ),
                running(),
            ),
            (
                "unavailable",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (
                        Input::StartFinished(StartResult::Unavailable(UnavailableReason::Pin)),
                        vec![no(
                            T1,
                            TunnelError::OpenconnectUnavailable {
                                reason: UnavailableReason::Pin,
                            },
                        )],
                    ),
                ],
                IDLE,
            ),
            (
                "spawn failed",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (
                        Input::StartFinished(StartResult::SpawnFailed),
                        vec![no(T1, TunnelError::SpawnFailed)],
                    ),
                ],
                IDLE,
            ),
            (
                "stdin failed → kill → exited",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (
                        Input::StartFinished(StartResult::StdinFailed),
                        vec![
                            no(T1, TunnelError::SpawnFailed),
                            Effect::Signal(Stage::Kill),
                        ],
                    ),
                    (
                        Input::Status { ticket: T2 },
                        vec![status_reply(T2, starting)],
                    ),
                    (connect(T2), vec![no(T2, TunnelError::AlreadyConnected)]),
                    (Input::Disconnect { ticket: T3 }, vec![]),
                    (started(), vec![]),
                    (
                        Input::ChildExited(ExitKind::Code(7)),
                        vec![no(T3, TunnelError::NotConnected)],
                    ),
                ],
                exited(ExitKind::Code(7)),
            ),
            (
                "disconnect clean",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::Disconnect { ticket: T2 }, INT_ON.to_vec()),
                        (
                            Input::Status { ticket: T3 },
                            vec![status_reply(T3, running())],
                        ),
                        (connect(T3), vec![no(T3, TunnelError::AlreadyConnected)]),
                        (
                            Input::ChildExited(ExitKind::Signal(2)),
                            vec![Effect::CancelTimer, disconnected(T2, Teardown::Clean)],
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
                        (Input::Disconnect { ticket: T2 }, INT_ON.to_vec()),
                        (Input::Disconnect { ticket: T3 }, vec![]),
                        (
                            Input::ChildExited(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                disconnected(T3, Teardown::Clean),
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
                        (Input::Disconnect { ticket: T2 }, INT_ON.to_vec()),
                        (Input::Deadline(Stage::Term), vec![]),
                        (
                            Input::Deadline(Stage::Int),
                            vec![Effect::Signal(Stage::Term), Effect::SetTimer(Stage::Term)],
                        ),
                        (Input::Deadline(Stage::Int), vec![]),
                        (
                            Input::ChildExited(ExitKind::Code(0)),
                            vec![Effect::CancelTimer, disconnected(T2, Teardown::Terminated)],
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
                        (Input::Disconnect { ticket: T2 }, INT_ON.to_vec()),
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
                        (
                            Input::Status { ticket: T3 },
                            vec![status_reply(T3, running())],
                        ),
                        (
                            Input::ChildExited(ExitKind::Signal(9)),
                            vec![Effect::CancelTimer, disconnected(T2, Teardown::Killed)],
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
                        (Input::ChildExited(ExitKind::Code(2)), vec![]),
                        (Input::Deadline(Stage::Int), vec![]),
                        (
                            Input::Disconnect { ticket: T2 },
                            vec![no(T2, TunnelError::NotConnected)],
                        ),
                        (
                            Input::Status { ticket: T2 },
                            vec![status_reply(T2, exited(ExitKind::Code(2)))],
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
                        (Input::ChildExited(ExitKind::Signal(11)), vec![]),
                        (connect(T2), vec![Effect::Start]),
                    ],
                ),
                starting,
            ),
            (
                "exited shutdown",
                with_prefix(
                    run_from_running(),
                    vec![
                        (Input::ChildExited(ExitKind::Other), vec![]),
                        (Input::Shutdown, vec![Effect::ShutdownDone]),
                    ],
                ),
                exited(ExitKind::Other),
            ),
            (
                "disconnect while starting, then started",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (Input::Disconnect { ticket: T2 }, vec![]),
                    (
                        started(),
                        vec![
                            connecting(T1),
                            Effect::Signal(Stage::Int),
                            Effect::SetTimer(Stage::Int),
                        ],
                    ),
                    (
                        Input::ChildExited(ExitKind::Code(0)),
                        vec![Effect::CancelTimer, disconnected(T2, Teardown::Clean)],
                    ),
                ],
                IDLE,
            ),
            (
                "disconnect while starting, then unavailable",
                vec![
                    (connect(T1), vec![Effect::Start]),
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
                        (Input::Shutdown, INT_ON.to_vec()),
                        (Input::Disconnect { ticket: T2 }, vec![]),
                        (Input::Shutdown, vec![]),
                        (
                            Input::ChildExited(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                Effect::ShutdownDone,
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
                        (Input::Disconnect { ticket: T2 }, INT_ON.to_vec()),
                        (Input::Shutdown, vec![]),
                        (
                            Input::ChildExited(ExitKind::Code(0)),
                            vec![
                                Effect::CancelTimer,
                                disconnected(T2, Teardown::Clean),
                                Effect::ShutdownDone,
                            ],
                        ),
                    ],
                ),
                IDLE,
            ),
            (
                "shutdown while starting, then started",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (Input::Shutdown, vec![]),
                    (
                        started(),
                        vec![
                            connecting(T1),
                            Effect::Signal(Stage::Int),
                            Effect::SetTimer(Stage::Int),
                        ],
                    ),
                    (
                        Input::ChildExited(ExitKind::Code(0)),
                        vec![Effect::CancelTimer, Effect::ShutdownDone],
                    ),
                ],
                IDLE,
            ),
            (
                "shutdown while starting, then spawn failed",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (Input::Shutdown, vec![]),
                    (
                        Input::StartFinished(StartResult::SpawnFailed),
                        vec![no(T1, TunnelError::SpawnFailed), Effect::ShutdownDone],
                    ),
                ],
                IDLE,
            ),
            (
                "shutdown while starting, then stdin failed",
                vec![
                    (connect(T1), vec![Effect::Start]),
                    (Input::Shutdown, vec![]),
                    (
                        Input::StartFinished(StartResult::StdinFailed),
                        vec![
                            no(T1, TunnelError::SpawnFailed),
                            Effect::Signal(Stage::Kill),
                        ],
                    ),
                    (
                        Input::ChildExited(ExitKind::Signal(9)),
                        vec![Effect::ShutdownDone],
                    ),
                ],
                exited(ExitKind::Signal(9)),
            ),
            (
                "stray inputs in idle and running",
                with_prefix(
                    vec![
                        (started(), vec![]),
                        (Input::ChildExited(ExitKind::Code(1)), vec![]),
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
                running(),
            ),
        ];
        for (name, steps, want) in cases {
            let mut m = Machine::new();
            for (i, (input, effects)) in steps.into_iter().enumerate() {
                assert_eq!(m.handle(input), effects, "{name}, step {i}");
            }
            assert_eq!(m.status(), want, "{name}: final state");
        }
    }

    fn every_input() -> Vec<Input> {
        let mut v = vec![
            connect(T1),
            Input::Disconnect { ticket: T1 },
            Input::Status { ticket: T1 },
            Input::Shutdown,
            Input::ChildExited(ExitKind::Code(0)),
            Input::ChildExited(ExitKind::Signal(9)),
            Input::ChildExited(ExitKind::Other),
        ];
        for s in [Stage::Int, Stage::Term, Stage::Kill] {
            v.push(Input::Deadline(s));
        }
        for r in [
            StartResult::Started { since: 1 },
            StartResult::Unavailable(UnavailableReason::Pin),
            StartResult::SpawnFailed,
            StartResult::StdinFailed,
        ] {
            v.push(Input::StartFinished(r));
        }
        v
    }

    /// T11: `Idle` and `Exited` never emit a signal, whatever comes in.
    #[test]
    fn idle_and_exited_never_signal() {
        for input in every_input() {
            let mut idle = Machine::new();
            let mut ex = Machine::new();
            ex.handle(connect(T1));
            ex.handle(started());
            ex.handle(Input::ChildExited(ExitKind::Code(2)));
            for m in [&mut idle, &mut ex] {
                let effects = m.handle(input);
                assert!(
                    !effects.iter().any(|e| matches!(e, Effect::Signal(_))),
                    "{input:?}: {effects:?}"
                );
            }
        }
    }

    /// T12.
    #[test]
    fn teardown_waits_are_10_and_5_seconds() {
        assert_eq!(SIGINT_WAIT, Duration::from_secs(10));
        assert_eq!(SIGTERM_WAIT, Duration::from_secs(5));
    }
}
