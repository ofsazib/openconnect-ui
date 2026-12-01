//! Task 010 core tests: T1–T11, T27 (`010-log-plan.md`).

use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;
use crate::ipc::{ExitKind, ExitReason, TunnelState};
use crate::profile::{Fingerprint, ProfileId};

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const Q: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
/// The wall time of every drop.
const W: u64 = 1_800_000_000;

fn p() -> ProfileId {
    ProfileId::parse(P).unwrap()
}

fn q() -> ProfileId {
    ProfileId::parse(Q).unwrap()
}

fn pin() -> Fingerprint {
    Fingerprint::try_from(PIN).unwrap()
}

/// A source that always gives the same factor.
struct Fixed(Factor);

impl RandomSource for Fixed {
    fn factor(&mut self) -> Factor {
        self.0
    }
}

fn one() -> Fixed {
    Fixed(Factor::new(1000).unwrap())
}

fn net() -> ExitReason {
    ExitReason::Exited {
        code_or_signal: ExitKind::Code(1),
    }
}

fn exited(id: ProfileId, reason: ExitReason, at: u64, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id,
        reason,
        at,
        was_connected,
    }
}

fn connected(id: ProfileId) -> TunnelState {
    TunnelState::Connected {
        profile_id: id,
        ip: "10.0.0.1".parse().unwrap(),
        since: 1,
    }
}

/// A policy under test with its clock.
struct Run {
    policy: Policy,
    rng: Fixed,
    t0: Instant,
    now: Instant,
    wall: u64,
}

impl Run {
    fn new() -> Self {
        Self::with(one())
    }

    fn with(rng: Fixed) -> Self {
        let t0 = Instant::now();
        Self {
            policy: Policy::new(None),
            rng,
            t0,
            now: t0,
            wall: W,
        }
    }

    fn feed(&mut self, input: Input<'_>) -> Vec<Effect> {
        self.policy.step(input, self.now, self.wall, &mut self.rng)
    }

    fn state(&mut self, s: &TunnelState) -> Vec<Effect> {
        self.feed(Input::State {
            state: s,
            known: true,
            first: false,
        })
    }

    fn advance(&mut self, d: Duration) {
        self.now += d;
        self.wall += d.as_secs();
    }

    fn tick(&mut self) -> Vec<Effect> {
        self.feed(Input::Tick)
    }

    /// `Connected{p}` then a network `Exited{p}` at the current wall time.
    fn drop_net(&mut self) -> Vec<Effect> {
        self.state(&connected(p()));
        let at = self.wall;
        self.state(&exited(p(), net(), at, true))
    }

    /// Advances to the `Waiting` deadline and ticks; returns the attempt's id.
    fn fire(&mut self) -> AttemptId {
        let State::Waiting { until, .. } = *self.policy.state() else {
            panic!("not waiting: {:?}", self.policy.state())
        };
        let d = until.saturating_duration_since(self.now);
        self.advance(d);
        match self.tick().as_slice() {
            [Effect::Attempt { id, .. }] => *id,
            other => panic!("no attempt: {other:?} in {:?}", self.policy.state()),
        }
    }

    fn current(&self) -> AttemptId {
        match self.policy.state() {
            State::Attempting { id, .. } => *id,
            other => panic!("not attempting: {other:?}"),
        }
    }

    fn fail_current(&mut self) -> Vec<Effect> {
        let id = self.current();
        self.feed(Input::Outcome {
            id,
            outcome: AttemptOutcome::Failed(FailKind::Unreachable),
        })
    }

    fn waiting(&self) -> (u32, Duration) {
        match self.policy.state() {
            State::Waiting { attempt, until, .. } => (*attempt, *until - self.now),
            other => panic!("not waiting: {other:?}"),
        }
    }
}

fn delays_with(permille: u16) -> (Vec<Duration>, State) {
    let mut r = Run::with(Fixed(Factor::new(permille).unwrap()));
    assert_eq!(r.drop_net(), vec![]);
    let mut delays = Vec::new();
    for attempt in 1..=8 {
        let (n, d) = r.waiting();
        assert_eq!(n, attempt);
        delays.push(d);
        r.fire();
        r.fail_current();
    }
    (delays, r.policy.state().clone())
}

fn secs(list: &[u64], permille: u64) -> Vec<Duration> {
    list.iter()
        .map(|s| Duration::from_millis(s * permille))
        .collect()
}

/// T1 (AC1, §13-1): with factor 1.0 the waits are exactly 2, 4, 8, 16, 32, 60, 60, 60 s; the
/// timer fires at `until` and not 1 ms before; the 8th failure gives up with no `Attempt`.
#[test]
fn delays_with_fixed_factor_then_eighth_failure_gives_up() {
    let (delays, end) = delays_with(1000);
    assert_eq!(delays, secs(&[2, 4, 8, 16, 32, 60, 60, 60], 1000));
    assert_eq!(
        end,
        State::GaveUp {
            reason: GiveUpReason::TooManyFailures,
            attempts: 8
        }
    );

    let mut r = Run::new();
    r.drop_net();
    assert_eq!(r.policy.deadline(), Some(r.t0 + Duration::from_secs(2)));
    r.now = r.t0 + Duration::from_millis(1999);
    assert_eq!(r.tick(), vec![]);
    assert!(matches!(r.policy.state(), State::Waiting { .. }));
    r.now = r.t0 + Duration::from_secs(2);
    assert_eq!(
        r.tick(),
        vec![Effect::Attempt {
            id: r.current(),
            attempt: 1,
            profile_id: p(),
            auth: Auth::CookieFirst
        }]
    );
    // After giving up, time brings nothing.
    let mut r = Run::new();
    r.drop_net();
    for _ in 0..8 {
        r.fire();
        assert_eq!(r.fail_current(), vec![]);
    }
    for _ in 0..20 {
        r.advance(Duration::from_secs(3600));
        assert_eq!(r.tick(), vec![]);
    }
    assert_eq!(r.policy.deadline(), None);
}

