//! Task 015 core tests (`015-log-plan.md`): T1 / T22 (tables R, W and N), T2, T4, T6, T8a,
//! T9 (table G), T11, T12, T12b, T14, T20, T21, T28 (table C), and the armed-after-refusal case.

use std::net::IpAddr;
use std::time::Instant;

use super::*;
use crate::ipc::{ExitKind, ExitReason, TunnelState};
use crate::profile::{Fingerprint, Profile, ProfileFields, ProfileId, ProfileInput, ProfileName};
use crate::reconnect::{
    AttemptId, AttemptOutcome, Auth, Effect, Factor, FailKind, GiveUpReason, Input, MAX_FAILURES,
    Policy, RandomSource, State,
};
use crate::ui_model::{ConnectOutcome, HELPER_DOWN_TEXT, Notice as UiNotice, reason_text};

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const Q: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const W: u64 = 1_800_000_000;

fn p() -> ProfileId {
    ProfileId::parse(P).unwrap()
}

fn q() -> ProfileId {
    ProfileId::parse(Q).unwrap()
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn work() -> ProfileName {
    ProfileName::try_from("Work").unwrap()
}

fn net() -> ExitReason {
    ExitReason::Exited {
        code_or_signal: ExitKind::Code(1),
    }
}

fn exited(id: ProfileId, reason: ExitReason, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id,
        reason,
        at: W,
        was_connected,
    }
}

fn connected(id: ProfileId, addr: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id,
        ip: ip(addr),
        since: W,
    }
}

fn connecting(id: ProfileId) -> TunnelState {
    TunnelState::Connecting { profile_id: id }
}

fn suspended(id: ProfileId) -> TunnelState {
    TunnelState::Suspended {
        profile_id: id,
        at: W,
    }
}

fn st(state: &TunnelState) -> Input<'_> {
    Input::State {
        state,
        known: true,
        first: false,
    }
}

fn waiting(id: ProfileId) -> State {
    State::Waiting {
        profile_id: id,
        attempt: 2,
        until: Instant::now(),
    }
}

fn attempting(id: ProfileId) -> State {
    State::Attempting {
        profile_id: id,
        attempt: 2,
        auth: Auth::CookieFirst,
        id: AttemptId::for_test(7),
        sent: true,
    }
}

fn offline(id: ProfileId) -> State {
    State::Offline {
        profile_id: id,
        attempt: 1,
    }
}

fn gave_up(reason: GiveUpReason) -> State {
    State::GaveUp {
        reason,
        attempts: 3,
    }
}

fn outcome(o: AttemptOutcome) -> Input<'static> {
    Input::Outcome {
        id: AttemptId::for_test(7),
        outcome: o,
    }
}

/// A watch with a user connect of `id` bound.
fn bound(id: ProfileId) -> Watch {
    let mut w = Watch::new();
    w.step(Input::UserConnect, &State::Idle, &State::Idle);
    w.step(st(&connecting(id)), &State::Idle, &State::Idle);
    w
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "a row's expected value is an Option"
)]
fn lost(id: ProfileId) -> Option<Event> {
    Some(Event::Lost { profile_id: id })
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "a row's expected value is an Option"
)]
fn failed(id: ProfileId, reason: &'static str, text: &'static str) -> Option<Event> {
    Some(Event::Failed {
        profile_id: id,
        reason,
        text,
    })
}

