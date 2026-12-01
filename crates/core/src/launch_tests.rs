//! Task 022 T10–T13, T11b: the launch rule.

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::{ExitKind, ExitReason};

fn id(n: u8) -> ProfileId {
    ProfileId::parse(&format!("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa{n}")).unwrap()
}

fn exited() -> TunnelState {
    TunnelState::Exited {
        profile_id: id(1),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at: 0,
        was_connected: true,
    }
}

/// Every `TunnelState` kind, with whether it shows a Tunnel running.
fn first_states() -> Vec<(TunnelState, bool)> {
    vec![
        (TunnelState::Idle {}, false),
        (exited(), false),
        (TunnelState::Connecting { profile_id: id(1) }, true),
        (
            TunnelState::Connected {
                profile_id: id(2),
                ip: "10.0.0.1".parse().unwrap(),
                since: 0,
            },
            true,
        ),
        (TunnelState::AwaitingOtp { profile_id: id(1) }, true),
        (TunnelState::Disconnecting {}, true),
        (
            TunnelState::Suspended {
                profile_id: id(1),
                at: 0,
            },
            false,
        ),
    ]
}

/// T10: on/off × default set/unset/unknown × each first state × policy active/idle.
#[test]
fn launch_rule_table() {
    let start = Instant::now();
    let now = start + Duration::from_secs(1);
    let settings = [
        (AppSettings::default(), Some(Skip::NoDefault)),
        (AppSettings::new(id(1), false), Some(Skip::Off)),
        (AppSettings::new(id(9), true), Some(Skip::DefaultUnknown)),
        (AppSettings::new(id(9), false), Some(Skip::Off)),
        (AppSettings::new(id(1), true), None),
    ];
    for (s, build_skip) in settings {
        for (first, running) in first_states() {
            for policy_active in [false, true] {
                let (mut rule, skip) = LaunchRule::new(&s, [id(1), id(2)], start);
                assert_eq!(skip, build_skip, "{s:?}");
                let d1 = rule.on_first_state(&first, now);
                let d2 = rule.on_policy(policy_active, Instant::now());
                let want = match (build_skip, running, policy_active) {
                    (Some(_), _, _) => (Decision::Nothing, Decision::Nothing),
                    (None, true, _) => (Decision::Skip(Skip::TunnelRunning), Decision::Nothing),
                    (None, false, true) => {
                        (Decision::Nothing, Decision::Skip(Skip::PolicyResuming))
                    }
                    (None, false, false) => (Decision::Nothing, Decision::Connect(id(1))),
                };
                assert_eq!((d1, d2), want, "{s:?} {first:?} {policy_active}");
                assert!(rule.is_done());
                assert_eq!(rule.deadline(), None);
            }
        }
    }
}

/// T11: the first state at the deadline counts; 1 ns later it is late.
#[test]
fn helper_late_both_sides() {
    let start = Instant::now();
    let on = AppSettings::new(id(1), true);
    let (mut rule, _) = LaunchRule::new(&on, [id(1)], start);
    assert_eq!(rule.deadline(), Some(start + LAUNCH_DEADLINE));
    assert_eq!(
        rule.on_first_state(&TunnelState::Idle {}, start + LAUNCH_DEADLINE),
        Decision::Nothing
    );
    assert!(!rule.is_done());

    let (mut rule, _) = LaunchRule::new(&on, [id(1)], start);
    assert_eq!(
        rule.on_first_state(
            &TunnelState::Idle {},
            start + LAUNCH_DEADLINE + Duration::from_nanos(1)
        ),
        Decision::Skip(Skip::HelperLate)
    );

    let (mut rule, _) = LaunchRule::new(&on, [id(1)], start);
    assert_eq!(
        rule.on_tick(
            (start + LAUNCH_DEADLINE)
                .checked_sub(Duration::from_millis(1))
                .unwrap()
        ),
        Decision::Nothing
    );
    assert_eq!(
        rule.on_tick(start + LAUNCH_DEADLINE),
        Decision::Skip(Skip::HelperLate)
    );
    assert_eq!(
        rule.on_first_state(&TunnelState::Idle {}, start + LAUNCH_DEADLINE),
        Decision::Nothing
    );
    assert_eq!(rule.on_policy(false, Instant::now()), Decision::Nothing);
}

/// T11b: a verdict that never comes, or comes late, gives no connect.
#[test]
fn verdict_after_deadline_is_dropped() {
    let start = Instant::now();
    let (mut rule, _) = LaunchRule::new(&AppSettings::new(id(1), true), [id(1)], start);
    assert_eq!(
        rule.on_policy(false, Instant::now()),
        Decision::Nothing,
        "WaitingFirst ignores a verdict"
    );
    assert_eq!(rule.deadline(), Some(start + LAUNCH_DEADLINE));
    rule.on_first_state(&TunnelState::Idle {}, start + Duration::from_secs(10));
    assert_eq!(rule.deadline(), Some(start + LAUNCH_DEADLINE));
    assert_eq!(
        rule.on_first_state(&TunnelState::Idle {}, start + Duration::from_secs(11)),
        Decision::Nothing,
        "a re-sent first state changes nothing"
    );
    assert_eq!(
        rule.on_tick(
            (start + LAUNCH_DEADLINE)
                .checked_sub(Duration::from_millis(1))
                .unwrap()
        ),
        Decision::Nothing
    );
    assert_eq!(
        rule.on_tick(start + LAUNCH_DEADLINE),
        Decision::Skip(Skip::HelperLate)
    );
    assert_eq!(rule.on_policy(false, Instant::now()), Decision::Nothing);
}