/// T2 (§13-2, §8 jitter): the factor's bounds and the delays at the bounds.
#[test]
fn factor_bounds_and_delays_at_bounds() {
    assert_eq!(Factor::new(799), None);
    assert_eq!(Factor::new(1201), None);
    assert_eq!(Factor::new(800).map(Factor::permille), Some(800));
    assert_eq!(Factor::new(1200).map(Factor::permille), Some(1200));
    assert_eq!(Factor::from_random(0).permille(), 800);
    assert_eq!(Factor::from_random(u32::MAX).permille(), 1200);
    assert_eq!(Factor::from_random(1 << 31).permille(), 1000);
    let list = [2, 4, 8, 16, 32, 60, 60, 60];
    assert_eq!(delays_with(800).0, secs(&list, 800));
    assert_eq!(delays_with(1200).0, secs(&list, 1200));
    assert_eq!(delays_with(800).0[0], Duration::from_millis(1600));
    assert_eq!(delays_with(1200).0[7], Duration::from_secs(72));
}

proptest! {
    /// T2: every random value maps into [0.8, 1.2].
    #[test]
    fn factor_from_random_in_bounds(r in any::<u32>()) {
        let f = Factor::from_random(r).permille();
        prop_assert!((800..=1200).contains(&f));
        prop_assert_eq!(Factor::new(f), Some(Factor::from_random(r)));
    }
}

/// T3 (AC2, §13-3): attempt 1 is cookie first; `CookieRejected` retries with the password in
/// the same step, same number, no failure counted; then a failure waits the attempt-2 delay;
/// `CookieRejected` on a password attempt counts.
#[test]
fn cookie_rejected_retries_password_now_without_counting() {
    let mut r = Run::new();
    r.drop_net();
    let first = r.fire();
    assert!(matches!(
        r.policy.state(),
        State::Attempting {
            auth: Auth::CookieFirst,
            attempt: 1,
            ..
        }
    ));
    r.feed(Input::Outcome {
        id: first,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&TunnelState::Connecting { profile_id: p() });
    let at = r.wall;
    let effects = r.state(&exited(p(), ExitReason::CookieRejected, at, false));
    let second = r.current();
    assert_ne!(second, first);
    assert_eq!(
        effects,
        vec![Effect::Attempt {
            id: second,
            attempt: 1,
            profile_id: p(),
            auth: Auth::Password
        }]
    );
    assert_eq!(r.policy.failures, 0);
    r.state(&TunnelState::Connecting { profile_id: p() });
    r.state(&exited(p(), net(), at + 1, false));
    assert_eq!(r.waiting(), (2, Duration::from_secs(4)));
    assert_eq!(r.policy.failures, 1);

    // A rejection on the password attempt counts as a failure.
    let mut r = Run::new();
    r.state(&connected(p()));
    let at = r.wall;
    let effects = r.state(&exited(p(), ExitReason::CookieRejected, at, true));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Attempt {
            auth: Auth::Password,
            attempt: 1,
            ..
        }]
    ));
    r.state(&TunnelState::Connecting { profile_id: p() });
    r.state(&exited(p(), ExitReason::CookieRejected, at + 1, false));
    assert_eq!(r.waiting(), (2, Duration::from_secs(4)));
}

/// T4 (AC4, §13-4): each give-at-once reason ends in `GaveUp` with it, no `Attempt`, now and
/// later.
#[test]
fn give_at_once_reasons_end_without_connect() {
    let reasons = [
        (ExitReason::AuthFailed, GiveUpReason::AuthFailed),
        (
            ExitReason::CertUntrusted { pin: pin() },
            GiveUpReason::CertUntrusted,
        ),
        (
            ExitReason::CertMismatch { pin: pin() },
            GiveUpReason::CertMismatch,
        ),
    ];
    let after_quiet = |r: &mut Run| {
        for _ in 0..20 {
            r.advance(Duration::from_secs(3600));
            assert_eq!(r.tick(), vec![]);
        }
    };
    for (reason, want) in &reasons {
        // As the drop's own reason.
        let mut r = Run::new();
        r.state(&connected(p()));
        let at = r.wall;
        assert_eq!(r.state(&exited(p(), reason.clone(), at, true)), vec![]);
        assert_eq!(
            *r.policy.state(),
            State::GaveUp {
                reason: *want,
                attempts: 0
            }
        );
        after_quiet(&mut r);
        // On attempt 3.
        let mut r = Run::new();
        r.drop_net();
        for _ in 0..2 {
            r.fire();
            r.fail_current();
        }
        r.fire();
        r.state(&TunnelState::Connecting { profile_id: p() });
        let at = r.wall;
        assert_eq!(r.state(&exited(p(), reason.clone(), at, false)), vec![]);
        assert_eq!(
            *r.policy.state(),
            State::GaveUp {
                reason: *want,
                attempts: 3
            }
        );
        after_quiet(&mut r);
    }
    for (outcome, want) in [
        (AttemptOutcome::NoPassword, GiveUpReason::NoPassword),
        (AttemptOutcome::NoFingerprint, GiveUpReason::NoFingerprint),
        (AttemptOutcome::KeychainLocked, GiveUpReason::KeychainLocked),
        (AttemptOutcome::KeychainDenied, GiveUpReason::KeychainDenied),
    ] {
        let mut r = Run::new();
        r.drop_net();
        let id = r.fire();
        assert_eq!(r.feed(Input::Outcome { id, outcome }), vec![]);
        assert_eq!(
            *r.policy.state(),
            State::GaveUp {
                reason: want,
                attempts: 1
            }
        );
        after_quiet(&mut r);
    }
}