/// A table row: name, watch, input, policy before, policy after, expected event.
type Row = (&'static str, Watch, In, State, State, Option<Event>);

/// A table row's input: a Tunnel state, the first state since start, or another input.
enum In {
    S(TunnelState),
    First(TunnelState),
    I(Input<'static>),
}

/// T1, T22: one row per table R row, per "nothing for" case and per table N row: the event of
/// one step from a given watch.
#[test]
#[allow(clippy::too_many_lines, reason = "one table: a row per case")]
fn rule_table() {
    let idle = State::Idle;
    let cases: Vec<Row> = vec![
        // R1: a drop starts the policy.
        (
            "R1 drop → Waiting",
            Watch::new(),
            In::S(exited(p(), net(), true)),
            idle.clone(),
            waiting(p()),
            lost(p()),
        ),
        (
            "R1 drop → Attempting (cookie rejected)",
            Watch::new(),
            In::S(exited(p(), ExitReason::CookieRejected, true)),
            idle.clone(),
            attempting(p()),
            lost(p()),
        ),
        (
            "R1 drop from GaveUp",
            Watch::new(),
            In::S(exited(p(), net(), true)),
            gave_up(GiveUpReason::TooManyFailures),
            waiting(p()),
            lost(p()),
        ),
        (
            "N2 drop while offline → Offline",
            Watch::new(),
            In::S(exited(p(), net(), true)),
            idle.clone(),
            offline(p()),
            lost(p()),
        ),
        (
            "drop the policy does not start (user stopped)",
            Watch::new(),
            In::S(exited(p(), net(), true)),
            idle.clone(),
            idle.clone(),
            None,
        ),
        // R2: give-up.
        (
            "R2 give-up from Attempting",
            Watch::new(),
            In::I(outcome(AttemptOutcome::NoPassword)),
            attempting(p()),
            gave_up(GiveUpReason::NoPassword),
            failed(p(), "NoPassword", "no saved password"),
        ),
        (
            "R2 give-up at once from Idle",
            Watch::new(),
            In::S(exited(p(), ExitReason::AuthFailed, true)),
            idle.clone(),
            gave_up(GiveUpReason::AuthFailed),
            failed(p(), "AuthFailed", "authentication failed"),
        ),
        (
            "R2 re-sent state while GaveUp",
            Watch::new(),
            In::S(exited(p(), net(), true)),
            gave_up(GiveUpReason::AuthFailed),
            gave_up(GiveUpReason::AuthFailed),
            None,
        ),
        (
            "R2 Tick while GaveUp",
            Watch::new(),
            In::I(Input::Tick),
            gave_up(GiveUpReason::AuthFailed),
            gave_up(GiveUpReason::AuthFailed),
            None,
        ),
        (
            "N11 Resuming budget",
            Watch::new(),
            In::I(Input::Tick),
            State::Resuming { profile_id: p() },
            gave_up(GiveUpReason::BudgetExceeded),
            failed(p(), "BudgetExceeded", "reconnect timed out"),
        ),
        // R3: the run reaches Connected.
        (
            "R3 Attempting → Connected",
            Watch::new(),
            In::S(connected(p(), "10.0.0.2")),
            attempting(p()),
            idle.clone(),
            Some(Event::Reconnected {
                profile_id: p(),
                ip: ip("10.0.0.2"),
            }),
        ),
        (
            "R3 Waiting → Connected",
            Watch::new(),
            In::S(connected(p(), "10.0.0.2")),
            waiting(p()),
            idle.clone(),
            Some(Event::Reconnected {
                profile_id: p(),
                ip: ip("10.0.0.2"),
            }),
        ),
        (
            "P8 another Profile's Connected during a run",
            Watch::new(),
            In::S(connected(q(), "10.0.0.2")),
            attempting(p()),
            idle.clone(),
            None,
        ),
        // R4: the user connect reaches Connected.
        (
            "R4 user Connected",
            bound(p()),
            In::S(connected(p(), "10.0.0.3")),
            idle.clone(),
            idle.clone(),
            Some(Event::Connected {
                profile_id: p(),
                ip: ip("10.0.0.3"),
            }),
        ),
        (
            "R4 another Profile's Connected",
            bound(p()),
            In::S(connected(q(), "10.0.0.3")),
            idle.clone(),
            idle.clone(),
            None,
        ),
        (
            "T18 first state Connected (nothing armed)",
            Watch::new(),
            In::First(connected(p(), "10.0.0.3")),
            idle.clone(),
            idle.clone(),
            None,
        ),
        // R5: the user connect's Tunnel ends before Connected.
        (
            "R5 user connect fails",
            bound(p()),
            In::S(exited(p(), ExitReason::AuthFailed, false)),
            idle.clone(),
            idle.clone(),
            failed(p(), "AuthFailed", "authentication failed"),
        ),
        (
            "R5 not for a retry",
            Watch::new(),
            In::S(exited(p(), net(), false)),
            attempting(p()),
            waiting(p()),
            None,
        ),
        // Nothing for a user Disconnect.
        (
            "Disconnect from Waiting",
            Watch::new(),
            In::I(Input::UserDisconnect),
            waiting(p()),
            idle.clone(),
            None,
        ),
        (
            "Disconnect from Attempting",
            Watch::new(),
            In::I(Input::UserDisconnect),
            attempting(p()),
            idle.clone(),
            None,
        ),
        (
            "Disconnecting state",
            Watch::new(),
            In::S(TunnelState::Disconnecting {}),
            idle.clone(),
            idle.clone(),
            None,
        ),
        (
            "Idle state after a Disconnect",
            bound(p()),
            In::S(TunnelState::Idle {}),
            idle.clone(),
            idle.clone(),
            None,
        ),
        // Nothing for the sleep pause.
        (
            "Sleep from Idle (Connected)",
            Watch::new(),
            In::I(Input::Sleep),
            idle.clone(),
            State::Suspended { profile_id: p() },
            None,
        ),
        (
            "Sleep from Waiting",
            Watch::new(),
            In::I(Input::Sleep),
            waiting(p()),
            State::Suspended { profile_id: p() },
            None,
        ),
        (
            "Sleep from Attempting",
            Watch::new(),
            In::I(Input::Sleep),
            attempting(p()),
            State::Suspended { profile_id: p() },
            None,
        ),
        (
            "Suspended state asleep",
            Watch::new(),
            In::S(suspended(p())),
            State::Suspended { profile_id: p() },
            State::Suspended { profile_id: p() },
            None,
        ),
        (
            "Suspended state awake (wake run)",
            Watch::new(),
            In::S(suspended(p())),
            idle.clone(),
            attempting(p()),
            None,
        ),
        (
            "Wake → wake run",
            Watch::new(),
            In::I(Input::Wake),
            State::Suspended { profile_id: p() },
            attempting(p()),
            None,
        ),
        (
            "D3 wake run reaches Connected",
            Watch::new(),
            In::S(connected(p(), "10.0.0.4")),
            attempting(p()),
            idle.clone(),
            Some(Event::Reconnected {
                profile_id: p(),
                ip: ip("10.0.0.4"),
            }),
        ),
        // Nothing for each retry attempt.
        (
            "Tick → Attempting",
            Watch::new(),
            In::I(Input::Tick),
            waiting(p()),
            attempting(p()),
            None,
        ),
        (
            "Outcome Failed → Waiting",
            Watch::new(),
            In::I(outcome(AttemptOutcome::Failed(FailKind::Unreachable))),
            attempting(p()),
            waiting(p()),
            None,
        ),
        (
            "Idle state in Attempting",
            Watch::new(),
            In::S(TunnelState::Idle {}),
            attempting(p()),
            waiting(p()),
            None,
        ),
        // Nothing for Connecting.
        (
            "user Connecting",
            Watch::new(),
            In::S(connecting(p())),
            idle.clone(),
            idle.clone(),
            None,
        ),
        (
            "policy Connecting",
            Watch::new(),
            In::S(connecting(p())),
            attempting(p()),
            attempting(p()),
            None,
        ),
        // Table N: 014's network path.
        (
            "N1 NetworkLost while Connected",
            Watch::new(),
            In::I(Input::NetworkLost),
            idle.clone(),
            idle.clone(),
            None,
        ),
        (
            "N3 NetworkBack",
            Watch::new(),
            In::I(Input::NetworkBack),
            offline(p()),
            attempting(p()),
            None,
        ),
        (
            "N4 Offline run's Connected",
            Watch::new(),
            In::S(connected(p(), "10.0.0.5")),
            attempting(p()),
            idle.clone(),
            Some(Event::Reconnected {
                profile_id: p(),
                ip: ip("10.0.0.5"),
            }),
        ),
        (
            "N5 NetworkChanged (Kick)",
            Watch::new(),
            In::I(Input::NetworkChanged),
            idle.clone(),
            idle.clone(),
            None,
        ),
        (
            "N6 Connected after a Kick",
            Watch::new(),
            In::S(connected(p(), "10.0.0.6")),
            idle.clone(),
            idle.clone(),
            None,
        ),
        (
            "N7 NetworkChanged while Waiting",
            Watch::new(),
            In::I(Input::NetworkChanged),
            waiting(p()),
            attempting(p()),
            None,
        ),
        (
            "N8 NetworkLost while Waiting",
            Watch::new(),
            In::I(Input::NetworkLost),
            waiting(p()),
            offline(p()),
            None,
        ),
        (
            "N9 Disconnect while Offline",
            Watch::new(),
            In::I(Input::UserDisconnect),
            offline(p()),
            idle.clone(),
            None,
        ),
        (
            "N10 Offline run gives up",
            Watch::new(),
            In::I(outcome(AttemptOutcome::Failed(FailKind::Unreachable))),
            attempting(p()),
            gave_up(GiveUpReason::TooManyFailures),
            failed(p(), "TooManyFailures", "reconnect failed"),
        ),
        (
            "N12 Resuming + Exited",
            Watch::new(),
            In::S(exited(p(), net(), true)),
            State::Resuming { profile_id: p() },
            attempting(p()),
            None,
        ),
        (
            "N12 Resuming + Idle",
            Watch::new(),
            In::S(TunnelState::Idle {}),
            State::Resuming { profile_id: p() },
            offline(p()),
            None,
        ),
        // Other inputs.
        (
            "Cancel",
            Watch::new(),
            In::I(Input::Cancel),
            waiting(p()),
            idle.clone(),
            None,
        ),
        (
            "ProfileGone",
            Watch::new(),
            In::I(Input::ProfileGone(p())),
            waiting(p()),
            idle.clone(),
            None,
        ),
        (
            "Quit",
            bound(p()),
            In::I(Input::Quit),
            idle.clone(),
            idle.clone(),
            None,
        ),
    ];
    for (name, mut watch, input, before, after, want) in cases {
        let got = match &input {
            In::S(state) => watch.step(st(state), &before, &after),
            In::First(state) => watch.step(
                Input::State {
                    state,
                    known: true,
                    first: true,
                },
                &before,
                &after,
            ),
            In::I(i) => watch.step(*i, &before, &after),
        };
        assert_eq!(got, want, "{name}");
    }
}

/// Table W: who caused the connect, step by step.
#[test]
fn watch_memory_table() {
    let idle = State::Idle;
    // Connecting while armed and not in a run binds.
    let mut w = Watch::new();
    w.step(Input::UserConnect, &idle, &idle);
    w.step(st(&connecting(p())), &idle, &idle);
    assert_eq!(w, bound(p()));
    // Another Profile's Connecting unbinds.
    let mut w = bound(p());
    w.step(st(&connecting(q())), &idle, &idle);
    assert_eq!(w, Watch::new());
    // The same Profile's Connecting keeps the binding.
    let mut w = bound(p());
    w.step(st(&connecting(p())), &idle, &idle);
    assert_eq!(w, bound(p()));
    // Each state that ends the connect unbinds.
    for s in [
        connected(p(), "10.0.0.1"),
        exited(p(), net(), false),
        TunnelState::Idle {},
        TunnelState::Disconnecting {},
        suspended(p()),
    ] {
        let mut w = bound(p());
        w.step(st(&s), &idle, &idle);
        assert_eq!(w, Watch::new(), "{s:?}");
    }
    // UserDisconnect and Quit disarm.
    for input in [Input::UserDisconnect, Input::Quit] {
        let mut w = Watch::new();
        w.step(Input::UserConnect, &idle, &idle);
        w.step(input, &idle, &idle);
        w.step(st(&connecting(p())), &idle, &idle);
        assert_eq!(w, Watch::new());
    }
    // Other inputs change nothing.
    for input in [
        Input::Tick,
        Input::Sleep,
        Input::Wake,
        Input::Cancel,
        Input::NetworkLost,
    ] {
        let mut w = bound(p());
        w.step(input, &idle, &idle);
        assert_eq!(w, bound(p()));
    }
}

/// T21 (probe P7): a user Connect that never reached `Connecting` does not bind a later
/// `Connecting` of a policy run; the run's `Connected` gives `Reconnected` only.
#[test]
fn armed_does_not_bind_a_run() {
    let mut w = Watch::new();
    w.step(Input::UserConnect, &State::Idle, &State::Idle);
    assert_eq!(
        w.step(st(&connecting(p())), &attempting(p()), &attempting(p())),
        None
    );
    assert_eq!(
        w.step(
            st(&connected(p(), "10.0.0.2")),
            &attempting(p()),
            &State::Idle
        ),
        Some(Event::Reconnected {
            profile_id: p(),
            ip: ip("10.0.0.2")
        })
    );
}

/// Coordinator note 2: a user Connect refused before a Tunnel (`disarm`) followed by a
/// non-user `Connecting` → `Connected` gives no `Connected`; without the disarm it would.
#[test]
fn refused_connect_disarms() {
    let idle = State::Idle;
    let run = |disarm: bool| {
        let mut w = Watch::new();
        w.step(Input::UserConnect, &idle, &idle);
        if disarm {
            w.disarm();
        }
        w.step(st(&connecting(p())), &idle, &idle);
        w.step(st(&connected(p(), "10.0.0.7")), &idle, &idle)
    };
    assert_eq!(run(true), None);
    // Control: the same sequence armed gives `Connected`.
    assert_eq!(
        run(false),
        Some(Event::Connected {
            profile_id: p(),
            ip: ip("10.0.0.7")
        })
    );
}

/// A real policy and a watch, stepped together.
struct Run {
    policy: Policy,
    watch: Watch,
    now: Instant,
    wall: u64,
    events: Vec<Event>,
    attempt: Option<AttemptId>,
}

struct One;

impl RandomSource for One {
    fn factor(&mut self) -> Factor {
        Factor::new(1000).unwrap()
    }
}

impl Run {
    fn new() -> Self {
        Self {
            policy: Policy::new(None),
            watch: Watch::new(),
            now: Instant::now(),
            wall: W,
            events: Vec::new(),
            attempt: None,
        }
    }

    fn feed(&mut self, input: Input<'_>) {
        let before = self.policy.state().clone();
        let effects = self.policy.step(input, self.now, self.wall, &mut One);
        for e in effects {
            if let Effect::Attempt { id, .. } = e {
                self.attempt = Some(id);
            }
        }
        let after = self.policy.state().clone();
        self.events.extend(self.watch.step(input, &before, &after));
    }

    fn state(&mut self, s: &TunnelState) {
        self.feed(st(s));
    }

    /// Advances both clocks to the policy's deadline and ticks.
    fn tick(&mut self) {
        let at = self.policy.deadline().unwrap();
        let d = at.saturating_duration_since(self.now);
        self.now = at;
        self.wall += d.as_secs() + 1;
        self.feed(Input::Tick);
    }

    /// One attempt whose Tunnel ends while connecting.
    fn failed_attempt(&mut self) {
        self.tick();
        let id = self.attempt.unwrap();
        self.feed(Input::Outcome {
            id,
            outcome: AttemptOutcome::Sent,
        });
        self.state(&connecting(p()));
        self.state(&exited(p(), net(), false));
    }
}

/// T2: user connect, drop, 5 failed attempts, recovery: `Connected`, then exactly `lost` and
/// `Reconnected`.
#[test]
fn bad_network_episode_two_notices() {
    let mut r = Run::new();
    r.state(&TunnelState::Idle {});
    r.feed(Input::UserConnect);
    r.state(&connecting(p()));
    r.state(&connected(p(), "10.0.0.1"));
    assert_eq!(
        r.events,
        vec![Event::Connected {
            profile_id: p(),
            ip: ip("10.0.0.1")
        }]
    );
    r.events.clear();
    r.state(&exited(p(), net(), true));
    for _ in 0..5 {
        r.failed_attempt();
    }
    r.tick();
    let id = r.attempt.unwrap();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&connecting(p()));
    r.state(&connected(p(), "10.0.0.9"));
    assert_eq!(
        r.events,
        vec![
            Event::Lost { profile_id: p() },
            Event::Reconnected {
                profile_id: p(),
                ip: ip("10.0.0.9")
            }
        ]
    );
}

/// T4: a give-up per reason kind gives exactly one `Failed` with that reason's text; the real
/// policy's `TooManyFailures` and `AuthFailed` paths too.
#[test]
fn give_up_per_reason_kind() {
    let reasons = [
        GiveUpReason::TooManyFailures,
        GiveUpReason::BudgetExceeded,
        GiveUpReason::AuthFailed,
        GiveUpReason::CertUntrusted,
        GiveUpReason::CertMismatch,
        GiveUpReason::NoPassword,
        GiveUpReason::KeychainLocked,
        GiveUpReason::KeychainDenied,
        GiveUpReason::NoFingerprint,
    ];
    for reason in reasons {
        let mut w = Watch::new();
        let e = w.step(Input::Tick, &attempting(p()), &gave_up(reason));
        assert_eq!(e, failed(p(), reason.kind(), reason.text()), "{reason:?}");
        let n = Notice::render(&e.unwrap(), &work());
        assert_eq!(
            n.title(),
            format!("Couldn't connect to Work: {}", reason.text())
        );
        assert_eq!(n.body(), "");
    }
    // The real policy: 8 failures → one Failed after the Lost; more Ticks add nothing.
    let mut r = Run::new();
    r.state(&connected(p(), "10.0.0.1"));
    r.state(&exited(p(), net(), true));
    for _ in 0..MAX_FAILURES {
        r.failed_attempt();
    }
    for _ in 0..3 {
        r.feed(Input::Tick);
    }
    r.state(&exited(p(), net(), false));
    assert_eq!(
        r.events,
        vec![
            Event::Lost { profile_id: p() },
            Event::Failed {
                profile_id: p(),
                reason: "TooManyFailures",
                text: "reconnect failed"
            }
        ]
    );
    // AuthFailed during an attempt.
    let mut r = Run::new();
    r.state(&connected(p(), "10.0.0.1"));
    r.state(&exited(p(), net(), true));
    r.tick();
    let id = r.attempt.unwrap();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&connecting(p()));
    r.state(&exited(p(), ExitReason::AuthFailed, false));
    assert_eq!(
        r.events,
        vec![
            Event::Lost { profile_id: p() },
            Event::Failed {
                profile_id: p(),
                reason: "AuthFailed",
                text: "authentication failed"
            }
        ]
    );
}

