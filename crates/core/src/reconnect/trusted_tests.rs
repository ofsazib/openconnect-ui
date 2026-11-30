//! Task 023 T11–T13, T42: the Trusted network rows and the clamp (`023-log-plan.md`, PF2).

use super::*;

const ON: Input<'static> = Input::TrustedNetwork { on: true };
const OFF: Input<'static> = Input::TrustedNetwork { on: false };

fn kept(effects: &[Effect]) -> bool {
    effects
        .iter()
        .all(|e| matches!(e, Effect::CancelAttempt(_) | Effect::RememberCancel(_)))
}

fn suspended(at: u64) -> TunnelState {
    TunnelState::Suspended {
        profile_id: p(),
        at,
    }
}

/// Drives `r` into `kind`; the policy's state kind afterwards is `kind`.
fn into(r: &mut Run, kind: &str) {
    match kind {
        "Waiting" => {
            r.drop_net();
        }
        "Attempting" => {
            r.drop_net();
            r.fire();
        }
        "Suspended" => {
            r.state(&connected(p()));
            r.feed(Input::Sleep);
        }
        "Resuming" => {
            r.state(&connected(p()));
            r.feed(Input::Sleep);
            r.state(&TunnelState::Disconnecting {});
            r.feed(Input::Wake);
        }
        "Offline" => {
            r.drop_net();
            r.feed(Input::NetworkLost);
        }
        "GaveUp" => {
            r.state(&connected(p()));
            let at = r.wall;
            r.state(&exited(p(), ExitReason::AuthFailed, at, true));
        }
        other => panic!("{other}"),
    }
    assert_eq!(r.policy.state().kind(), kind);
}