/// T5 (AC3, §13-5, §8 budget, R6): the budget ends a wait without the last attempt; boundary
/// 599 / 600; a failure after the budget gives up; wall set back keeps the monotonic wait;
/// age saturates.
#[test]
fn budget_ends_wait_without_last_attempt() {
    // Long attempts: each failure reported 100 s after its attempt started.
    let mut r = Run::new();
    r.drop_net();
    let hint = r.t0 + Duration::from_secs(600);
    assert_eq!(r.policy.deadline(), Some(r.t0 + Duration::from_secs(2)));
    for _ in 0..4 {
        r.fire();
        r.advance(Duration::from_secs(100));
        r.fail_current();
    }
    // 4 failures, drop at W; now W + 2+100+4+100+8+100+16+100 = W + 430; waiting 32 s.
    assert_eq!(r.waiting().0, 5);
    r.fire();
    r.advance(Duration::from_secs(130));
    r.fail_current();
    // Now W + 592 and waiting 60 s (until W + 652): the deadline is the budget hint.
    assert_eq!(r.wall, W + 592);
    assert_eq!(r.policy.deadline(), Some(hint));
    r.advance(Duration::from_secs(7));
    assert_eq!(r.wall, W + 599);
    assert_eq!(r.tick(), vec![]);
    assert!(matches!(
        r.policy.state(),
        State::Waiting { attempt: 6, .. }
    ));
    r.advance(Duration::from_secs(1));
    assert_eq!(r.tick(), vec![]);
    assert_eq!(
        *r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::BudgetExceeded,
            attempts: 5
        }
    );

    // A failure reported at W + 600 gives up instead of waiting.
    let mut r = Run::new();
    r.drop_net();
    r.fire();
    r.advance(Duration::from_secs(590));
    r.fail_current();
    assert!(matches!(r.policy.state(), State::Waiting { .. }));
    r.fire();
    r.wall = W + 600;
    r.fail_current();
    assert_eq!(
        *r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::BudgetExceeded,
            attempts: 2
        }
    );

    // Wall set back 1 h at the hint: stays waiting, re-arms the hint, attempts at `until`.
    let mut r = Run::new();
    r.drop_net();
    r.fire();
    r.advance(Duration::from_secs(597));
    r.fail_current();
    let (_, left) = r.waiting();
    let until = r.now + left;
    r.now = r.t0 + Duration::from_secs(600);
    r.wall = W - 3000;
    assert_eq!(r.tick(), vec![]);
    assert!(matches!(r.policy.state(), State::Waiting { .. }));
    assert_eq!(r.policy.deadline(), Some(until));
    r.now = until;
    assert!(matches!(r.tick().as_slice(), [Effect::Attempt { .. }]));

    // Wall set back below `dropped_at`: age 0, no underflow.
    let mut r = Run::new();
    r.drop_net();
    r.wall = W - 10;
    r.now += Duration::from_secs(1);
    assert_eq!(r.tick(), vec![]);
    assert!(matches!(r.policy.state(), State::Waiting { .. }));

    // A drop whose `at` is 30 s in the future counts from `wall`.
    let mut r = Run::new();
    r.state(&connected(p()));
    r.state(&exited(p(), net(), W + 30, true));
    assert_eq!(r.policy.dropped_at, W);
    assert_eq!(r.policy.deadline(), Some(r.t0 + Duration::from_secs(2)));
    r.wall = W + 600;
    r.now += Duration::from_secs(1);
    r.tick();
    assert!(matches!(
        r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::BudgetExceeded,
            ..
        }
    ));
}

/// T6 (§8 clock jumps, §4c sleep): wall +1 h while waiting ends the budget at the next tick;
/// wall −1 h changes no attempt time.
#[test]
fn delays_use_monotonic_time_budget_uses_wall() {
    let mut r = Run::new();
    r.drop_net();
    r.now += Duration::from_secs(1);
    r.wall += 3600;
    assert_eq!(r.tick(), vec![]);
    assert!(matches!(
        r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::BudgetExceeded,
            attempts: 0
        }
    ));
    let mut r = Run::new();
    r.drop_net();
    r.wall -= 3600;
    r.now = r.t0 + Duration::from_millis(1999);
    assert_eq!(r.tick(), vec![]);
    r.now = r.t0 + Duration::from_secs(2);
    assert!(matches!(r.tick().as_slice(), [Effect::Attempt { .. }]));
}

/// T7 (AC5, §13-6): `Connected` of any Profile in `Waiting` and `Attempting` → `Idle`; the next
/// drop starts over at 2 s.
#[test]
fn connected_resets_to_idle() {
    for who in [p(), q()] {
        let mut r = Run::new();
        r.drop_net();
        r.fire();
        r.fail_current();
        assert_eq!(r.state(&connected(who)), vec![]);
        assert_eq!(*r.policy.state(), State::Idle);
        let mut r2 = Run::new();
        r2.drop_net();
        r2.fire();
        r2.state(&TunnelState::Connecting { profile_id: p() });
        assert_eq!(r2.state(&connected(who)), vec![]);
        assert_eq!(*r2.policy.state(), State::Idle);
    }
    let mut r = Run::new();
    r.drop_net();
    for _ in 0..3 {
        r.fire();
        r.fail_current();
    }
    r.state(&connected(p()));
    let at = r.wall;
    r.state(&exited(p(), net(), at, true));
    assert_eq!(r.waiting(), (1, Duration::from_secs(2)));
}

/// T8a (AC6, §13-7): each user action stops `Waiting` and `Attempting`; `Attempting` cancels
/// its attempt; nothing follows.
#[test]
fn user_actions_stop_policy() {
    let remember = vec![Effect::RememberCancel(CancelledDrop::new(p(), W))];
    for (name, input, extra) in [
        ("connect", Input::UserConnect, vec![]),
        ("disconnect", Input::UserDisconnect, vec![]),
        ("quit", Input::Quit, vec![]),
        ("cancel", Input::Cancel, remember.clone()),
    ] {
        let mut r = Run::new();
        r.drop_net();
        assert_eq!(r.feed(input), extra, "{name}");
        assert_eq!(*r.policy.state(), State::Idle, "{name}");
        r.advance(Duration::from_secs(300));
        assert_eq!(r.tick(), vec![], "{name}");

        let mut r = Run::new();
        r.drop_net();
        let id = r.fire();
        let mut want = vec![Effect::CancelAttempt(id)];
        want.extend(extra.iter().copied());
        assert_eq!(r.feed(input), want, "{name}");
        assert_eq!(*r.policy.state(), State::Idle, "{name}");
        assert_eq!(
            r.feed(Input::Outcome {
                id,
                outcome: AttemptOutcome::Failed(FailKind::Unreachable)
            }),
            vec![],
            "{name}"
        );
        assert_eq!(*r.policy.state(), State::Idle, "{name}");
        r.advance(Duration::from_secs(300));
        assert_eq!(r.tick(), vec![], "{name}");
    }
}

/// T8b (r3 F1): `ProfileGone` of the policy's Profile ends `Waiting` / `Attempting` without a
/// marker and without `user_stopped` (a later drop of a Profile with that id starts again); of
/// another Profile it changes nothing.
#[test]
fn profile_gone_ends_policy_without_marker() {
    for attempting in [false, true] {
        let mut r = Run::new();
        r.drop_net();
        let want = if attempting {
            vec![Effect::CancelAttempt(r.fire())]
        } else {
            vec![]
        };
        assert_eq!(r.feed(Input::ProfileGone(q())), vec![], "{attempting}");
        assert_ne!(*r.policy.state(), State::Idle, "{attempting}");
        assert_eq!(r.feed(Input::ProfileGone(p())), want, "{attempting}");
        assert_eq!(*r.policy.state(), State::Idle, "{attempting}");
        assert_eq!(r.policy.cancelled(), None, "{attempting}");
        r.advance(Duration::from_secs(300));
        assert_eq!(r.tick(), vec![], "{attempting}");
        r.state(&connected(p()));
        let at = r.wall;
        r.state(&exited(p(), net(), at, true));
        assert_eq!(r.policy.state().kind(), "Waiting", "{attempting}");
    }
}