/// T6: a user connect whose Tunnel ends before `Connected`, per exit reason kind: one `Failed`
/// with 009's reason text, no `Lost`.
#[test]
fn user_connect_fails_per_exit_reason() {
    let pin = Fingerprint::try_from(PIN).unwrap();
    for reason in [
        ExitReason::AuthFailed,
        ExitReason::CertUntrusted { pin: pin.clone() },
        ExitReason::CertMismatch { pin: pin.clone() },
        ExitReason::CookieRejected,
        net(),
    ] {
        let mut r = Run::new();
        r.state(&TunnelState::Idle {});
        r.feed(Input::UserConnect);
        r.state(&connecting(p()));
        r.state(&exited(p(), reason.clone(), false));
        assert_eq!(
            r.events,
            vec![Event::Failed {
                profile_id: p(),
                reason: reason.kind(),
                text: reason_text(&reason)
            }],
            "{reason:?}"
        );
    }
}

/// T6 / P6: a user connect through the password prompt after a give-up `AuthFailed` gives
/// `Connected`.
#[test]
fn connect_after_give_up_is_a_user_connect() {
    let mut r = Run::new();
    r.state(&connected(p(), "10.0.0.1"));
    r.state(&exited(p(), ExitReason::AuthFailed, true));
    assert_eq!(r.events.len(), 1);
    r.events.clear();
    r.feed(Input::UserConnect);
    r.state(&connecting(p()));
    r.state(&connected(p(), "10.0.0.2"));
    assert_eq!(
        r.events,
        vec![Event::Connected {
            profile_id: p(),
            ip: ip("10.0.0.2")
        }]
    );
}

