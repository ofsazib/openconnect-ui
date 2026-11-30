//! Task 023 T35, T36: the trusted status row and the trusted Disconnect in the view model.

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::trust::Ssid;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn id() -> ProfileId {
    ProfileId::parse(P1).unwrap()
}

fn model() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let m = UiModel::new(
        vec![ProfileEntry {
            id: id(),
            name: ProfileName::try_from("Work").unwrap(),
            auth: crate::profile::Auth::Password,
        }],
        false,
        t0,
    );
    (m, t0)
}

fn exited() -> TunnelState {
    TunnelState::Exited {
        profile_id: id(),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at: 0,
        was_connected: true,
    }
}

fn connected() -> TunnelState {
    TunnelState::Connected {
        profile_id: id(),
        ip: "10.0.0.1".parse().unwrap(),
        since: 0,
    }
}

fn suspended() -> TunnelState {
    TunnelState::Suspended {
        profile_id: id(),
        at: 0,
    }
}

fn home() -> Ssid {
    Ssid::parse("家😀").unwrap()
}

/// T35: `Idle` / `Exited` / `Suspended` with a trusted network and no reconnect view show the
/// trusted row; a notice still wins; a Tunnel up shows itself; no trusted network → as before.
#[test]
fn status_rows() {
    let want = "On trusted network — 家😀";
    for state in [TunnelState::Idle {}, exited(), suspended()] {
        let (mut m, t0) = model();
        m.on_state(state.clone(), t0, 0);
        let plain = m.view(t0).status;
        m.set_trusted(Some(home()));
        let v = m.view(t0);
        assert_eq!(v.status, want, "{state:?}");
        assert_eq!(v.icon, IconKind::Disconnected);
        m.set_trusted(None);
        assert_eq!(m.view(t0).status, plain);
        // A reconnect view wins over the trusted row.
        m.set_trusted(Some(home()));
        m.on_reconnect(Some(ReconnectView::Waiting {
            profile_id: id(),
            attempt: 1,
            until: t0 + Duration::from_secs(2),
        }));
        assert!(m.view(t0).status.starts_with("Reconnecting"), "{state:?}");
    }
    // A notice wins over the trusted row.
    let (mut m, t0) = model();
    m.on_state(TunnelState::Idle {}, t0, 0);
    m.set_trusted(Some(home()));
    m.set_notice(Notice::KeychainLocked);
    assert_ne!(m.view(t0).status, want);
    // Connected on a trusted network shows the Tunnel.
    let (mut m, t0) = model();
    m.set_trusted(Some(home()));
    m.on_state(connected(), t0, 0);
    assert!(m.view(t0).status.starts_with("Work · 10.0.0.1"));
}

/// How a test sets up the model before the trusted Disconnect.
#[derive(Debug, Clone, Copy)]
enum Busy {
    None,
    ClickPending,
    PromptOpen,
    QuitWaiting,
}

/// T36: the trusted Disconnect is the menu item's `Disconnect`, in every state shape.
#[test]
fn disconnect_parity() {
    let states = [
        TunnelState::Idle {},
        exited(),
        TunnelState::Connecting { profile_id: id() },
        TunnelState::AwaitingOtp { profile_id: id() },
        connected(),
        TunnelState::Disconnecting {},
        suspended(),
    ];
    for state in states {
        for busy in [
            Busy::None,
            Busy::ClickPending,
            Busy::PromptOpen,
            Busy::QuitWaiting,
        ] {
            for waiting in [false, true] {
                let (mut m, t0) = model();
                m.on_state(connected(), t0, 0);
                m.on_state(state.clone(), t0, 0);
                if waiting {
                    m.on_reconnect(Some(ReconnectView::Waiting {
                        profile_id: id(),
                        attempt: 1,
                        until: t0 + Duration::from_secs(2),
                    }));
                }
                match busy {
                    Busy::None => {}
                    Busy::ClickPending => {
                        m.on_click(MenuId::Profile(id()), t0);
                    }
                    Busy::PromptOpen => m.set_prompt_open(Some(id())),
                    Busy::QuitWaiting => {
                        m.on_click(MenuId::Profile(id()), t0);
                        m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
                    }
                }
                let mut twin = m.clone();
                let got = m.on_trusted_disconnect(t0);
                let menu: Vec<Effect> = twin
                    .on_click(MenuId::Profile(id()), t0)
                    .into_iter()
                    .filter(|e| matches!(e, Effect::Disconnect(..)))
                    .collect();
                assert_eq!(
                    format!("{got:?}"),
                    format!("{menu:?}"),
                    "{state:?} {busy:?} {waiting}"
                );
            }
        }
    }
    // Explicit rows.
    for state in [TunnelState::Connecting { profile_id: id() }, connected()] {
        let (mut m, t0) = model();
        m.on_state(state.clone(), t0, 0);
        assert!(
            matches!(m.on_trusted_disconnect(t0).as_slice(), [Effect::Disconnect(p, _)] if *p == id()),
            "{state:?}"
        );
    }
    let (mut m, t0) = model();
    m.on_state(exited(), t0, 0);
    m.on_reconnect(Some(ReconnectView::Waiting {
        profile_id: id(),
        attempt: 1,
        until: t0 + Duration::from_secs(2),
    }));
    assert_eq!(m.on_trusted_disconnect(t0).len(), 0);
    assert_eq!(m.active_profile(), None);
    let (mut m, t0) = model();
    m.on_state(connected(), t0, 0);
    m.on_click(MenuId::Profile(id()), t0);
    assert_eq!(m.on_trusted_disconnect(t0).len(), 0);
    assert_eq!(m.active_profile(), Some(id()));
}