/// T8 (AC7, §13-8, G1): live `Exited`s that start nothing, and the control that does.
#[test]
fn no_trigger_table() {
    type Setup = fn(&mut Run) -> TunnelState;
    let rows: Vec<(&str, Setup)> = vec![
        ("after UserDisconnect (race order)", |r| {
            r.state(&connected(p()));
            r.feed(Input::UserDisconnect);
            exited(p(), net(), r.wall, true)
        }),
        ("after Quit", |r| {
            r.state(&connected(p()));
            r.feed(Input::Quit);
            exited(p(), net(), r.wall, true)
        }),
        ("never connected: Exited{code}", |r| {
            r.state(&TunnelState::Connecting { profile_id: p() });
            exited(p(), net(), r.wall, false)
        }),
        ("never connected: AuthFailed", |r| {
            exited(p(), ExitReason::AuthFailed, r.wall, false)
        }),
        ("never connected: CookieRejected", |r| {
            exited(p(), ExitReason::CookieRejected, r.wall, false)
        }),
        ("never connected: CertUntrusted", |r| {
            exited(p(), ExitReason::CertUntrusted { pin: pin() }, r.wall, false)
        }),
        ("never connected: CertMismatch", |r| {
            exited(p(), ExitReason::CertMismatch { pin: pin() }, r.wall, false)
        }),
        ("age 600", |r| {
            r.state(&connected(p()));
            exited(p(), net(), r.wall - 600, true)
        }),
        ("age 900", |r| {
            r.state(&connected(p()));
            exited(p(), net(), r.wall - 900, true)
        }),
        // A sequence no trigger row names: Disconnecting, then an Exited that never connected.
        ("Disconnecting then Exited", |r| {
            r.state(&TunnelState::Disconnecting {});
            exited(p(), net(), r.wall, false)
        }),
    ];
    for (name, setup) in rows {
        let mut r = Run::new();
        let last = setup(&mut r);
        assert_eq!(r.state(&last), vec![], "{name}");
        assert_eq!(*r.policy.state(), State::Idle, "{name}");
        r.advance(Duration::from_secs(60));
        assert_eq!(r.tick(), vec![], "{name}");
    }
    // Unknown Profile.
    let mut r = Run::new();
    let e = exited(p(), net(), W, true);
    r.feed(Input::State {
        state: &e,
        known: false,
        first: false,
    });
    assert_eq!(*r.policy.state(), State::Idle);
    // Re-sent equal Exited while waiting / after giving up: ignored.
    let mut r = Run::new();
    r.drop_net();
    let before = r.policy.state().clone();
    r.state(&exited(p(), net(), W, true));
    assert_eq!(*r.policy.state(), before);
    // Control: Connected → Exited{true} starts the policy.
    let mut r = Run::new();
    r.drop_net();
    assert_eq!(r.waiting(), (1, Duration::from_secs(2)));
    // A user Connect clears the stop mark: the next drop triggers.
    let mut r = Run::new();
    r.feed(Input::UserDisconnect);
    r.feed(Input::UserConnect);
    r.drop_net();
    assert!(matches!(r.policy.state(), State::Waiting { .. }));
}

fn first(r: &mut Run, s: &TunnelState, known: bool) -> Vec<Effect> {
    r.feed(Input::State {
        state: s,
        known,
        first: true,
    })
}

/// T9 (AC8, §13-9, R7 kinds 1–6): the first state since start.
#[test]
fn resume_on_first_state() {
    // Kind 1.
    let mut r = Run::new();
    assert_eq!(
        first(&mut r, &exited(p(), net(), W - 300, true), true),
        vec![]
    );
    assert_eq!(r.waiting(), (1, Duration::from_secs(2)));
    assert_eq!(r.policy.dropped_at, W - 300);
    r.fire();
    assert!(matches!(
        r.policy.state(),
        State::Attempting {
            auth: Auth::CookieFirst,
            ..
        }
    ));
    // Kind 2.
    let mut r = Run::new();
    let effects = first(
        &mut r,
        &exited(p(), ExitReason::CookieRejected, W - 300, true),
        true,
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Attempt {
            auth: Auth::Password,
            attempt: 1,
            ..
        }]
    ));
    // Kind 3.
    for (reason, want) in [
        (ExitReason::AuthFailed, GiveUpReason::AuthFailed),
        (
            ExitReason::CertUntrusted { pin: pin() },
            GiveUpReason::CertUntrusted,
        ),
        (
            ExitReason::CertMismatch { pin: pin() },
            GiveUpReason::CertMismatch,
        ),
    ] {
        let mut r = Run::new();
        assert_eq!(
            first(&mut r, &exited(p(), reason, W - 300, true), true),
            vec![]
        );
        assert_eq!(
            *r.policy.state(),
            State::GaveUp {
                reason: want,
                attempts: 0
            }
        );
    }
    // Kind 4.
    for reason in [
        net(),
        ExitReason::AuthFailed,
        ExitReason::CookieRejected,
        ExitReason::CertUntrusted { pin: pin() },
        ExitReason::CertMismatch { pin: pin() },
    ] {
        let mut r = Run::new();
        assert_eq!(
            first(&mut r, &exited(p(), reason.clone(), W - 300, false), true),
            vec![]
        );
        assert_eq!(*r.policy.state(), State::Idle, "{reason:?}");
    }
    // Kind 5 and its boundary.
    for (age, resumes) in [(599, true), (600, false), (900, false)] {
        let mut r = Run::new();
        first(&mut r, &exited(p(), net(), W - age, true), true);
        assert_eq!(
            matches!(r.policy.state(), State::Waiting { .. }),
            resumes,
            "age {age}"
        );
    }
    // Kind 6.
    let mut r = Run::new();
    first(&mut r, &exited(p(), net(), W - 300, true), false);
    assert_eq!(*r.policy.state(), State::Idle);
    // `at` in the future: resumes with `dropped_at = wall`.
    let mut r = Run::new();
    first(&mut r, &exited(p(), net(), W + 30, true), true);
    assert!(matches!(r.policy.state(), State::Waiting { .. }));
    assert_eq!(r.policy.dropped_at, W);
    // Wall set back below `at`: age 0, resumes.
    let mut r = Run::new();
    r.wall = W - 5000;
    first(&mut r, &exited(p(), net(), W, true), true);
    assert!(matches!(r.policy.state(), State::Waiting { .. }));
    // Other first states start nothing.
    for s in [
        TunnelState::Idle {},
        TunnelState::Disconnecting {},
        TunnelState::Connecting { profile_id: p() },
        connected(p()),
    ] {
        let mut r = Run::new();
        assert_eq!(first(&mut r, &s, true), vec![]);
        assert_eq!(*r.policy.state(), State::Idle);
    }
}

