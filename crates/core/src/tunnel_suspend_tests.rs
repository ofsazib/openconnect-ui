//! Task 014: `Suspend` and `Kick` on the Helper's Tunnel machine (`014-log-plan.md`, Test Table
//! AC1, AC8, AC9, §8, §8b G1).

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::{ExitKind, SuspendHow, TunnelState};

const T1: Ticket = Ticket(1);
const T2: Ticket = Ticket(2);
const T3: Ticket = Ticket(3);
const AT: u64 = 1_700_000_042;

fn id() -> ProfileId {
    ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap()
}

fn no(t: Ticket, e: TunnelError) -> Effect {
    Effect::Reply {
        ticket: t,
        reply: Reply::Refused { error: e },
    }
}

fn suspended_reply(t: Ticket, how: SuspendHow) -> Effect {
    Effect::Reply {
        ticket: t,
        reply: Reply::Suspended { how },
    }
}

fn suspended_state() -> TunnelState {
    TunnelState::Suspended {
        profile_id: id(),
        at: AT,
    }
}

fn gone() -> Input {
    Input::ChildExited {
        kind: ExitKind::Code(0),
        at: AT,
    }
}

fn up(m: &mut Machine) {
    m.handle(Input::Connect {
        ticket: T1,
        profile_id: id(),
        auth: crate::openconnect::AuthInput::Password,
    });
    m.handle(Input::StartFinished(StartResult::Started));
}

fn linked(m: &mut Machine) {
    up(m);
    m.handle(Input::Signal {
        signal: crate::openconnect::Signal::Connected {
            ip: "10.0.0.7".parse().unwrap(),
        },
        at: 5,
    });
}

/// Each phase the state matrix starts from (closed list of the module docs' phases).
#[derive(Debug, Clone, Copy)]
enum From {
    Idle,
    Starting,
    RunningNoLink,
    RunningLink,
    StoppingDisconnect,
    StoppingSuspend,
    StoppingShutdown,
    Exited,
    Suspended,
    /// A fingerprint probe holds the slot (task 013, merge with 014).
    Probing,
}

const ALL: [From; 10] = [
    From::Idle,
    From::Starting,
    From::RunningNoLink,
    From::RunningLink,
    From::StoppingDisconnect,
    From::StoppingSuspend,
    From::StoppingShutdown,
    From::Exited,
    From::Suspended,
    From::Probing,
];

fn machine(from: From) -> Machine {
    let mut m = Machine::new();
    match from {
        From::Idle => {}
        From::Starting => {
            m.handle(Input::Connect {
                ticket: T1,
                profile_id: id(),
                auth: crate::openconnect::AuthInput::Password,
            });
        }
        From::RunningNoLink => up(&mut m),
        From::RunningLink => linked(&mut m),
        From::StoppingDisconnect => {
            linked(&mut m);
            m.handle(Input::Disconnect { ticket: T2 });
        }
        From::StoppingSuspend => {
            linked(&mut m);
            m.handle(Input::Suspend { ticket: T2 });
        }
        From::StoppingShutdown => {
            linked(&mut m);
            m.handle(Input::Shutdown);
        }
        From::Exited => {
            linked(&mut m);
            m.handle(gone());
        }
        From::Suspended => {
            linked(&mut m);
            m.handle(Input::Suspend { ticket: T2 });
            m.handle(gone());
        }
        From::Probing => {
            m.handle(Input::Probe { ticket: T1 });
        }
    }
    m
}

