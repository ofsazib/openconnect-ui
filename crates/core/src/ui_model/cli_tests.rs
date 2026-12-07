//! Task 036 T-U1, T-C8, T-D1a..T-D1j, T-D4, T-D5, T-SB1: the `ocui` connect and disconnect
//! tables of the view model.

use std::time::{Duration, Instant};

use super::*;
use crate::control::watch::WatchLink;
use crate::control::{ActivateTarget, CliRefusal, StopKind};
use crate::ipc::ExitKind;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn entry(i: &str, name: &str) -> ProfileEntry {
    ProfileEntry {
        id: id(i),
        name: ProfileName::try_from(name).unwrap(),
        auth: Auth::Password,
        address: None,
    }
}

fn model() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
    (m, t0)
}

fn up(state: TunnelState) -> (UiModel, Instant) {
    let (mut m, t0) = model();
    let _ = m.on_state(state, t0, 0);
    (m, t0)
}

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.2".parse().unwrap(),
        since: 0,
    }
}

fn connecting(i: &str) -> TunnelState {
    TunnelState::Connecting { profile_id: id(i) }
}

fn exited(i: &str) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at: 0,
        was_connected: true,
    }
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "the view the model takes is an Option"
)]
fn waiting(t0: Instant) -> Option<ReconnectView> {
    Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 1,
        until: t0 + Duration::from_secs(5),
    })
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "the view the model takes is an Option"
)]
fn attempting() -> Option<ReconnectView> {
    Some(ReconnectView::Attempting {
        profile_id: id(P1),
        attempt: 1,
    })
}

/// A test row's setup of the model.
type Setup = fn(&mut UiModel, Instant);

/// The model's state as a comparable text (no field is left out by `Debug`).
fn snapshot(m: &UiModel, t0: Instant) -> String {
    format!("{m:?} {:?}", m.view(t0))
}

/// T-U1: one row per line of `on_cli_connect`'s table; every refusal leaves the model unchanged.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per table line")]
fn cli_connect_table() {
    let p = id(P1);
    // Happy path: Idle → the click of the item.
    let (mut m, t0) = up(TunnelState::Idle {});
    match m.on_cli_connect(p, t0) {
        CliConnect::Start(c, fx) => assert_eq!(fx, vec![Effect::Connect(p, c)]),
        other => panic!("{other:?}"),
    }
    assert_eq!(m.pending(), Some(Pending::Connect(p)));
    // Exited and Suspended connect too; GaveUp does not block.
    for state in [
        exited(P1),
        TunnelState::Suspended {
            profile_id: p,
            at: 0,
        },
    ] {
        let (mut m, t0) = up(state);
        let _ = m.on_reconnect(Some(ReconnectView::GaveUp {
            reason: crate::reconnect::GiveUpReason::BudgetExceeded,
            attempts: 3,
        }));
        assert!(matches!(m.on_cli_connect(p, t0), CliConnect::Start(..)));
    }

    let rows: Vec<(&str, Option<TunnelState>, Setup, CliConnect)> = vec![
        (
            "starting",
            None,
            |_, _| {},
            CliConnect::Refused(CliRefusal::AgentStarting, None),
        ),
        (
            "quitting",
            Some(connected(P2)),
            |m, t0| {
                let _ = m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
            },
            CliConnect::Refused(CliRefusal::Quitting, None),
        ),
        (
            "prompt open",
            Some(TunnelState::Idle {}),
            |m, _| m.set_prompt_open(Some(id(P2))),
            CliConnect::Refused(CliRefusal::Busy, None),
        ),
        (
            "trust busy",
            Some(TunnelState::Idle {}),
            |m, _| m.set_trust_busy(true),
            CliConnect::Refused(CliRefusal::Busy, None),
        ),
        (
            "sign-in",
            Some(TunnelState::Idle {}),
            |m, t0| {
                let fx = m.on_click(MenuId::Profile(id(P2)), t0);
                let Effect::Connect(_, c) = fx[0] else {
                    panic!()
                };
                m.on_sign_in_started(c);
            },
            CliConnect::Refused(CliRefusal::Busy, None),
        ),
        (
            "click pending",
            Some(TunnelState::Idle {}),
            |m, t0| {
                let _ = m.on_click(MenuId::Profile(id(P2)), t0);
            },
            CliConnect::Refused(CliRefusal::AlreadyConnecting, None),
        ),
        (
            "already connected",
            Some(connected(P1)),
            |_, _| {},
            CliConnect::AlreadyConnected("10.0.0.2".parse().unwrap()),
        ),
        (
            "other connected",
            Some(connected(P2)),
            |_, _| {},
            CliConnect::Refused(CliRefusal::ConnectedToOther, Some(id(P2))),
        ),
        (
            "connecting",
            Some(connecting(P1)),
            |_, _| {},
            CliConnect::Refused(CliRefusal::AlreadyConnecting, None),
        ),
        (
            "awaiting otp",
            Some(TunnelState::AwaitingOtp { profile_id: id(P2) }),
            |_, _| {},
            CliConnect::Refused(CliRefusal::AlreadyConnecting, None),
        ),
        (
            "disconnecting",
            Some(TunnelState::Disconnecting {}),
            |_, _| {},
            CliConnect::Refused(CliRefusal::AlreadyConnecting, None),
        ),
        (
            "reconnect waiting",
            Some(TunnelState::Idle {}),
            |m, t0| {
                let _ = m.on_reconnect(waiting(t0));
            },
            CliConnect::Refused(CliRefusal::AlreadyConnecting, None),
        ),
        (
            "reconnect suspended",
            Some(TunnelState::Idle {}),
            |m, _| {
                let _ = m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
            },
            CliConnect::Refused(CliRefusal::AlreadyConnecting, None),
        ),
    ];
    for (what, state, setup, want) in rows {
        let (mut m, t0) = model();
        if let Some(s) = state {
            let _ = m.on_state(s, t0, 0);
        }
        setup(&mut m, t0);
        let before = snapshot(&m, t0);
        assert_eq!(m.on_cli_connect(p, t0), want, "{what}");
        assert_eq!(snapshot(&m, t0), before, "{what}: model changed");
    }
    // Down → HelperDown, nothing changed.
    let (mut m, t0) = model();
    m.on_helper_down();
    assert_eq!(m.on_cli_connect(p, t0), CliConnect::HelperDown);
    // An unlisted id → NoSuchProfile.
    let (mut m, t0) = up(TunnelState::Idle {});
    let unknown = id("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9");
    assert_eq!(
        m.on_cli_connect(unknown, t0),
        CliConnect::Refused(CliRefusal::NoSuchProfile, None)
    );
}