/// T10 (§8 `AlreadyConnected`, Helper unreachable, G3): the attempt outcome rows.
#[test]
fn attempt_outcome_table() {
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    assert_eq!(
        r.feed(Input::Outcome {
            id,
            outcome: AttemptOutcome::AlreadyConnected
        }),
        vec![]
    );
    assert_eq!(*r.policy.state(), State::Idle);

    for kind in [
        FailKind::Unreachable,
        FailKind::KeychainError,
        FailKind::OpenconnectUnavailable,
        FailKind::SpawnFailed,
        FailKind::KillSwitchFailed,
        FailKind::TaskEnded,
    ] {
        let mut r = Run::new();
        r.drop_net();
        let id = r.fire();
        r.feed(Input::Outcome {
            id,
            outcome: AttemptOutcome::Failed(kind),
        });
        assert_eq!(r.waiting(), (2, Duration::from_secs(4)), "{kind:?}");
    }

    // Sent keeps attempting; Idle after Sent fails; Idle before Sent doesn't.
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    r.state(&TunnelState::Idle {});
    assert!(matches!(
        r.policy.state(),
        State::Attempting { sent: false, .. }
    ));
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    assert!(matches!(
        r.policy.state(),
        State::Attempting { sent: true, .. }
    ));
    r.state(&TunnelState::Connecting { profile_id: p() });
    r.state(&TunnelState::Idle {});
    assert_eq!(r.waiting().0, 2);

    // The stream's Exited before the Sent reply counts once; the late Sent is stale.
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    r.state(&TunnelState::Connecting { profile_id: p() });
    r.state(&exited(p(), net(), W + 5, false));
    assert_eq!(r.waiting().0, 2);
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Failed(FailKind::Unreachable),
    });
    assert_eq!(r.waiting().0, 2);
    assert_eq!(r.policy.failures, 1);

    // An outcome with an id from another policy run is ignored.
    let mut other = Run::new();
    other.drop_net();
    other.fire();
    other.fail_current();
    let foreign = other.fire();
    let mut r = Run::new();
    r.drop_net();
    r.fire();
    let before = r.policy.state().clone();
    r.feed(Input::Outcome {
        id: foreign,
        outcome: AttemptOutcome::Failed(FailKind::Unreachable),
    });
    assert_eq!(*r.policy.state(), before);

    // Another Profile's tunnel during an attempt ends the policy.
    for s in [
        TunnelState::Connecting { profile_id: q() },
        TunnelState::Disconnecting {},
        exited(q(), net(), W, true),
    ] {
        let mut r = Run::new();
        r.drop_net();
        r.fire();
        assert_eq!(r.state(&s), vec![]);
        assert_eq!(*r.policy.state(), State::Idle);
    }
}

/// T11 (AC10, §13-11): every transition logs event, from, to, attempt and reason only.
#[test]
fn transitions_log_attempt_and_reason_only() {
    let logs = ocui_test_support::capture_logs();
    let mut r = Run::new();
    r.drop_net();
    for _ in 0..8 {
        r.fire();
        r.fail_current();
    }
    let text = logs.text();
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("reconnect_transition"))
        .collect();
    // drop, then 8 × (timer, failed/give_up).
    assert_eq!(lines.len(), 17, "{text}");
    for line in &lines {
        assert!(!line.contains(P), "{line}");
        for field in ["from=", "to=", "attempt=", "reason="] {
            assert!(line.contains(field), "{line}");
        }
    }
    assert!(
        lines[0].contains("from=\"Idle\"") || lines[0].contains("from=Idle"),
        "{}",
        lines[0]
    );
    assert!(lines[0].contains("reason=\"drop\"") || lines[0].contains("reason=drop"));
    assert!(lines[16].contains("give_up"), "{}", lines[16]);
    assert!(lines[16].contains("attempt=8"), "{}", lines[16]);
}

