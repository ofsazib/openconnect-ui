//! Task 022 T14, T15: the Default Profile's `★` and the launch connect in the view model.

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::reconnect::GiveUpReason;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn entry(i: &str, name: &str) -> ProfileEntry {
    ProfileEntry {
        id: id(i),
        name: ProfileName::try_from(name).unwrap(),
        auth: crate::profile::Auth::Password,
        address: None,
    }
}

fn model() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let mut m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
    m.set_default(Some(id(P1)));
    (m, t0)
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

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.1".parse().unwrap(),
        since: 0,
    }
}

type Setup = fn(&mut UiModel, Instant);

fn starred(v: &View) -> Vec<String> {
    v.items
        .iter()
        .filter_map(|i| match i {
            ItemSpec::Item { label, .. } if label.contains(text::DEFAULT_MARK) => {
                Some(label.clone())
            }
            _ => None,
        })
        .collect()
}

/// T15 (D2): exactly one item carries `★`, in each label form.
#[test]
fn one_star_in_every_label_form() {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Idle {}, t0, 0);
    assert_eq!(starred(&m.view(t0)), ["★ Work"]);
    assert_eq!(m.view(t0).status, "Disconnected");

    m.on_state(connected(P1), t0, 0);
    assert_eq!(starred(&m.view(t0)), ["Disconnect ★ Work"]);

    m.on_state(connected(P2), t0, 0);
    assert_eq!(starred(&m.view(t0)), ["★ Work"]);

    m.on_state(exited(P1), t0, 0);
    m.on_reconnect(Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 1,
        until: t0 + Duration::from_secs(2),
    }));
    assert_eq!(starred(&m.view(t0)), ["Cancel reconnect ★ Work"]);
    assert!(!m.view(t0).status.contains(text::DEFAULT_MARK));

    m.set_default(None);
    assert_eq!(starred(&m.view(t0)), Vec::<String>::new());
    m.set_default(Some(id(UNKNOWN)));
    assert_eq!(starred(&m.view(t0)), Vec::<String>::new());
}

/// The rows of T14: a name, a set-up, and whether the launch connect is taken.
#[allow(clippy::too_many_lines, reason = "one table row per state")]
fn launch_rows() -> [(&'static str, Setup, bool); 17] {
    [
        (
            "suspended (task 014)",
            |m, t| {
                drop(m.on_state(
                    TunnelState::Suspended {
                        profile_id: id(P2),
                        at: 0,
                    },
                    t,
                    0,
                ));
            },
            true,
        ),
        (
            "reconnect offline (task 014)",
            |m, t| {
                m.on_state(exited(P1), t, 0);
                m.on_reconnect(Some(ReconnectView::Offline {
                    profile_id: id(P1),
                    attempt: 1,
                }));
            },
            false,
        ),
        (
            "reconnect suspended view (task 014)",
            |m, t| {
                m.on_state(
                    TunnelState::Suspended {
                        profile_id: id(P1),
                        at: 0,
                    },
                    t,
                    0,
                );
                m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
            },
            false,
        ),
        (
            "password prompt open (task 012)",
            |m, t| {
                m.on_state(TunnelState::Idle {}, t, 0);
                m.set_prompt_open(Some(id(P2)));
            },
            false,
        ),
        ("starting", |_, _| {}, false),
        ("down", |m, _| m.on_helper_down(), false),
        (
            "idle",
            |m, t| drop(m.on_state(TunnelState::Idle {}, t, 0)),
            true,
        ),
        ("exited", |m, t| drop(m.on_state(exited(P2), t, 0)), true),
        (
            "connecting",
            |m, t| drop(m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, 0)),
            false,
        ),
        (
            "connected p",
            |m, t| drop(m.on_state(connected(P1), t, 0)),
            false,
        ),
        (
            "connected other",
            |m, t| drop(m.on_state(connected(P2), t, 0)),
            false,
        ),
        (
            "disconnecting",
            |m, t| drop(m.on_state(TunnelState::Disconnecting {}, t, 0)),
            false,
        ),
        (
            "awaiting otp (task 018)",
            |m, t| drop(m.on_state(TunnelState::AwaitingOtp { profile_id: id(P1) }, t, 0)),
            false,
        ),
        (
            "reconnect waiting",
            |m, t| {
                m.on_state(exited(P1), t, 0);
                m.on_reconnect(Some(ReconnectView::Waiting {
                    profile_id: id(P1),
                    attempt: 1,
                    until: t + Duration::from_secs(2),
                }));
            },
            false,
        ),
        (
            "reconnect attempting",
            |m, t| {
                m.on_state(exited(P1), t, 0);
                m.on_reconnect(Some(ReconnectView::Attempting {
                    profile_id: id(P1),
                    attempt: 1,
                }));
            },
            false,
        ),
        (
            "pending click",
            |m, t| {
                m.on_state(TunnelState::Idle {}, t, 0);
                let _ = m.on_click(MenuId::Profile(id(P2)), t);
            },
            false,
        ),
        (
            "gave up",
            |m, t| {
                m.on_state(exited(P1), t, 0);
                m.on_reconnect(Some(ReconnectView::GaveUp {
                    reason: GiveUpReason::TooManyFailures,
                    attempts: 3,
                }));
            },
            true,
        ),
    ]
}

/// T14 (G3): the launch connect is a click only while `Idle` / `Exited` / `Suspended` with
/// nothing else going on; every other row returns no effect and leaves the pending click as it
/// was.
#[test]
fn launch_connect_only_when_idle() {
    let t0 = Instant::now();
    for (name, setup, connects) in launch_rows() {
        let mut m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
        setup(&mut m, t0);
        let before = m.pending();
        let effects = m.on_launch_connect(id(P1), t0);
        if connects {
            assert!(
                matches!(effects.as_slice(), [Effect::Connect(p, _)] if *p == id(P1)),
                "{name}: {effects:?}"
            );
            assert_eq!(m.pending(), Some(Pending::Connect(id(P1))), "{name}");
        } else {
            assert!(effects.is_empty(), "{name}: {effects:?}");
            assert_eq!(m.pending(), before, "{name}");
        }
    }
}

/// A quit waiting refuses the launch connect.
#[test]
fn launch_connect_refused_while_quitting() {
    let (mut m, t0) = model();
    m.on_state(connected(P2), t0, 0);
    let _ = m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    m.on_state(TunnelState::Idle {}, t0, 0);
    assert_eq!(m.on_launch_connect(id(P1), t0), Vec::new());
}

/// Task 012: the launch connect is a menu `Connect`, so it sets the user attempt: an
/// `AuthFailed` exit after its `Connecting` asks for the password.
#[test]
fn launch_connect_sets_the_user_attempt() {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Idle {}, t0, 0);
    let fx = m.on_launch_connect(id(P1), t0);
    let [Effect::Connect(_, click)] = fx.as_slice() else {
        panic!("{fx:?}");
    };
    m.on_connect_outcome(*click, ConnectOutcome::Sent);
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t0, 0);
    let asks = m.on_state(
        TunnelState::Exited {
            profile_id: id(P1),
            reason: ExitReason::AuthFailed,
            at: 0,
            was_connected: false,
        },
        t0,
        0,
    );
    assert_eq!(asks, vec![Effect::AskPassword(id(P1), Cause::AuthFailed)]);
}
