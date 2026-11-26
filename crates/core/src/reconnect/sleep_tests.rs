//! Task 014: the policy's sleep, wake and network rows (`014-log-plan.md`, Test Table AC3, AC5–AC7,
//! §8, T-F1a–g, T-G1a–d).

use super::*;

fn suspended_at(at: u64) -> TunnelState {
    TunnelState::Suspended {
        profile_id: p(),
        at,
    }
}

const DISC: TunnelState = TunnelState::Disconnecting {};

fn attempt_of(effects: &[Effect]) -> Option<(u32, Auth)> {
    effects.iter().find_map(|e| match e {
        Effect::Attempt { attempt, auth, .. } => Some((*attempt, *auth)),
        _ => None,
    })
}

fn attempts(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|e| matches!(e, Effect::Attempt { .. }))
        .count()
}

/// A connected Tunnel, then `Sleep` and the Helper's suspend (`Disconnecting`, `Suspended`).
fn asleep_suspended(r: &mut Run) {
    r.state(&connected(p()));
    assert_eq!(r.feed(Input::Sleep), vec![]);
    assert_eq!(r.policy.state(), &State::Suspended { profile_id: p() });
    r.state(&DISC);
    let at = r.wall;
    assert_eq!(r.state(&suspended_at(at)), vec![]);
    assert_eq!(r.policy.state(), &State::Suspended { profile_id: p() });
}

/// AC3: did-wake with `Suspended` → attempt 1 at once, cookie first; AC7: after 3 h asleep the
/// budget starts fresh.
#[test]
fn wake_in_suspended_attempts_now() {
    let mut r = Run::new();
    asleep_suspended(&mut r);
    r.advance(Duration::from_hours(3));
    let effects = r.feed(Input::Wake);
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
    assert!(matches!(
        r.policy.state(),
        State::Attempting {
            attempt: 1,
            auth: Auth::CookieFirst,
            ..
        }
    ));
    assert_eq!(
        r.policy.view(),
        Some(ReconnectView::Attempting {
            profile_id: p(),
            attempt: 1
        })
    );
}

/// AC3: `CookieRejected` in a wake run falls back to the password (attempt 1).
#[test]
fn wake_run_cookie_rejected_falls_back_to_password() {
    let mut r = Run::new();
    asleep_suspended(&mut r);
    r.feed(Input::Wake);
    let id = r.current();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&TunnelState::Connecting { profile_id: p() });
    let at = r.wall;
    let effects = r.state(&exited(p(), ExitReason::CookieRejected, at, false));
    assert_eq!(attempt_of(&effects), Some((1, Auth::Password)));
}

/// AC7: a `Suspended` state during an attempt parks the policy without a failure; wake starts
/// at attempt 1.
#[test]
fn suspended_never_counts_a_failure() {
    let mut r = Run::new();
    r.drop_net();
    r.fire();
    r.fail_current();
    r.fire();
    r.fail_current();
    r.fire();
    assert!(matches!(
        r.policy.state(),
        State::Attempting { attempt: 3, .. }
    ));
    let id = r.current();
    assert_eq!(r.feed(Input::Sleep), vec![Effect::CancelAttempt(id)]);
    assert_eq!(r.policy.state(), &State::Suspended { profile_id: p() });
    let at = r.wall;
    r.state(&suspended_at(at));
    r.advance(Duration::from_secs(7200));
    let effects = r.feed(Input::Wake);
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
    // A fresh budget from the wake: 599 s later a failure still waits, not gives up.
    r.advance(Duration::from_secs(599));
    r.fail_current();
    assert!(matches!(
        r.policy.state(),
        State::Waiting { attempt: 2, .. }
    ));
}