/// T-U1 default branch: any click result other than exactly `[Connect(p, c)]` is refused. The
/// lists are made here, so no detector of the table can know them.
#[test]
fn cli_connect_default_branch_refuses_unlisted_click_results() {
    let p = id(P1);
    let c = ClickId::for_test(7);
    assert_eq!(
        super::cli::connect_click_of(&[Effect::Connect(p, c)], p),
        Some(c)
    );
    let unlisted: Vec<Vec<Effect>> = vec![
        vec![],
        vec![Effect::CancelReconnect(p)],
        vec![Effect::Disconnect(p, c)],
        vec![Effect::Connect(id(P2), c)],
        vec![Effect::Connect(p, c), Effect::OpenLogs],
        vec![Effect::CloseUserPrompts],
    ];
    for fx in unlisted {
        assert_eq!(super::cli::connect_click_of(&fx, p), None, "{fx:?}");
    }
}

fn start_sign_in(m: &mut UiModel, t0: Instant, p: &str) -> ClickId {
    let fx = m.on_click(MenuId::Profile(id(p)), t0);
    let Effect::Connect(_, c) = fx[0] else {
        panic!("{fx:?}")
    };
    m.on_sign_in_started(c);
    c
}

fn stopping(r: CliDisconnect) -> (StopKind, Vec<Effect>) {
    match r {
        CliDisconnect::Stopping(k, fx) => (k, fx),
        other => panic!("{other:?}"),
    }
}

/// T-D1a: view `Waiting{p}`, Tunnel `Idle` → cancel the policy.
#[test]
fn disconnect_while_waiting_cancels_the_policy() {
    let (mut m, t0) = up(TunnelState::Idle {});
    let _ = m.on_reconnect(waiting(t0));
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ReconnectCancelled);
    assert_eq!(fx, vec![Effect::CancelReconnect(id(P1))]);
}

/// T-D1b: view `Attempting{p}`, `Connecting{p}` → cancel and a Disconnect click.
#[test]
fn disconnect_while_attempting_cancels_and_disconnects() {
    let (mut m, _) = up(connecting(P1));
    let _ = m.on_reconnect(attempting());
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ReconnectCancelled);
    let [Effect::CancelReconnect(r), Effect::Disconnect(a, c)] = fx.as_slice() else {
        panic!("{fx:?}")
    };
    assert_eq!((*r, *a), (id(P1), id(P1)));
    assert_eq!(m.pending(), Some(Pending::Disconnect(id(P1))));
    let _ = c;
}

/// T-D1c: view `Attempting{p}`, password prompt open, Tunnel `Exited` → cancel and close it.
#[test]
fn disconnect_while_attempting_with_prompt_open_closes_it() {
    let (mut m, _) = up(exited(P1));
    let _ = m.on_reconnect(attempting());
    m.set_prompt_open(Some(id(P1)));
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ReconnectCancelled);
    assert_eq!(
        fx,
        vec![Effect::CancelReconnect(id(P1)), Effect::CloseUserPrompts]
    );
}