/// T8a: notices of one Profile share the identifier and thread id (its id); another Profile's
/// differ.
#[test]
fn notices_of_one_profile_share_identifier() {
    let a = Notice::render(&Event::Lost { profile_id: p() }, &work());
    let b = Notice::render(
        &Event::Reconnected {
            profile_id: p(),
            ip: ip("10.0.0.1"),
        },
        &work(),
    );
    let c = Notice::render(&Event::Lost { profile_id: q() }, &work());
    assert_eq!(a.identifier(), P);
    assert_eq!(b.identifier(), P);
    assert_eq!(a.thread_id(), P);
    assert_eq!(b.thread_id(), P);
    assert_eq!(c.identifier(), Q);
    assert_eq!(c.thread_id(), Q);
}

fn notice(kind: &'static str) -> Notice {
    Notice::render(
        &Event::Failed {
            profile_id: p(),
            reason: kind,
            text: kind,
        },
        &work(),
    )
}

/// T9: every (state, input) pair of table G.
#[test]
fn gate_table() {
    let (a, b) = (notice("a"), notice("b"));
    // Unasked + notice → Asking, RequestAuth.
    let mut g = Gate::new();
    assert_eq!(g.on_notice(a.clone()), vec![GateEffect::RequestAuth]);
    // Asking + notice → the newer replaces the queued one, no effect.
    assert_eq!(g.on_notice(b.clone()), Vec::new());
    // Asking + Granted → Post(latest).
    assert_eq!(
        g.on_answer(AuthAnswer::Granted),
        vec![GateEffect::Post(b.clone())]
    );
    // Granted + notice → Post.
    assert_eq!(g.on_notice(a.clone()), vec![GateEffect::Post(a.clone())]);
    // Granted + answer → unchanged.
    for answer in [
        AuthAnswer::Granted,
        AuthAnswer::Denied,
        AuthAnswer::Unavailable,
        AuthAnswer::Error,
    ] {
        assert_eq!(g.on_answer(answer), Vec::new());
        assert_eq!(g.on_notice(a.clone()), vec![GateEffect::Post(a.clone())]);
    }
    // Asking + a refusing answer → Off, LogOff once; then no post and no effect.
    for answer in [
        AuthAnswer::Denied,
        AuthAnswer::Unavailable,
        AuthAnswer::Error,
    ] {
        let mut g = Gate::new();
        g.on_notice(a.clone());
        assert_eq!(g.on_answer(answer), vec![GateEffect::LogOff(answer)]);
        for again in [
            AuthAnswer::Granted,
            AuthAnswer::Denied,
            AuthAnswer::Unavailable,
            AuthAnswer::Error,
        ] {
            assert_eq!(g.on_answer(again), Vec::new());
        }
        for _ in 0..3 {
            assert_eq!(g.on_notice(b.clone()), Vec::new());
        }
    }
    // Unasked + answer → unchanged (still asks on the first notice).
    for answer in [
        AuthAnswer::Granted,
        AuthAnswer::Denied,
        AuthAnswer::Unavailable,
        AuthAnswer::Error,
    ] {
        let mut g = Gate::new();
        assert_eq!(g.on_answer(answer), Vec::new());
        assert_eq!(g.on_notice(a.clone()), vec![GateEffect::RequestAuth]);
    }
}