/// §8 sleep during Connecting: `Sleep` while attempting cancels it; wake → attempt 1.
#[test]
fn sleep_while_attempting_suspends_without_failure() {
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&TunnelState::Connecting { profile_id: p() });
    // The Connecting state from the attempt leaves the policy `Idle`? No: same Profile → stays.
    assert!(matches!(r.policy.state(), State::Attempting { .. }));
    assert_eq!(r.feed(Input::Sleep), vec![Effect::CancelAttempt(id)]);
    r.state(&DISC);
    let at = r.wall;
    r.state(&suspended_at(at));
    assert_eq!(
        attempt_of(&r.feed(Input::Wake)),
        Some((1, Auth::CookieFirst))
    );
}

/// Sleep with nothing to resume changes nothing.
#[test]
fn sleep_in_idle_without_tunnel_changes_nothing() {
    let mut r = Run::new();
    assert_eq!(r.feed(Input::Sleep), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    assert_eq!(r.feed(Input::Wake), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    // The user disconnected a connected Tunnel: no resume either.
    r.state(&connected(p()));
    r.feed(Input::UserDisconnect);
    assert_eq!(r.feed(Input::Sleep), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    // An unknown Profile's Tunnel: no resume.
    let mut u = Run::new();
    u.feed(Input::State {
        state: &connected(q()),
        known: false,
        first: false,
    });
    assert_eq!(u.feed(Input::Sleep), vec![]);
    assert_eq!(u.policy.state(), &State::Idle);
}

/// §8 user Disconnect during sleep handling: no resume on wake.
#[test]
fn user_disconnect_in_suspended_blocks_resume() {
    let mut r = Run::new();
    asleep_suspended(&mut r);
    r.feed(Input::UserDisconnect);
    assert_eq!(r.policy.state(), &State::Idle);
    assert_eq!(r.feed(Input::Wake), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
}

/// Sibling: `Quit`, `UserConnect`, `Cancel`, `ProfileGone` in `Suspended` and `Offline`.
#[test]
fn user_rows_in_suspended_and_offline() {
    for input in [
        Input::Quit,
        Input::UserConnect,
        Input::Cancel,
        Input::ProfileGone(p()),
    ] {
        let mut r = Run::new();
        asleep_suspended(&mut r);
        assert_eq!(r.feed(input), vec![], "{input:?}");
        assert_eq!(r.policy.state(), &State::Idle, "{input:?}");

        let mut o = Run::new();
        o.drop_net();
        o.feed(Input::NetworkLost);
        assert!(matches!(o.policy.state(), State::Offline { .. }));
        let effects = o.feed(input);
        assert_eq!(o.policy.state(), &State::Idle, "{input:?}");
        if matches!(input, Input::Cancel) {
            assert_eq!(
                effects,
                vec![Effect::RememberCancel(CancelledDrop::new(p(), W))]
            );
        } else {
            assert_eq!(effects, vec![], "{input:?}");
        }
    }
}

/// Helper restarted during sleep: `Idle` keeps `Suspended` while asleep; wake → attempt 1.
#[test]
fn helper_restart_during_sleep_resumes_on_wake() {
    let mut r = Run::new();
    asleep_suspended(&mut r);
    assert_eq!(r.state(&TunnelState::Idle {}), vec![]);
    assert_eq!(r.policy.state(), &State::Suspended { profile_id: p() });
    let at = r.wall + 1;
    assert_eq!(r.state(&suspended_at(at)), vec![]);
    assert_eq!(r.policy.state(), &State::Suspended { profile_id: p() });
    assert_eq!(attempts(&r.feed(Input::Wake)), 1);
}

/// The Agent started while the Helper is `Suspended` (awake): attempt at once.
#[test]
fn first_state_suspended_resumes_now() {
    let mut r = Run::new();
    let at = r.wall - 30;
    let effects = r.feed(Input::State {
        state: &suspended_at(at),
        known: true,
        first: true,
    });
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
    // A cancelled drop with the same (p, at) blocks it.
    let mut c = Run::new();
    c.policy = Policy::new(Some(CancelledDrop::new(p(), at)));
    let effects = c.feed(Input::State {
        state: &suspended_at(at),
        known: true,
        first: true,
    });
    assert_eq!(effects, vec![]);
}

/// T-F1a: wake while the Helper still suspends → `Resuming` (no Connect); the late
/// `Suspended` → one attempt at once.
#[test]
fn wake_before_suspended_state_still_resumes() {
    let mut r = Run::new();
    r.state(&connected(p()));
    let mut all = r.feed(Input::Sleep);
    all.extend(r.state(&DISC));
    all.extend(r.feed(Input::Wake));
    assert_eq!(r.policy.state(), &State::Resuming { profile_id: p() });
    assert_eq!(attempts(&all), 0);
    assert_eq!(
        r.policy.view(),
        Some(ReconnectView::Attempting {
            profile_id: p(),
            attempt: 1
        })
    );
    let at = r.wall;
    all.extend(r.state(&suspended_at(at)));
    assert_eq!(attempts(&all), 1);
    assert!(matches!(
        r.policy.state(),
        State::Attempting {
            attempt: 1,
            auth: Auth::CookieFirst,
            ..
        }
    ));
}

/// T-F1b: the wake `Connect` reached a Helper still in `Stopping`: `AlreadyConnected` → `Idle`
/// (no failure); the late `Suspended` restarts attempt 1.
#[test]
fn wake_run_already_connected_then_suspended_resumes() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.feed(Input::Sleep);
    let effects = r.feed(Input::Wake);
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
    let id = r.current();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::AlreadyConnected,
    });
    assert_eq!(r.policy.state(), &State::Idle);
    r.state(&DISC);
    let at = r.wall;
    let effects = r.state(&suspended_at(at));
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
}

/// T-F1c: a `Suspended` with no `Sleep` seen (another peer's `Suspend`): resume at once; not
/// after a user Disconnect.
#[test]
fn suspended_without_sleep_resumes_now() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.state(&DISC);
    let at = r.wall;
    assert_eq!(
        attempt_of(&r.state(&suspended_at(at))),
        Some((1, Auth::CookieFirst))
    );

    let mut u = Run::new();
    u.state(&connected(p()));
    u.feed(Input::UserDisconnect);
    u.state(&DISC);
    let at = u.wall;
    assert_eq!(u.state(&suspended_at(at)), vec![]);
    assert_eq!(u.policy.state(), &State::Idle);
}