/// T11 (D7): `TrustedNetwork{on: true}` from every run state and `GaveUp` → `Idle`;
/// `Attempting` cancels its attempt; `on: false` changes no state.
#[test]
fn rows() {
    for kind in [
        "Waiting",
        "Attempting",
        "Suspended",
        "Resuming",
        "Offline",
        "GaveUp",
    ] {
        let mut r = Run::new();
        into(&mut r, kind);
        let want = match r.policy.state() {
            State::Attempting { id, .. } => vec![Effect::CancelAttempt(*id)],
            _ => vec![],
        };
        assert_eq!(r.feed(ON), want, "{kind}");
        assert_eq!(r.policy.state(), &State::Idle, "{kind}");
        assert_eq!(r.policy.view(), None);

        let mut r = Run::new();
        into(&mut r, kind);
        let before = r.policy.state().clone();
        assert_eq!(r.feed(OFF), vec![], "{kind}");
        assert_eq!(r.policy.state(), &before);
    }
    let mut r = Run::new();
    assert_eq!(r.feed(ON), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
}

/// T13: a suspended run doesn't resume on wake while trusted.
#[test]
fn wake_does_not_resume() {
    let mut r = Run::new();
    r.state(&connected(p()));
    r.feed(ON);
    assert_eq!(r.feed(Input::Sleep), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    r.state(&TunnelState::Disconnecting {});
    let at = r.wall;
    assert_eq!(r.state(&suspended(at)), vec![]);
    assert_eq!(r.feed(Input::Wake), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    // Untrusted again: the same shape resumes.
    let mut r = Run::new();
    r.state(&connected(p()));
    r.feed(Input::Sleep);
    r.state(&TunnelState::Disconnecting {});
    let at = r.wall;
    r.state(&suspended(at));
    assert!(matches!(
        r.feed(Input::Wake).as_slice(),
        [Effect::Attempt { .. }]
    ));
}

/// T14 at the core: a drop on a trusted network starts no run; after `on: false` the next
/// drop does.
#[test]
fn drop_while_trusted_then_untrusted() {
    let mut r = Run::new();
    r.feed(ON);
    assert_eq!(r.drop_net(), vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    r.advance(Duration::from_secs(5));
    assert_eq!(r.tick(), vec![]);
    r.feed(OFF);
    assert_eq!(r.policy.state(), &State::Idle);
    r.advance(Duration::from_secs(1));
    r.drop_net();
    assert_eq!(r.policy.state().kind(), "Waiting");
}

/// T42 (F2): a step that would give up on `AuthFailed` while trusted stays `Idle`, with no
/// effect, no notice and no view.
#[test]
fn clamped_give_up_no_notice() {
    let mut r = Run::new();
    r.feed(ON);
    r.state(&connected(p()));
    let before = r.policy.state().clone();
    let at = r.wall;
    let s = exited(p(), ExitReason::AuthFailed, at, true);
    let input = Input::State {
        state: &s,
        known: true,
        first: false,
    };
    let effects = r.feed(input);
    assert_eq!(effects, vec![]);
    assert_eq!(r.policy.state(), &State::Idle);
    assert_eq!(r.policy.view(), None);
    let mut watch = crate::notify::Watch::new();
    assert_eq!(watch.step(input, &before, r.policy.state()), None);
    assert_eq!(watch.step(ON, &State::Idle, &State::Idle), None);
}

/// One input of the clamp's generator; an exhaustive `match` over [`Input`] below builds each.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Connected,
    Connecting,
    Drop,
    AuthDrop,
    Idle,
    Disconnecting,
    Suspended,
    AwaitingOtp,
    UserConnect,
    UserDisconnect,
    Quit,
    Cancel,
    Tick,
    Gone,
    Sleep,
    Wake,
    Changed,
    Lost,
    Back,
    OtpCancelled,
    Outcome,
    Advance,
}

const KINDS: [Kind; 22] = [
    Kind::Connected,
    Kind::Connecting,
    Kind::Drop,
    Kind::AuthDrop,
    Kind::Idle,
    Kind::Disconnecting,
    Kind::Suspended,
    Kind::AwaitingOtp,
    Kind::UserConnect,
    Kind::UserDisconnect,
    Kind::Quit,
    Kind::Cancel,
    Kind::Tick,
    Kind::Gone,
    Kind::Sleep,
    Kind::Wake,
    Kind::Changed,
    Kind::Lost,
    Kind::Back,
    Kind::OtpCancelled,
    Kind::Outcome,
    Kind::Advance,
];

/// Every `Input` variant has a `Kind` here: adding a variant fails this `match` (no `_`).
const fn covered(input: &Input<'_>) -> bool {
    match input {
        Input::State { .. }
        | Input::UserConnect
        | Input::UserDisconnect
        | Input::Quit
        | Input::Cancel
        | Input::Tick
        | Input::ProfileGone(_)
        | Input::Sleep
        | Input::Wake
        | Input::NetworkChanged
        | Input::NetworkLost
        | Input::NetworkBack
        | Input::OtpCancelled
        | Input::Outcome { .. } => true,
        Input::TrustedNetwork { .. } => false,
    }
}

fn apply(r: &mut Run, k: Kind, n: u64) -> Vec<Effect> {
    let at = r.wall;
    let st = match k {
        Kind::Connected => Some(connected(p())),
        Kind::Connecting => Some(TunnelState::Connecting { profile_id: p() }),
        Kind::Drop => Some(exited(p(), net(), at, true)),
        Kind::AuthDrop => Some(exited(p(), ExitReason::AuthFailed, at, true)),
        Kind::Idle => Some(TunnelState::Idle {}),
        Kind::Disconnecting => Some(TunnelState::Disconnecting {}),
        Kind::Suspended => Some(suspended(at)),
        Kind::AwaitingOtp => Some(TunnelState::AwaitingOtp { profile_id: p() }),
        _ => None,
    };
    if let Some(s) = st {
        let input = Input::State {
            state: &s,
            known: true,
            first: n == 0,
        };
        assert!(covered(&input));
        return r.feed(input);
    }
    let input = match k {
        Kind::UserConnect => Input::UserConnect,
        Kind::UserDisconnect => Input::UserDisconnect,
        Kind::Quit => Input::Quit,
        Kind::Cancel => Input::Cancel,
        Kind::Tick => Input::Tick,
        Kind::Gone => Input::ProfileGone(p()),
        Kind::Sleep => Input::Sleep,
        Kind::Wake => Input::Wake,
        Kind::Changed => Input::NetworkChanged,
        Kind::Lost => Input::NetworkLost,
        Kind::Back => Input::NetworkBack,
        Kind::OtpCancelled => Input::OtpCancelled,
        Kind::Outcome => Input::Outcome {
            id: AttemptId::for_test(n),
            outcome: AttemptOutcome::Sent,
        },
        Kind::Advance => {
            r.advance(Duration::from_secs(n % 70));
            Input::Tick
        }
        _ => return vec![],
    };
    assert!(covered(&input));
    r.feed(input)
}

proptest! {
    /// T12 (G4, PF2): after `on: true`, any sequence of every input kind keeps the policy
    /// `Idle` with effects in {`CancelAttempt`, `RememberCancel`}; after `on: false` a drop
    /// starts a run again.
    #[test]
    fn proptest_clamp(
        before in proptest::collection::vec((0..KINDS.len(), 0u64..100), 0..20),
        during in proptest::collection::vec((0..KINDS.len(), 0u64..100), 1..60),
    ) {
        let mut r = Run::new();
        for (i, n) in before {
            apply(&mut r, KINDS[i], n);
        }
        let fx = r.feed(ON);
        prop_assert!(kept(&fx), "{fx:?}");
        prop_assert_eq!(r.policy.state(), &State::Idle);
        for (i, n) in during {
            let fx = apply(&mut r, KINDS[i], n);
            prop_assert!(kept(&fx), "{:?} → {fx:?}", KINDS[i]);
            prop_assert_eq!(r.policy.state(), &State::Idle, "{:?}", KINDS[i]);
            prop_assert_eq!(r.policy.view(), None);
        }
        r.feed(OFF);
        r.feed(Input::UserConnect);
        r.advance(Duration::from_secs(1));
        r.drop_net();
        prop_assert!(
            matches!(r.policy.state().kind(), "Waiting" | "Offline"),
            "{:?}",
            r.policy.state()
        );
    }
}