/// T11: planted username, server and pin never reach any notice text (the rule takes only ids,
/// an IP and closed-table texts; the name comes from the Profile).
#[test]
fn planted_values_never_in_text() {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "planted-015.example.com".into(),
        username: "PLANTED-user-015".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    let profile = Profile::new(p(), fields);
    let pin = Fingerprint::try_from(PIN).unwrap();
    let mut events = vec![
        Event::Connected {
            profile_id: p(),
            ip: ip("10.0.0.1"),
        },
        Event::Lost { profile_id: p() },
        Event::Reconnected {
            profile_id: p(),
            ip: ip("10.0.0.1"),
        },
    ];
    for reason in [
        ExitReason::CertUntrusted { pin: pin.clone() },
        ExitReason::CertMismatch { pin: pin.clone() },
    ] {
        events.extend(bound(p()).step(st(&exited(p(), reason, false)), &State::Idle, &State::Idle));
    }
    assert_eq!(events.len(), 5);
    for e in &events {
        let n = Notice::render(e, profile.fields().name());
        for planted in ["PLANTED", "planted-015", "pin-sha256", "47DEQ"] {
            assert!(!n.title().contains(planted), "{planted} in {}", n.title());
            assert!(!n.body().contains(planted), "{planted} in {}", n.body());
        }
        assert!(n.title().contains("Work"));
    }
}