/// T-F1d: `Resuming` rows.
#[test]
fn resuming_rows() {
    fn resuming() -> Run {
        let mut r = Run::new();
        r.state(&connected(p()));
        r.feed(Input::Sleep);
        r.state(&DISC);
        r.feed(Input::Wake);
        assert_eq!(r.policy.state(), &State::Resuming { profile_id: p() });
        r
    }
    for end in [TunnelState::Idle {}, exited(p(), net(), W, true)] {
        let mut r = resuming();
        assert_eq!(attempts(&r.state(&end)), 1, "{end:?}");
    }
    for input in [
        Input::UserDisconnect,
        Input::Quit,
        Input::Cancel,
        Input::UserConnect,
        Input::ProfileGone(p()),
    ] {
        let mut r = resuming();
        assert_eq!(r.feed(input), vec![], "{input:?}");
        assert_eq!(r.policy.state(), &State::Idle, "{input:?}");
    }
    let mut r = resuming();
    r.state(&connected(p()));
    assert_eq!(r.policy.state(), &State::Idle);
    let mut r = resuming();
    r.feed(Input::Sleep);
    assert_eq!(r.policy.state(), &State::Suspended { profile_id: p() });
    // The budget: 599 s → unchanged; 600 s → gave up.
    let mut r = resuming();
    assert!(r.policy.deadline().is_some());
    r.advance(Duration::from_secs(599));
    assert_eq!(r.tick(), vec![]);
    assert_eq!(r.policy.state(), &State::Resuming { profile_id: p() });
    r.advance(Duration::from_secs(1));
    r.tick();
    assert_eq!(
        r.policy.state(),
        &State::GaveUp {
            reason: GiveUpReason::BudgetExceeded,
            attempts: 0
        }
    );
    // Offline: the late state leads to `Offline{p, 1}`.
    let mut r = resuming();
    r.feed(Input::NetworkLost);
    let at = r.wall;
    assert_eq!(r.state(&suspended_at(at)), vec![]);
    assert_eq!(
        r.policy.state(),
        &State::Offline {
            profile_id: p(),
            attempt: 1
        }
    );
}