/// AC8 / §8b G1b: `Suspend` and `Kick` in every phase. The allowed pairs signal; every other
/// pair is refused `NotConnected` and changes nothing.
#[test]
fn suspend_and_kick_state_matrix() {
    let now = Instant::now();
    for from in ALL {
        let mut m = machine(from);
        let before = m.status();
        let effects = m.handle(Input::Suspend { ticket: T3 });
        let want: Vec<Effect> = match from {
            From::RunningNoLink | From::RunningLink => vec![
                Effect::Signal(Stage::Hup),
                Effect::SetTimer(Stage::Hup),
                Effect::Publish(TunnelState::Disconnecting {}),
            ],
            // Parked until the start ends; joined while a suspend runs.
            From::Starting | From::StoppingSuspend => vec![],
            From::Idle
            | From::StoppingDisconnect
            | From::StoppingShutdown
            | From::Exited
            | From::Suspended
            | From::Probing => vec![no(T3, TunnelError::NotConnected)],
        };
        assert_eq!(effects, want, "Suspend from {from:?}");
        if want.len() == 1 {
            assert_eq!(
                m.status(),
                before,
                "Suspend from {from:?} changed the state"
            );
        }

        let mut m = machine(from);
        let before = m.status();
        let effects = m.handle(Input::Kick { ticket: T3, now });
        let want = match from {
            From::RunningLink => vec![Effect::Kick { ticket: T3 }],
            _ => vec![no(T3, TunnelError::NotConnected)],
        };
        assert_eq!(effects, want, "Kick from {from:?}");
        assert_eq!(m.status(), before, "Kick from {from:?} changed the state");
    }
}

/// AC1: SIGHUP, the child exits within the wait → `Hangup`, state `Suspended`.
#[test]
fn suspend_with_hup_exit_is_hangup() {
    let mut m = machine(From::RunningLink);
    m.handle(Input::Suspend { ticket: T2 });
    assert_eq!(
        m.handle(gone()),
        vec![
            Effect::CancelTimer,
            suspended_reply(T2, SuspendHow::Hangup),
            Effect::Publish(suspended_state()),
        ]
    );
    assert_eq!(m.status(), suspended_state());
}

/// AC1 timer values: SIGHUP → `SIGHUP_WAIT` → SIGTERM → `SIGTERM_WAIT` → SIGKILL, and the
/// answer by stage.
#[test]
fn suspend_timeline_uses_hup_then_term_then_kill() {
    assert_eq!(SIGHUP_WAIT, Duration::from_secs(5));
    assert_eq!(KICK_INTERVAL, Duration::from_secs(2));
    let mut m = machine(From::RunningLink);
    m.handle(Input::Suspend { ticket: T2 });
    assert_eq!(
        m.handle(Input::Deadline(Stage::Hup)),
        vec![Effect::Signal(Stage::Term), Effect::SetTimer(Stage::Term)]
    );
    let mut term = m.clone();
    assert_eq!(
        term.handle(gone())[1],
        suspended_reply(T2, SuspendHow::Terminated)
    );
    assert_eq!(term.status(), suspended_state());
    assert_eq!(
        m.handle(Input::Deadline(Stage::Term)),
        vec![Effect::Signal(Stage::Kill), Effect::WarnKilled]
    );
    assert_eq!(m.handle(gone())[1], suspended_reply(T2, SuspendHow::Killed));
    assert_eq!(m.status(), suspended_state());
}

/// A second `Suspend` joins the first; both are answered.
#[test]
fn suspend_joins_a_suspend_in_progress() {
    let mut m = machine(From::StoppingSuspend);
    assert_eq!(m.handle(Input::Suspend { ticket: T3 }), vec![]);
    let effects = m.handle(gone());
    assert!(effects.contains(&suspended_reply(T2, SuspendHow::Hangup)));
    assert!(effects.contains(&suspended_reply(T3, SuspendHow::Hangup)));
}