/// T27 (state matrix): every (state, input kind) pair → next state kind and effect kinds.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn transition_matrix() {
    #[derive(Clone, Copy, Debug)]
    enum Start {
        Idle,
        Waiting,
        Attempting,
        GaveUp,
    }
    #[derive(Clone, Copy, Debug)]
    enum In {
        Connecting,
        ConnectingOther,
        Connected,
        Disconnecting,
        Idle,
        ExitedUp,
        ExitedNever,
        UserConnect,
        UserDisconnect,
        Quit,
        Cancel,
        GoneOwn,
        GoneOther,
        TickEarly,
        OutcomeOwnFailed,
        OutcomeStale,
    }
    let setup = |s: Start| {
        let mut r = Run::new();
        match s {
            Start::Idle => {}
            Start::Waiting => {
                r.drop_net();
            }
            Start::Attempting => {
                r.drop_net();
                r.fire();
            }
            Start::GaveUp => {
                r.state(&connected(p()));
                let at = r.wall;
                r.state(&exited(p(), ExitReason::AuthFailed, at, true));
            }
        }
        r
    };
    let feed = |r: &mut Run, i: In| -> Vec<Effect> {
        let at = r.wall;
        match i {
            In::Connecting => r.state(&TunnelState::Connecting { profile_id: p() }),
            In::ConnectingOther => r.state(&TunnelState::Connecting { profile_id: q() }),
            In::Connected => r.state(&connected(p())),
            In::Disconnecting => r.state(&TunnelState::Disconnecting {}),
            In::Idle => r.state(&TunnelState::Idle {}),
            In::ExitedUp => r.state(&exited(p(), net(), at + 1, true)),
            In::ExitedNever => r.state(&exited(p(), net(), at + 1, false)),
            In::UserConnect => r.feed(Input::UserConnect),
            In::UserDisconnect => r.feed(Input::UserDisconnect),
            In::Quit => r.feed(Input::Quit),
            In::Cancel => r.feed(Input::Cancel),
            In::GoneOwn => r.feed(Input::ProfileGone(p())),
            In::GoneOther => r.feed(Input::ProfileGone(q())),
            In::TickEarly => r.tick(),
            In::OutcomeOwnFailed => {
                let id = if let State::Attempting { id, .. } = r.policy.state() {
                    *id
                } else {
                    setup(Start::Attempting).current()
                };
                r.feed(Input::Outcome {
                    id,
                    outcome: AttemptOutcome::Failed(FailKind::Unreachable),
                })
            }
            In::OutcomeStale => {
                let mut o = setup(Start::Attempting);
                o.fail_current();
                let stale = o.fire();
                r.feed(Input::Outcome {
                    id: stale,
                    outcome: AttemptOutcome::Sent,
                })
            }
        }
    };
    // (start, input, next kind, effect: "" none, "A" attempt, "C" cancel, "R" remember cancel)
    let rows: Vec<(Start, In, &str, &str)> = {
        use In as I;
        use Start as S;
        vec![
            (S::Idle, I::Connecting, "Idle", ""),
            (S::Idle, I::ConnectingOther, "Idle", ""),
            (S::Idle, I::Connected, "Idle", ""),
            (S::Idle, I::Disconnecting, "Idle", ""),
            (S::Idle, I::Idle, "Idle", ""),
            (S::Idle, I::ExitedUp, "Waiting", ""),
            (S::Idle, I::ExitedNever, "Idle", ""),
            (S::Idle, I::UserConnect, "Idle", ""),
            (S::Idle, I::UserDisconnect, "Idle", ""),
            (S::Idle, I::Quit, "Idle", ""),
            (S::Idle, I::Cancel, "Idle", ""),
            (S::Idle, I::GoneOwn, "Idle", ""),
            (S::Idle, I::GoneOther, "Idle", ""),
            (S::Idle, I::TickEarly, "Idle", ""),
            (S::Idle, I::OutcomeOwnFailed, "Idle", ""),
            (S::Idle, I::OutcomeStale, "Idle", ""),
            (S::Waiting, I::Connecting, "Idle", ""),
            (S::Waiting, I::ConnectingOther, "Idle", ""),
            (S::Waiting, I::Connected, "Idle", ""),
            (S::Waiting, I::Disconnecting, "Idle", ""),
            (S::Waiting, I::Idle, "Waiting", ""),
            (S::Waiting, I::ExitedUp, "Waiting", ""),
            (S::Waiting, I::ExitedNever, "Waiting", ""),
            (S::Waiting, I::UserConnect, "Idle", ""),
            (S::Waiting, I::UserDisconnect, "Idle", ""),
            (S::Waiting, I::Quit, "Idle", ""),
            (S::Waiting, I::Cancel, "Idle", "R"),
            (S::Waiting, I::GoneOwn, "Idle", ""),
            (S::Waiting, I::GoneOther, "Waiting", ""),
            (S::Waiting, I::TickEarly, "Waiting", ""),
            (S::Waiting, I::OutcomeOwnFailed, "Waiting", ""),
            (S::Waiting, I::OutcomeStale, "Waiting", ""),
            (S::Attempting, I::Connecting, "Attempting", ""),
            (S::Attempting, I::ConnectingOther, "Idle", ""),
            (S::Attempting, I::Connected, "Idle", ""),
            (S::Attempting, I::Disconnecting, "Idle", ""),
            (S::Attempting, I::Idle, "Attempting", ""),
            (S::Attempting, I::ExitedUp, "Waiting", ""),
            (S::Attempting, I::ExitedNever, "Waiting", ""),
            (S::Attempting, I::UserConnect, "Idle", "C"),
            (S::Attempting, I::UserDisconnect, "Idle", "C"),
            (S::Attempting, I::Quit, "Idle", "C"),
            (S::Attempting, I::Cancel, "Idle", "CR"),
            (S::Attempting, I::GoneOwn, "Idle", "C"),
            (S::Attempting, I::GoneOther, "Attempting", ""),
            (S::Attempting, I::TickEarly, "Attempting", ""),
            (S::Attempting, I::OutcomeOwnFailed, "Waiting", ""),
            (S::Attempting, I::OutcomeStale, "Attempting", ""),
            (S::GaveUp, I::Connecting, "Idle", ""),
            (S::GaveUp, I::ConnectingOther, "Idle", ""),
            (S::GaveUp, I::Connected, "Idle", ""),
            (S::GaveUp, I::Disconnecting, "GaveUp", ""),
            (S::GaveUp, I::Idle, "GaveUp", ""),
            (S::GaveUp, I::ExitedUp, "Waiting", ""),
            (S::GaveUp, I::ExitedNever, "GaveUp", ""),
            (S::GaveUp, I::UserConnect, "Idle", ""),
            (S::GaveUp, I::UserDisconnect, "Idle", ""),
            (S::GaveUp, I::Quit, "Idle", ""),
            (S::GaveUp, I::Cancel, "GaveUp", ""),
            (S::GaveUp, I::GoneOwn, "GaveUp", ""),
            (S::GaveUp, I::GoneOther, "GaveUp", ""),
            (S::GaveUp, I::TickEarly, "GaveUp", ""),
            (S::GaveUp, I::OutcomeOwnFailed, "GaveUp", ""),
            (S::GaveUp, I::OutcomeStale, "GaveUp", ""),
        ]
    };
    assert_eq!(rows.len(), 4 * 16);
    for (start, input, next, effect) in rows {
        let mut r = setup(start);
        let effects = feed(&mut r, input);
        assert_eq!(r.policy.state().kind(), next, "{start:?} × {input:?}");
        let got: String = effects
            .iter()
            .map(|e| match e {
                Effect::Attempt { .. } => 'A',
                Effect::CancelAttempt(_) => 'C',
                Effect::RememberCancel(_) => 'R',
            })
            .collect();
        assert_eq!(got, effect, "{start:?} × {input:?}");
    }
    // A second Cancel is a no-op.
    let mut r = setup(Start::Waiting);
    r.feed(Input::Cancel);
    assert_eq!(r.feed(Input::Cancel), vec![]);
    assert_eq!(*r.policy.state(), State::Idle);
}