/// T-D1d: view `Attempting{p}`, `AwaitingOtp{p}` (the code dialog) → cancel, close, disconnect.
#[test]
fn disconnect_while_attempting_awaiting_code() {
    let (mut m, _) = up(TunnelState::AwaitingOtp { profile_id: id(P1) });
    let _ = m.on_reconnect(attempting());
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ReconnectCancelled);
    assert!(
        matches!(
            fx.as_slice(),
            [
                Effect::CancelReconnect(_),
                Effect::CloseUserPrompts,
                Effect::Disconnect(..)
            ]
        ),
        "{fx:?}"
    );
}

/// T-D1e: view `Attempting{p}` with a sign-in running → cancel the policy and the sign-in.
#[test]
fn disconnect_while_attempting_with_sign_in() {
    let (mut m, t0) = up(TunnelState::Idle {});
    let c = start_sign_in(&mut m, t0, P1);
    let _ = m.on_reconnect(attempting());
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ReconnectCancelled);
    assert_eq!(
        fx,
        vec![Effect::CancelReconnect(id(P1)), Effect::CancelSignIn(c)]
    );
}

/// T-D1f: view `Attempting{p}` with the trust flow open → cancel and close it.
#[test]
fn disconnect_while_attempting_with_trust_flow() {
    let (mut m, _) = up(TunnelState::Idle {});
    let _ = m.on_reconnect(attempting());
    m.set_trust_busy(true);
    let (_, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(
        fx,
        vec![Effect::CancelReconnect(id(P1)), Effect::CloseUserPrompts]
    );
    assert!(!m.watch_input(Instant::now()).busy);
}

/// T-D1g: a first connect at its sign-in (no policy) → cancel the sign-in.
#[test]
fn disconnect_cancels_a_first_sign_in() {
    let (mut m, t0) = up(TunnelState::Idle {});
    let c = start_sign_in(&mut m, t0, P1);
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ConnectCancelled);
    assert_eq!(fx, vec![Effect::CancelSignIn(c)]);
}

/// T-D1h: a first connect at the password prompt (no Tunnel) → close it.
#[test]
fn disconnect_closes_a_first_prompt() {
    let (mut m, t0) = up(TunnelState::Idle {});
    m.set_prompt_open(Some(id(P1)));
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::ConnectCancelled);
    assert_eq!(fx, vec![Effect::CloseUserPrompts]);
    assert!(m.watch_input(t0).settled());
}

/// T-D1i, T-D1j, T-D5: row 2b — a pending click refuses `Busy` atomically: no effect, the model
/// unchanged, whatever else (policy, prompt, code dialog, Tunnel) is open.
#[test]
fn disconnect_with_a_pending_click_is_an_atomic_busy() {
    let rows: Vec<(&str, TunnelState, Setup)> = vec![
        // T-D5: a command in flight, nothing else.
        ("connect in flight", TunnelState::Idle {}, |m, t0| {
            let _ = m.on_click(MenuId::Profile(id(P1)), t0);
        }),
        // T-D1i: a pending Connect(q) made in the test, a prompt open for p.
        ("prompt + pending connect", TunnelState::Idle {}, |m, t0| {
            let _ = m.on_click(MenuId::Profile(id(P2)), t0);
            m.set_prompt_open(Some(id(P1)));
        }),
        // T-D1j: Attempting{p} + pending Started(p) + Connecting{p} + the code dialog.
        (
            "attempting + started + otp",
            TunnelState::Idle {},
            |m, t0| {
                let fx = m.on_click(MenuId::Profile(id(P1)), t0);
                let Effect::Connect(_, c) = fx[0] else {
                    panic!()
                };
                let _ = m.on_connect_outcome(c, ConnectOutcome::Sent);
                let _ = m.on_reconnect(attempting());
                // A state that is not fresh for the click keeps `Started`.
                m.link = Link::Up(TunnelState::AwaitingOtp { profile_id: id(P1) });
            },
        ),
        (
            "attempting + started + prompt",
            TunnelState::Idle {},
            |m, t0| {
                let fx = m.on_click(MenuId::Profile(id(P1)), t0);
                let Effect::Connect(_, c) = fx[0] else {
                    panic!()
                };
                let _ = m.on_connect_outcome(c, ConnectOutcome::Sent);
                let _ = m.on_reconnect(attempting());
                m.link = Link::Up(connecting(P1));
                m.set_prompt_open(Some(id(P1)));
            },
        ),
        // Row 3 with view Waiting{p} and a pending Disconnect of an old Tunnel.
        ("waiting + pending disconnect", connected(P1), |m, t0| {
            let _ = m.on_click(MenuId::Profile(id(P1)), t0);
            m.link = Link::Up(TunnelState::Idle {});
            let _ = m.on_reconnect(waiting(t0));
        }),
        // Row 7: a Tunnel active and a pending Started(a).
        ("tunnel + started", TunnelState::Idle {}, |m, t0| {
            let fx = m.on_click(MenuId::Profile(id(P1)), t0);
            let Effect::Connect(_, c) = fx[0] else {
                panic!()
            };
            let _ = m.on_connect_outcome(c, ConnectOutcome::Sent);
            m.link = Link::Up(connected(P1));
        }),
    ];
    for (what, state, setup) in rows {
        let (mut m, t0) = up(state);
        setup(&mut m, t0);
        assert!(m.pending().is_some(), "{what}: setup");
        let before = snapshot(&m, t0);
        assert_eq!(
            m.on_cli_disconnect(),
            CliDisconnect::Refused(CliRefusal::Busy),
            "{what}"
        );
        assert_eq!(snapshot(&m, t0), before, "{what}: model changed");
    }
}