/// T12: `Connected` shows the IP in the body, v4 and v6.
#[test]
fn connected_shows_ip() {
    for addr in ["10.1.2.3", "fd00::5"] {
        let n = Notice::render(
            &Event::Connected {
                profile_id: p(),
                ip: ip(addr),
            },
            &work(),
        );
        assert_eq!(n.title(), "Connected to Work");
        assert_eq!(n.body(), addr);
        assert_eq!(n.kind(), NoticeKind::Connected);
    }
    let n = Notice::render(&Event::Lost { profile_id: p() }, &work());
    assert_eq!(n.title(), "Connection to Work lost — reconnecting");
    assert_eq!(n.body(), "");
}

/// T12b: reconnected to a different IP → the body shows the new one.
#[test]
fn reconnected_shows_new_ip() {
    let mut r = Run::new();
    r.feed(Input::UserConnect);
    r.state(&connecting(p()));
    r.state(&connected(p(), "10.0.0.1"));
    r.state(&exited(p(), net(), true));
    r.tick();
    r.state(&connecting(p()));
    r.state(&connected(p(), "10.0.0.2"));
    let last = Notice::render(r.events.last().unwrap(), &work());
    assert_eq!(last.title(), "Reconnected to Work");
    assert_eq!(last.body(), "10.0.0.2");
}