/// What run 1 left for the next Agent start: the drop of its last `RememberCancel` effect (what
/// the driver writes to the marker file), or `None`.
fn remembered(effects: &[Effect]) -> Option<CancelledDrop> {
    effects.iter().rev().find_map(|e| match e {
        Effect::RememberCancel(d) => Some(*d),
        Effect::Attempt { .. } | Effect::CancelAttempt(_) => None,
    })
}

/// A fresh policy (an Agent restart) with `marker`, fed `first` at wall `wall`.
fn restart(marker: Option<CancelledDrop>, first_state: &TunnelState, wall: u64) -> (State, usize) {
    let mut r = Run::new();
    r.policy = Policy::new(marker);
    r.wall = wall;
    let effects = first(&mut r, first_state, true);
    (r.policy.state().clone(), effects.len())
}

/// T32 (F1, AC6, G1): the review's sibling table. Run 1 ends one way; the drop it leaves in the
/// marker (from the `RememberCancel` effect) is passed to a fresh policy that gets the Helper's
/// state as its first state. Cancel holds across the restart; Quit and the Disconnect race
/// don't write a marker (they resume, §4c and Known limit 9).
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn cancelled_drop_survives_restart_table() {
    #[derive(Clone, Copy, Debug)]
    enum End {
        CancelWaiting,
        CancelAttemptingUnsent,
        CancelAttemptingSent,
        QuitWaiting,
        DisconnectRace,
        NoUserAction,
    }
    // (run 1 ending, restart after s, resumes?)
    let rows = [
        (End::CancelWaiting, 60, false),
        (End::CancelAttemptingUnsent, 120, false),
        (End::CancelAttemptingSent, 120, false),
        (End::QuitWaiting, 60, true),
        (End::DisconnectRace, 60, true),
        (End::NoUserAction, 60, true),
    ];
    for (end, after, resumes) in rows {
        let mut r = Run::new();
        let mut marker = None;
        let drop = exited(p(), net(), W, true);
        r.state(&connected(p()));
        match end {
            End::DisconnectRace => {
                r.feed(Input::UserDisconnect);
                r.state(&drop);
            }
            _ => {
                r.state(&drop);
            }
        }
        match end {
            End::CancelWaiting => marker = remembered(&r.feed(Input::Cancel)),
            End::CancelAttemptingUnsent => {
                r.fire();
                marker = remembered(&r.feed(Input::Cancel));
            }
            End::CancelAttemptingSent => {
                let id = r.fire();
                r.feed(Input::Outcome {
                    id,
                    outcome: AttemptOutcome::Sent,
                });
                marker = remembered(&r.feed(Input::Cancel));
            }
            End::QuitWaiting => assert_eq!(remembered(&r.feed(Input::Quit)), None),
            End::DisconnectRace | End::NoUserAction => {}
        }
        assert_eq!(r.policy.cancelled(), marker, "{end:?}");
        let (state, n) = restart(marker, &drop, W + after);
        if resumes {
            assert_eq!(state.kind(), "Waiting", "{end:?}");
        } else {
            assert_eq!((state, n), (State::Idle, 0), "{end:?}");
            assert_eq!(marker, Some(CancelledDrop::new(p(), W)), "{end:?}");
        }
    }
}

/// T33 (F1, G1): what the marker blocks and what it doesn't, within one run and on start.
#[test]
fn cancelled_drop_blocks_only_that_drop() {
    let marker = Some(CancelledDrop::new(p(), W));
    // On start: the same drop → Idle; a later drop of the same Profile, the same `at` for
    // another known Profile, and no marker → resume.
    let rows = [
        ("same drop", marker, exited(p(), net(), W, true), false),
        ("later drop", marker, exited(p(), net(), W + 1, true), true),
        (
            "earlier drop",
            marker,
            exited(p(), net(), W - 1, true),
            true,
        ),
        ("other Profile", marker, exited(q(), net(), W, true), true),
        ("no marker", None, exited(p(), net(), W, true), true),
        (
            "same drop, CookieRejected",
            marker,
            exited(p(), ExitReason::CookieRejected, W, true),
            false,
        ),
        (
            "same drop, AuthFailed",
            marker,
            exited(p(), ExitReason::AuthFailed, W, true),
            false,
        ),
    ];
    for (name, m, s, resumes) in rows {
        let (state, _) = restart(m, &s, W + 60);
        assert_eq!(state != State::Idle, resumes, "{name}: {state:?}");
    }

    // Same run: Cancel, then the same state re-sent → ignored (`last`).
    let mut r = Run::new();
    r.drop_net();
    r.feed(Input::Cancel);
    assert_eq!(r.state(&exited(p(), net(), W, true)), vec![]);
    assert_eq!(*r.policy.state(), State::Idle);
    // Same run: an intermediate state, then the cancelled drop again (a resubscription that
    // lost what happened between) → still ignored (the marker, not `last`).
    r.state(&TunnelState::Idle {});
    assert_eq!(r.state(&exited(p(), net(), W, true)), vec![]);
    assert_eq!(*r.policy.state(), State::Idle);
    // Same run: the user connects again and the new Tunnel drops → a new run.
    r.advance(Duration::from_secs(30));
    r.state(&TunnelState::Connecting { profile_id: p() });
    r.state(&connected(p()));
    let at = r.wall;
    r.state(&exited(p(), net(), at, true));
    assert_eq!(r.policy.state().kind(), "Waiting");
    // A second Cancel replaces the marker with the new drop.
    assert_eq!(
        r.feed(Input::Cancel),
        vec![Effect::RememberCancel(CancelledDrop::new(p(), at))]
    );
    assert_eq!(r.policy.cancelled(), Some(CancelledDrop::new(p(), at)));

    // Cancel in `Idle` and in `GaveUp` writes nothing and keeps the marker.
    let mut r = Run::new();
    r.policy = Policy::new(marker);
    assert_eq!(r.feed(Input::Cancel), vec![]);
    r.state(&connected(p()));
    let at = r.wall + 5;
    r.state(&exited(p(), ExitReason::AuthFailed, at, true));
    assert_eq!(r.policy.state().kind(), "GaveUp");
    assert_eq!(r.feed(Input::Cancel), vec![]);
    assert_eq!(r.policy.cancelled(), marker);
}

// Task 018 T50–T54.

fn awaiting_otp(id: ProfileId) -> TunnelState {
    TunnelState::AwaitingOtp { profile_id: id }
}