/// T-D3, T-D4: a Tunnel → a Disconnect click; nothing → `NotConnected`; refusals.
#[test]
fn disconnect_plain_rows() {
    let (mut m, _) = up(connected(P1));
    let (what, fx) = stopping(m.on_cli_disconnect());
    assert_eq!(what, StopKind::Disconnect);
    assert!(matches!(fx.as_slice(), [Effect::Disconnect(a, _)] if *a == id(P1)));
    for state in [TunnelState::Idle {}, exited(P1)] {
        let (mut m, _) = up(state);
        assert_eq!(m.on_cli_disconnect(), CliDisconnect::NotConnected);
    }
    let (mut m, _) = model();
    assert_eq!(
        m.on_cli_disconnect(),
        CliDisconnect::Refused(CliRefusal::AgentStarting)
    );
    m.on_helper_down();
    assert_eq!(m.on_cli_disconnect(), CliDisconnect::HelperDown);
    let (mut m, t0) = up(connected(P1));
    let _ = m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    assert_eq!(
        m.on_cli_disconnect(),
        CliDisconnect::Refused(CliRefusal::Quitting)
    );
}

/// T-SB1 (sibling S1): the `Idle` a CLI `status` publishes after `Exited` keeps the menu's
/// `Error: <reason>` status line.
#[test]
fn idle_after_exited_keeps_the_error_line() {
    let (mut m, t0) = up(exited(P1));
    let before = m.view(t0).status;
    assert!(before.starts_with("Error: "), "{before}");
    let _ = m.on_state(TunnelState::Idle {}, t0, 0);
    assert_eq!(m.view(t0).status, before);
}

/// The watch input: links and the settled rule.
#[test]
fn watch_input_links() {
    let (m, t0) = model();
    assert_eq!(m.watch_input(t0).link, WatchLink::Starting);
    let (m, t0) = up(connected(P1));
    assert!(matches!(
        m.watch_input(t0).link,
        WatchLink::Connected { name: Some(_), .. }
    ));
    let (m, t0) = up(connecting(P1));
    assert_eq!(m.watch_input(t0).link, WatchLink::Active);
    let (mut m, t0) = up(TunnelState::Idle {});
    assert!(m.watch_input(t0).settled());
    let _ = m.on_reconnect(waiting(t0));
    assert!(!m.watch_input(t0).settled());
    assert_eq!(m.profile_by_key("work"), Some(id(P1)));
    assert_eq!(m.profile_by_key("wor"), None);
    m.set_default(Some(id(P2)));
    assert_eq!(m.default_profile(), Some(id(P2)));
    m.set_default(Some(id("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9")));
    assert_eq!(m.default_profile(), None);
}

/// Task 037: `on_activate`'s closed table: `Menu` → `[ShowMenu]`, `Settings` → `[OpenSettings]`
/// (starting and connected), each → nothing while a Quit waits.
#[test]
fn on_activate_table() {
    let (mut m, t0) = model();
    assert_eq!(m.on_activate(ActivateTarget::Menu, t0), [Effect::ShowMenu]);
    assert_eq!(
        m.on_activate(ActivateTarget::Settings, t0),
        [Effect::OpenSettings]
    );
    let (mut m, t0) = up(connected(P1));
    assert_eq!(m.on_activate(ActivateTarget::Menu, t0), [Effect::ShowMenu]);
    assert_eq!(
        m.on_activate(ActivateTarget::Settings, t0),
        [Effect::OpenSettings]
    );
    let _ = m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    assert_eq!(m.on_activate(ActivateTarget::Menu, t0), []);
    assert_eq!(m.on_activate(ActivateTarget::Settings, t0), []);
}