/// T14: `Debug` of a notice and an event prints the kind and id, never the name or IP.
#[test]
fn notice_debug_has_no_name_or_ip() {
    let e = Event::Connected {
        profile_id: p(),
        ip: ip("10.9.8.7"),
    };
    let n = Notice::render(&e, &work());
    for text in [format!("{n:?}"), format!("{e:?}")] {
        assert!(!text.contains("Work"), "{text}");
        assert!(!text.contains("10.9.8.7"), "{text}");
        assert!(text.contains("connected") && text.contains(P), "{text}");
    }
}

/// T20: names of 1 and 64 characters appear whole in the title.
#[test]
fn name_length_bounds() {
    for name in ["W".to_owned(), "x".repeat(crate::profile::MAX_NAME_CHARS)] {
        let n = Notice::render(
            &Event::Lost { profile_id: p() },
            &ProfileName::try_from(name.as_str()).unwrap(),
        );
        assert_eq!(
            n.title(),
            format!("Connection to {name} lost — reconnecting")
        );
    }
}

/// T28: table C, every `ConnectOutcome` kind.
#[test]
fn refused_connect_table() {
    for o in [
        ConnectOutcome::Sent,
        ConnectOutcome::AlreadyConnected,
        ConnectOutcome::NoPassword,
        ConnectOutcome::AwaitingTrust,
        ConnectOutcome::SignInCancelled,
    ] {
        assert_eq!(refused_connect(o), None, "{o:?}");
    }
    let want = [
        (UiNotice::KeychainLocked, "Keychain locked"),
        (UiNotice::KeychainDenied, "Keychain access denied"),
        (UiNotice::KeychainError, "Keychain error"),
        (UiNotice::OpenconnectUnavailable, "openconnect unavailable"),
        (UiNotice::SpawnFailed, "openconnect could not start"),
        (
            UiNotice::FingerprintUnavailable,
            "could not read the server fingerprint",
        ),
        (
            UiNotice::PinNotSaved,
            "the server fingerprint could not be saved",
        ),
        (UiNotice::HelperBusy, "the Helper is busy, try again"),
        (UiNotice::SignInFailed, "sign-in failed"),
        (UiNotice::SignInTimedOut, "sign-in timed out"),
        (
            UiNotice::KillSwitchFailed,
            "kill switch could not be set up",
        ),
    ];
    assert_eq!(want.len(), UiNotice::ALL.len());
    for (n, text) in want {
        assert_eq!(
            refused_connect(ConnectOutcome::Notice(n)),
            Some((n.kind(), text))
        );
    }
    assert_eq!(
        refused_connect(ConnectOutcome::Failed),
        Some(("helper_unreachable", HELPER_DOWN_TEXT))
    );
    assert_eq!(HELPER_DOWN_TEXT, "Helper not running");
}

/// The kinds, for logs.
#[test]
fn kinds() {
    assert_eq!(NoticeKind::Lost.kind(), "lost");
    assert_eq!(NoticeKind::Failed.kind(), "failed");
    assert_eq!(NoticeKind::Reconnected.kind(), "reconnected");
    assert_eq!(AuthAnswer::Denied.kind(), "denied");
    assert_eq!(AuthAnswer::Unavailable.kind(), "unavailable");
    assert_eq!(AuthAnswer::Error.kind(), "error");
    assert_eq!(AuthAnswer::Granted.kind(), "granted");
}

fn awaiting(id: ProfileId) -> TunnelState {
    TunnelState::AwaitingOtp { profile_id: id }
}

/// Task 018 (D15, table W): `AwaitingOtp` is the connect in progress: armed and not in a run it
/// binds, the bound Profile's keeps the binding, another Profile's unbinds; `OtpCancelled`
/// changes nothing; `AwaitingOtp` alone gives no event.
#[test]
fn awaiting_otp_watch_rows() {
    let idle = State::Idle;
    let mut w = Watch::new();
    w.step(Input::UserConnect, &idle, &idle);
    assert_eq!(w.step(st(&awaiting(p())), &idle, &idle), None);
    assert_eq!(w, bound(p()));
    let mut w = bound(p());
    assert_eq!(w.step(st(&awaiting(p())), &idle, &idle), None);
    assert_eq!(w, bound(p()));
    let mut w = bound(p());
    w.step(st(&awaiting(q())), &idle, &idle);
    assert_eq!(w, Watch::new());
    // Armed inside a run: not a user connect.
    let mut w = Watch::new();
    w.step(Input::UserConnect, &idle, &idle);
    w.step(st(&awaiting(p())), &attempting(p()), &attempting(p()));
    assert_ne!(w, bound(p()));
    let mut w = bound(p());
    assert_eq!(w.step(Input::OtpCancelled, &idle, &idle), None);
    assert_eq!(w, bound(p()));
}