/// A run in `Attempting{p, 1, sent}` after a network drop.
fn attempting_sent() -> (Run, AttemptId) {
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&TunnelState::Connecting { profile_id: p() });
    (r, id)
}

/// T50: `AwaitingOtp` of the attempted Profile pauses the policy.
#[test]
fn awaiting_pauses_attempt() {
    let (mut r, _) = attempting_sent();
    let before = r.policy.state().clone();
    let failures = r.policy.failures;
    assert_eq!(r.state(&awaiting_otp(p())), vec![]);
    assert_eq!(*r.policy.state(), before);
    assert_eq!(r.policy.failures, failures);
    assert_eq!(r.policy.deadline(), None);
    r.advance(Duration::from_secs(120));
    assert_eq!(r.tick(), vec![]);
    assert_eq!(*r.policy.state(), before);
}

/// T51: the code timing out, an unexpected prompt, or the dialog's Cancel give up with
/// `OtpNeeded`.
#[test]
fn otp_endings_give_up() {
    for reason in [ExitReason::OtpTimeout, ExitReason::UnexpectedPrompt] {
        let (mut r, _) = attempting_sent();
        r.state(&awaiting_otp(p()));
        let at = r.wall;
        assert_eq!(r.state(&exited(p(), reason.clone(), at, false)), vec![]);
        assert_eq!(
            *r.policy.state(),
            State::GaveUp {
                reason: GiveUpReason::OtpNeeded,
                attempts: 1
            },
            "{reason:?}"
        );
    }
    let (mut r, id) = attempting_sent();
    r.state(&awaiting_otp(p()));
    assert_eq!(r.feed(Input::OtpCancelled), vec![Effect::CancelAttempt(id)]);
    assert_eq!(
        *r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::OtpNeeded,
            attempts: 1
        }
    );
    // The Disconnect the Cancel sends leaves the give-up in place.
    assert_eq!(r.state(&TunnelState::Disconnecting {}), vec![]);
    assert_eq!(r.state(&TunnelState::Idle {}), vec![]);
    assert!(matches!(r.policy.state(), State::GaveUp { .. }));
}

/// T52: the other `AwaitingOtp` and `OtpCancelled` rows.
#[test]
fn awaiting_other_rows() {
    // Waiting + AwaitingOtp → Idle.
    let mut r = Run::new();
    r.drop_net();
    assert_eq!(r.state(&awaiting_otp(p())), vec![]);
    assert_eq!(*r.policy.state(), State::Idle);
    // Attempting{p} + AwaitingOtp{q} → Idle.
    let (mut r, _) = attempting_sent();
    r.state(&awaiting_otp(q()));
    assert_eq!(*r.policy.state(), State::Idle);
    // GaveUp + AwaitingOtp → Idle.
    let (mut r, _) = attempting_sent();
    r.feed(Input::OtpCancelled);
    r.state(&awaiting_otp(p()));
    assert_eq!(*r.policy.state(), State::Idle);
    // Idle + AwaitingOtp → nothing.
    let mut r = Run::new();
    assert_eq!(r.state(&awaiting_otp(p())), vec![]);
    assert_eq!(*r.policy.state(), State::Idle);
    // OtpCancelled in Idle / Waiting / GaveUp → nothing.
    let mut r = Run::new();
    assert_eq!(r.feed(Input::OtpCancelled), vec![]);
    r.drop_net();
    let before = r.policy.state().clone();
    assert_eq!(r.feed(Input::OtpCancelled), vec![]);
    assert_eq!(*r.policy.state(), before);
}

/// T53: a drop from `Connected` that ended for the code gives up at once.
#[test]
fn drop_with_otp_reason() {
    for reason in [ExitReason::OtpTimeout, ExitReason::UnexpectedPrompt] {
        let mut r = Run::new();
        r.state(&connected(p()));
        let at = r.wall;
        assert_eq!(r.state(&exited(p(), reason.clone(), at, true)), vec![]);
        assert_eq!(
            *r.policy.state(),
            State::GaveUp {
                reason: GiveUpReason::OtpNeeded,
                attempts: 0
            }
        );
    }
}

/// T54: the give-up reason's text and kind.
#[test]
fn otp_needed_text() {
    assert_eq!(GiveUpReason::OtpNeeded.text(), "code needed");
    assert_eq!(GiveUpReason::OtpNeeded.kind(), "OtpNeeded");
}
/// T25 (task 020): `SignInNeeded` on a cookie-first attempt and on the password attempt after
/// `CookieRejected` gives up with `SignInNeeded`, attempt number kept; text and kind.
#[test]
fn sign_in_needed_gives_up() {
    // Cookie first (no stored cookie).
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    assert_eq!(
        r.feed(Input::Outcome {
            id,
            outcome: AttemptOutcome::SignInNeeded
        }),
        vec![]
    );
    assert_eq!(
        *r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::SignInNeeded,
            attempts: 1
        }
    );
    // The password attempt right after `CookieRejected` of a drop.
    let mut r = Run::new();
    r.state(&connected(p()));
    let at = r.wall;
    let effects = r.state(&exited(p(), ExitReason::CookieRejected, at, true));
    let id = match effects.as_slice() {
        [
            Effect::Attempt {
                id,
                auth: Auth::Password,
                attempt: 1,
                ..
            },
        ] => *id,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        r.feed(Input::Outcome {
            id,
            outcome: AttemptOutcome::SignInNeeded
        }),
        vec![]
    );
    assert_eq!(
        *r.policy.state(),
        State::GaveUp {
            reason: GiveUpReason::SignInNeeded,
            attempts: 1
        }
    );
    assert_eq!(GiveUpReason::SignInNeeded.text(), "sign-in needed");
    assert_eq!(GiveUpReason::SignInNeeded.kind(), "SignInNeeded");
    assert_eq!(AttemptOutcome::SignInNeeded.kind(), "sign_in_needed");
}

#[path = "sleep_tests.rs"]
mod sleep;

#[path = "trusted_tests.rs"]
mod trusted;

/// Task 036 T-SB2 (sibling S2): the `Idle` an `ocui status` makes the Helper publish after the
/// drop's `Exited` leaves the policy `Waiting` with the same attempt and deadline.
#[test]
fn idle_after_exited_keeps_waiting() {
    let mut r = Run::new();
    r.drop_net();
    let before = r.waiting();
    assert_eq!(r.state(&TunnelState::Idle {}), vec![]);
    assert_eq!(r.waiting(), before);
}