/// §8 sleep during Connecting: parked in `Starting`, SIGHUP once the child runs; a failed start
/// refuses it.
#[test]
fn suspend_while_starting_hangs_up_after_start() {
    let mut m = machine(From::Starting);
    m.handle(Input::Suspend { ticket: T2 });
    assert_eq!(
        m.handle(Input::StartFinished(StartResult::Started)),
        vec![
            Effect::Reply {
                ticket: T1,
                reply: Reply::Connecting { profile_id: id() },
            },
            Effect::Signal(Stage::Hup),
            Effect::SetTimer(Stage::Hup),
            Effect::Publish(TunnelState::Disconnecting {}),
        ]
    );
    let mut failed = machine(From::Starting);
    failed.handle(Input::Suspend { ticket: T2 });
    let effects = failed.handle(Input::StartFinished(StartResult::SpawnFailed));
    assert!(effects.contains(&no(T2, TunnelError::NotConnected)));
    assert_eq!(failed.status(), TunnelState::Idle {});
    // A Disconnect parked too: the Disconnect wins, the suspender is refused.
    let mut both = machine(From::Starting);
    both.handle(Input::Suspend { ticket: T2 });
    both.handle(Input::Disconnect { ticket: T3 });
    let effects = both.handle(Input::StartFinished(StartResult::Started));
    assert!(effects.contains(&no(T2, TunnelError::NotConnected)));
    assert!(effects.contains(&Effect::Signal(Stage::Int)));
}

/// §8 user Disconnect during sleep handling: joining at SIGHUP sends SIGINT and refuses the
/// suspender; the teardown ends `Idle`.
#[test]
fn disconnect_joining_a_suspend_wins() {
    let mut m = machine(From::StoppingSuspend);
    assert_eq!(
        m.handle(Input::Disconnect { ticket: T3 }),
        vec![
            no(T2, TunnelError::NotConnected),
            Effect::Signal(Stage::Int),
            Effect::SetTimer(Stage::Int),
        ]
    );
    assert_eq!(
        m.handle(gone()),
        vec![
            Effect::CancelTimer,
            Effect::Reply {
                ticket: T3,
                reply: Reply::Disconnected {
                    how: Teardown::Clean
                },
            },
            Effect::Publish(TunnelState::Idle {}),
        ]
    );
    // At SIGTERM the Disconnect joins without a new signal.
    let mut late = machine(From::StoppingSuspend);
    late.handle(Input::Deadline(Stage::Hup));
    assert_eq!(
        late.handle(Input::Disconnect { ticket: T3 }),
        vec![no(T2, TunnelError::NotConnected)]
    );
    late.handle(gone());
    assert_eq!(late.status(), TunnelState::Idle {});
}

/// D5: `Disconnect` while `Suspended` → `Idle`, `Disconnected { Clean }`, no signal.
#[test]
fn disconnect_while_suspended_goes_idle() {
    let mut m = machine(From::Suspended);
    assert_eq!(
        m.handle(Input::Disconnect { ticket: T3 }),
        vec![
            Effect::Reply {
                ticket: T3,
                reply: Reply::Disconnected {
                    how: Teardown::Clean
                },
            },
            Effect::Publish(TunnelState::Idle {}),
        ]
    );
}

/// `Suspended` is kept by `Status`, left by `Connect`, ignores openconnect signals, and a
/// shutdown finishes at once.
#[test]
fn suspended_rows() {
    let mut m = machine(From::Suspended);
    for _ in 0..2 {
        assert_eq!(
            m.handle(Input::Status { ticket: T3 }),
            vec![Effect::Reply {
                ticket: T3,
                reply: Reply::Status {
                    state: suspended_state(),
                    kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
                },
            }]
        );
    }
    let ignored = m.ignored_signals();
    m.handle(Input::Signal {
        signal: crate::openconnect::Signal::AuthFailed,
        at: 1,
    });
    assert_eq!(m.ignored_signals(), ignored + 1);
    assert_eq!(m.handle(Input::Shutdown), vec![Effect::ShutdownDone]);
    assert_eq!(
        m.handle(Input::Connect {
            ticket: T3,
            profile_id: id(),
            auth: crate::openconnect::AuthInput::Password,
        }),
        vec![
            Effect::Start,
            Effect::Publish(TunnelState::Connecting { profile_id: id() })
        ]
    );
}

/// Sibling: a Helper shutdown during a suspend still answers the suspender and finishes.
#[test]
fn shutdown_during_suspend_finishes() {
    let mut m = machine(From::StoppingSuspend);
    assert_eq!(m.handle(Input::Shutdown), vec![]);
    let effects = m.handle(gone());
    assert!(effects.contains(&suspended_reply(T2, SuspendHow::Hangup)));
    assert!(effects.contains(&Effect::ShutdownDone));
}