/// T12 (G2): once done, every input decides nothing; at most one `Connect`.
#[test]
fn done_ignores_every_input() {
    let start = Instant::now();
    let (mut rule, _) = LaunchRule::new(&AppSettings::new(id(1), true), [id(1)], start);
    rule.on_first_state(&TunnelState::Idle {}, start);
    assert_eq!(
        rule.on_policy(false, Instant::now()),
        Decision::Connect(id(1))
    );
    for (first, _) in first_states() {
        assert_eq!(rule.on_first_state(&first, start), Decision::Nothing);
    }
    for active in [false, true] {
        assert_eq!(rule.on_policy(active, Instant::now()), Decision::Nothing);
    }
    assert_eq!(rule.on_tick(start + LAUNCH_DEADLINE * 2), Decision::Nothing);
}

/// T13: a dangling Default Profile is unset.
#[test]
fn dangling_default_is_unset() {
    let (mut rule, skip) = LaunchRule::new(
        &AppSettings::new(id(3), true),
        [id(1), id(2)],
        Instant::now(),
    );
    assert_eq!(skip, Some(Skip::DefaultUnknown));
    rule.on_first_state(&TunnelState::Idle {}, Instant::now());
    assert_eq!(rule.on_policy(false, Instant::now()), Decision::Nothing);
    let (_, skip) = LaunchRule::new(&AppSettings::new(id(3), true), [], Instant::now());
    assert_eq!(skip, Some(Skip::DefaultUnknown));
}

/// Each skip has its own tag.
#[test]
fn skip_tags_are_distinct() {
    let all = [
        Skip::Off,
        Skip::NoDefault,
        Skip::DefaultUnknown,
        Skip::TunnelRunning,
        Skip::PolicyResuming,
        Skip::HelperLate,
        Skip::SettingsChanged,
        Skip::NotIdle,
        Skip::Trusted,
        Skip::TrustLate,
    ];
    let mut tags: Vec<_> = all.iter().map(|s| s.tag()).collect();
    tags.sort_unstable();
    tags.dedup();
    assert_eq!(tags.len(), all.len());
}

/// Task 023 T10: the Trusted network rows of the launch rule, both sides of the wait's deadline.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per case of the table")]
fn trust_rows() {
    use crate::trust::{Ssid, TrustedList};
    let start = Instant::now();
    let now = start + Duration::from_secs(1);
    let ms = Duration::from_millis(1);
    let listed = AppSettings::new(id(1), true)
        .with_trusted(TrustedList::new(vec![Ssid::parse("Home").unwrap()]).unwrap());

    // An empty list never waits: the trust is known false from `new`.
    let (mut rule, _) = LaunchRule::new(&AppSettings::new(id(1), true), [id(1)], start);
    rule.on_first_state(&TunnelState::Idle {}, now);
    assert_eq!(rule.on_policy(false, now), Decision::Connect(id(1)));

    // A trust verdict before the policy's is kept.
    for (on, want) in [
        (false, Decision::Connect(id(1))),
        (true, Decision::Skip(Skip::Trusted)),
    ] {
        let (mut rule, _) = LaunchRule::new(&listed, [id(1)], start);
        assert_eq!(rule.on_trust(on, start), Decision::Nothing);
        rule.on_first_state(&TunnelState::Idle {}, now);
        assert_eq!(rule.on_policy(false, now), want);
        assert!(rule.is_done());
    }

    // Unknown at the verdict: `WaitingTrust` until now + LAUNCH_TRUST_WAIT.
    let wait = |rule: &mut LaunchRule| {
        rule.on_first_state(&TunnelState::Idle {}, now);
        assert_eq!(rule.on_policy(false, now), Decision::Nothing);
        assert_eq!(rule.deadline(), Some(now + LAUNCH_TRUST_WAIT));
    };
    let d = now + LAUNCH_TRUST_WAIT;
    for (on, at, want) in [
        (false, d.checked_sub(ms).unwrap(), Decision::Connect(id(1))),
        (
            true,
            d.checked_sub(ms).unwrap(),
            Decision::Skip(Skip::Trusted),
        ),
        (false, d, Decision::Skip(Skip::TrustLate)),
        (true, d, Decision::Skip(Skip::TrustLate)),
    ] {
        let (mut rule, _) = LaunchRule::new(&listed, [id(1)], start);
        wait(&mut rule);
        assert_eq!(rule.on_trust(on, at), want, "{on} {at:?}");
        assert!(rule.is_done());
    }
    // A tick just before the deadline does nothing; at it, `TrustLate`.
    let (mut rule, _) = LaunchRule::new(&listed, [id(1)], start);
    wait(&mut rule);
    assert_eq!(rule.on_tick(d.checked_sub(ms).unwrap()), Decision::Nothing);
    assert_eq!(rule.on_tick(d), Decision::Skip(Skip::TrustLate));

    // The start deadline wins when it is earlier.
    let late = (start + LAUNCH_DEADLINE)
        .checked_sub(Duration::from_secs(1))
        .unwrap();
    let (mut rule, _) = LaunchRule::new(&listed, [id(1)], start);
    rule.on_first_state(&TunnelState::Idle {}, late);
    assert_eq!(rule.on_policy(false, late), Decision::Nothing);
    assert_eq!(rule.deadline(), Some(start + LAUNCH_DEADLINE));

    // A policy that resumes still skips, whatever the trust.
    let (mut rule, _) = LaunchRule::new(&listed, [id(1)], start);
    rule.on_first_state(&TunnelState::Idle {}, now);
    assert_eq!(
        rule.on_policy(true, now),
        Decision::Skip(Skip::PolicyResuming)
    );
    // A done rule ignores trust.
    assert_eq!(rule.on_trust(false, now), Decision::Nothing);
    assert_eq!(Skip::Trusted.tag(), "trusted_network");
    assert_eq!(Skip::TrustLate.tag(), "trust_late");
}