/// T-G1a: `Cancel` in `Resuming`, then the late `Suspended` → stays `Idle`.
#[test]
fn cancel_in_resuming_then_late_suspended_stays_idle() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.feed(Input::Sleep);
    r.state(&DISC);
    r.feed(Input::Wake);
    r.feed(Input::Cancel);
    let at = r.wall;
    assert_eq!(r.state(&suspended_at(at)), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
}

/// T-G1b: `Cancel` while asleep in `Suspended`, then the late `Suspended` and `Wake` → nothing.
#[test]
fn cancel_in_suspended_then_late_suspended_stays_idle() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.feed(Input::Sleep);
    r.feed(Input::Cancel);
    r.state(&DISC);
    let at = r.wall;
    assert_eq!(r.state(&suspended_at(at)), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    assert_eq!(r.feed(Input::Wake), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
}

/// T-G1c: the same `(p, at)` again (a redelivery after another state, while the Helper is still
/// `Suspended`) starts no second run: here from `GaveUp` (the wake run found no password). An
/// `Offline` wake run is left by any state in between (`Disconnecting` → `Idle`), so a
/// redelivery there is a new run only after the Tunnel left the suspend.
#[test]
fn duplicate_suspended_state_starts_one_run() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.state(&DISC);
    let at = r.wall;
    let mut all = r.state(&suspended_at(at));
    let id = r.current();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::NoPassword,
    });
    assert!(matches!(r.policy.state(), State::GaveUp { .. }));
    all.extend(r.state(&DISC));
    all.extend(r.state(&suspended_at(at)));
    assert_eq!(attempts(&all), 1);
    assert!(matches!(r.policy.state(), State::GaveUp { .. }));
}

/// T-G1d: `UserDisconnect` in `Resuming`, then the late `Suspended` → `Idle`.
#[test]
fn user_disconnect_in_resuming_then_late_suspended_stays_idle() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.feed(Input::Sleep);
    r.state(&DISC);
    r.feed(Input::Wake);
    r.feed(Input::UserDisconnect);
    let at = r.wall;
    assert_eq!(r.state(&suspended_at(at)), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
}

/// AC5: a network change while `Waiting` attempts at once, once per change.
#[test]
fn network_changed_in_waiting_attempts_now_once() {
    let mut r = Run::new();
    r.drop_net();
    let (n, d) = r.waiting();
    assert!(d > Duration::ZERO);
    let effects = r.feed(Input::NetworkChanged);
    assert_eq!(attempt_of(&effects), Some((n, Auth::CookieFirst)));
    assert_eq!(r.feed(Input::NetworkChanged), vec![]);
    // Nothing in `Idle`.
    let mut i = Run::new();
    assert_eq!(i.feed(Input::NetworkChanged), vec![]);
}

/// AC6: no network → `Offline` (no deadline, no attempt); 12 min later back → attempt at once,
/// no give-up.
#[test]
fn offline_pauses_budget_and_attempts_on_back() {
    let mut r = Run::new();
    r.drop_net();
    r.advance(Duration::from_secs(1));
    assert_eq!(r.feed(Input::NetworkLost), vec![]);
    assert_eq!(
        r.policy.state(),
        &State::Offline {
            profile_id: p(),
            attempt: 1
        }
    );
    assert_eq!(r.policy.deadline(), None);
    assert_eq!(
        r.policy.view(),
        Some(ReconnectView::Offline {
            profile_id: p(),
            attempt: 1
        })
    );
    r.advance(Duration::from_mins(12));
    assert_eq!(r.tick(), vec![]);
    let effects = r.feed(Input::NetworkBack);
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
}