/// §8b G1d: one `Kick` per `KICK_INTERVAL`: at 0 → `Kick`; 1.999 s → `Busy`; 2.000 s → `Kick`.
#[test]
fn kick_rate_limit_boundaries() {
    let t0 = Instant::now();
    let mut m = machine(From::RunningLink);
    let kick = |m: &mut Machine, d: Duration| {
        m.handle(Input::Kick {
            ticket: T3,
            now: t0 + d,
        })
    };
    assert_eq!(
        kick(&mut m, Duration::ZERO),
        vec![Effect::Kick { ticket: T3 }]
    );
    assert_eq!(
        kick(&mut m, Duration::from_millis(1999)),
        vec![no(T3, TunnelError::Busy)]
    );
    assert_eq!(
        kick(&mut m, Duration::from_millis(2000)),
        vec![Effect::Kick { ticket: T3 }]
    );
    // 100 Kicks within a second after that: all `Busy`.
    let busy = (0..100)
        .filter(|i| {
            kick(&mut m, Duration::from_millis(2001 + i * 10)) == vec![no(T3, TunnelError::Busy)]
        })
        .count();
    assert_eq!(busy, 100);
}

/// Task 013 × 014 (merge with 014): the fingerprint probe in every phase of the matrix. A probe
/// starts only from `Idle`, `Exited` or `Suspended` (a parked session is left as by a `Connect`,
/// and the wire state becomes `Idle`); every phase with a child refuses it `AlreadyConnected`;
/// `Probing` refuses it `Busy`. While probing, `Suspend`, `Kick` and `Disconnect` are refused
/// `NotConnected` and `Connect` `Busy`, each changing nothing; the probe's end gives `Idle`.
#[test]
fn probe_and_suspend_share_the_slot() {
    for from in ALL {
        let mut m = machine(from);
        let before = m.status();
        let effects = m.handle(Input::Probe { ticket: T3 });
        let want: Vec<Effect> = match from {
            From::Idle => vec![Effect::StartProbe],
            From::Exited | From::Suspended => {
                vec![Effect::StartProbe, Effect::Publish(TunnelState::Idle {})]
            }
            From::Probing => vec![no(T3, TunnelError::Busy)],
            From::Starting
            | From::RunningNoLink
            | From::RunningLink
            | From::StoppingDisconnect
            | From::StoppingSuspend
            | From::StoppingShutdown => vec![no(T3, TunnelError::AlreadyConnected)],
        };
        assert_eq!(effects, want, "Probe from {from:?}");
        if want.len() == 1 {
            assert_eq!(m.status(), before, "Probe from {from:?} changed the state");
        }
    }
    let now = Instant::now();
    let mut m = machine(From::Suspended);
    m.handle(Input::Probe { ticket: T3 });
    for (input, want) in [
        (Input::Suspend { ticket: T2 }, TunnelError::NotConnected),
        (Input::Kick { ticket: T2, now }, TunnelError::NotConnected),
        (Input::Disconnect { ticket: T2 }, TunnelError::NotConnected),
        (
            Input::Connect {
                ticket: T2,
                profile_id: id(),
                auth: crate::openconnect::AuthInput::Password,
            },
            TunnelError::Busy,
        ),
    ] {
        assert_eq!(m.handle(input.clone()), vec![no(T2, want)], "{input:?}");
        assert_eq!(m.status(), TunnelState::Idle {}, "{input:?}");
    }
    assert_eq!(
        m.handle(Input::ProbeFinished(ProbeEnd::Failed(
            crate::ipc::ProbeFailure::Network
        ))),
        vec![Effect::Reply {
            ticket: T3,
            reply: Reply::ProbeFailed {
                reason: crate::ipc::ProbeFailure::Network
            },
        }]
    );
    assert_eq!(m.status(), TunnelState::Idle {});
}