/// Task 018 (D15): a user connect that waits for a code and ends `OtpTimeout` /
/// `UnexpectedPrompt` gives one `Failed` with 009's text; a policy attempt whose code dialog is
/// cancelled gives one `Failed` with `code needed` (R2, `GaveUp(OtpNeeded)`).
#[test]
fn otp_episodes_with_the_real_policy() {
    for reason in [ExitReason::OtpTimeout, ExitReason::UnexpectedPrompt] {
        let mut r = Run::new();
        r.state(&TunnelState::Idle {});
        r.feed(Input::UserConnect);
        r.state(&connecting(p()));
        r.state(&awaiting(p()));
        r.state(&exited(p(), reason.clone(), false));
        assert_eq!(
            r.events,
            vec![Event::Failed {
                profile_id: p(),
                reason: reason.kind(),
                text: reason_text(&reason)
            }],
            "{reason:?}"
        );
    }
    let mut r = Run::new();
    r.state(&connected(p(), "10.0.0.1"));
    r.state(&exited(p(), net(), true));
    r.events.clear();
    r.tick();
    let id = r.attempt.unwrap();
    r.feed(Input::Outcome {
        id,
        outcome: AttemptOutcome::Sent,
    });
    r.state(&connecting(p()));
    r.state(&awaiting(p()));
    assert_eq!(r.events, Vec::new());
    r.feed(Input::OtpCancelled);
    assert_eq!(
        r.events,
        vec![Event::Failed {
            profile_id: p(),
            reason: GiveUpReason::OtpNeeded.kind(),
            text: "code needed"
        }]
    );
}

/// Task 018 (D15, table T): `CodeNeeded` → title `Code needed for <name>`, empty body, the
/// Profile id as identifier and thread id; `Debug` holds no name.
#[test]
fn code_needed_notice() {
    let e = Event::CodeNeeded { profile_id: p() };
    let n = Notice::render(&e, &work());
    assert_eq!(n.title(), "Code needed for Work");
    assert_eq!(n.body(), "");
    assert_eq!(n.kind(), NoticeKind::CodeNeeded);
    assert_eq!(n.kind().kind(), "code_needed");
    assert_eq!(e.profile_id(), p());
    assert_eq!(n.identifier(), P);
    assert_eq!(n.thread_id(), P);
    for text in [format!("{n:?}"), format!("{e:?}")] {
        assert!(!text.contains("Work"), "{text}");
        assert!(text.contains("code_needed") && text.contains(P), "{text}");
    }
}

/// T28 (task 020, AC7): `GaveUp{SignInNeeded}` gives `SignInNeeded{p}`, rendered as
/// `Sign in again to <name>` with an empty body; no planted value reaches it.
#[test]
fn sign_in_needed_notice() {
    let mut w = Watch::new();
    let e = w.step(
        Input::Tick,
        &attempting(p()),
        &gave_up(GiveUpReason::SignInNeeded),
    );
    assert_eq!(e, Some(Event::SignInNeeded { profile_id: p() }));
    let e = e.unwrap();
    assert_eq!(e.kind(), NoticeKind::SignInNeeded);
    assert_eq!(e.kind().kind(), "sign_in_needed");
    assert_eq!(e.profile_id(), p());
    let n = Notice::render(&e, &work());
    assert_eq!(n.title(), "Sign in again to Work");
    assert_eq!(n.body(), "");
    assert_eq!(n.identifier(), p().to_string());
    // Through a drop: the state names the Profile when `before` has none.
    let mut w = Watch::new();
    let e = w.step(
        st(&exited(p(), ExitReason::CookieRejected, true)),
        &State::Idle,
        &gave_up(GiveUpReason::SignInNeeded),
    );
    assert_eq!(e, Some(Event::SignInNeeded { profile_id: p() }));
    assert!(!format!("{e:?}").contains("Work"));
}

/// T34 (task 020): table C rows of the sign-in outcomes.
#[test]
fn refused_connect_sign_in_rows() {
    use crate::ui_model::Notice as MenuNotice;
    assert_eq!(refused_connect(ConnectOutcome::SignInCancelled), None);
    assert_eq!(
        refused_connect(ConnectOutcome::Notice(MenuNotice::SignInFailed)),
        Some(("sign_in_failed", "sign-in failed"))
    );
    assert_eq!(
        refused_connect(ConnectOutcome::Notice(MenuNotice::SignInTimedOut)),
        Some(("sign_in_timed_out", "sign-in timed out"))
    );
    assert_eq!(MenuNotice::ALL.len(), 11);
    for n in [MenuNotice::SignInFailed, MenuNotice::SignInTimedOut] {
        assert!(n.is_error());
        assert_eq!(n.text(), format!("Error: {}", n.reason()));
    }
}