/// AC6 boundaries: the budget age excludes the offline time: 599 s → a failure waits; 600 s →
/// gave up.
#[test]
fn offline_budget_boundaries() {
    for (online_secs, gave_up) in [(599, false), (600, true)] {
        let mut r = Run::new();
        r.drop_net();
        r.advance(Duration::from_secs(100));
        r.feed(Input::NetworkLost);
        r.advance(Duration::from_secs(3600));
        r.feed(Input::NetworkBack);
        r.advance(Duration::from_secs(online_secs - 100));
        r.fail_current();
        assert_eq!(
            matches!(
                r.policy.state(),
                State::GaveUp {
                    reason: GiveUpReason::BudgetExceeded,
                    ..
                }
            ),
            gave_up,
            "{online_secs}: {:?}",
            r.policy.state()
        );
    }
    // A failure while offline goes to `Offline`, not `Waiting`.
    let mut r = Run::new();
    r.drop_net();
    let id = r.fire();
    r.feed(Input::NetworkLost);
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Failed(FailKind::Unreachable),
    });
    assert_eq!(
        r.policy.state(),
        &State::Offline {
            profile_id: p(),
            attempt: 2
        }
    );
}

/// §8: wake with no network → `Offline{p, 1}`, no attempt; back → attempt.
#[test]
fn wake_offline_waits_for_network_back() {
    let mut r = Run::new();
    asleep_suspended(&mut r);
    r.feed(Input::NetworkLost);
    assert_eq!(r.feed(Input::Wake), vec![]);
    assert_eq!(
        r.policy.state(),
        &State::Offline {
            profile_id: p(),
            attempt: 1
        }
    );
    r.advance(Duration::from_secs(20));
    assert_eq!(attempts(&r.feed(Input::NetworkBack)), 1);
}

/// T-F1g: network-triggered attempts keep the password once the run saw `CookieRejected`.
#[test]
fn network_attempts_keep_password_after_cookie_rejected() {
    for back in [false, true] {
        let mut r = Run::new();
        r.state(&connected(p()));
        let at = r.wall;
        let effects = r.state(&exited(p(), ExitReason::CookieRejected, at, true));
        assert_eq!(attempt_of(&effects), Some((1, Auth::Password)));
        r.fail_current();
        let effects = if back {
            r.feed(Input::NetworkLost);
            r.feed(Input::NetworkBack)
        } else {
            r.feed(Input::NetworkChanged)
        };
        assert_eq!(
            attempt_of(&effects),
            Some((2, Auth::Password)),
            "back {back}"
        );
    }
    let mut r = Run::new();
    r.drop_net();
    let effects = r.feed(Input::NetworkChanged);
    assert_eq!(attempt_of(&effects), Some((1, Auth::CookieFirst)));
}

/// AC7: transitions log kinds only (the new reasons included).
#[test]
fn sleep_and_network_reasons_have_kinds() {
    for (why, kind) in [
        (Why::Sleep, "sleep"),
        (Why::Wake, "wake"),
        (Why::Suspended, "suspended"),
        (Why::Resuming, "resuming"),
        (Why::NetworkChanged, "network_changed"),
        (Why::NetworkLost, "network_lost"),
        (Why::NetworkBack, "network_back"),
    ] {
        assert_eq!(why.kind(), kind);
    }
    for (state, kind) in [
        (State::Suspended { profile_id: p() }, "Suspended"),
        (State::Resuming { profile_id: p() }, "Resuming"),
        (
            State::Offline {
                profile_id: p(),
                attempt: 2,
            },
            "Offline",
        ),
    ] {
        assert_eq!(state.kind(), kind);
    }
}
