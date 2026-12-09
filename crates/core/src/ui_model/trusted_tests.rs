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
            address: None,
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
    TrustFlow,
}

/// The Reconnect policy's view a test sets (each names the active Profile).
#[derive(Debug, Clone, Copy)]
enum ViewKind {
    None,
    Waiting,
    Offline,
    Attempting,
}

fn reconnect_view(kind: ViewKind, t0: Instant) -> Option<ReconnectView> {
    match kind {
        ViewKind::None => None,
        ViewKind::Waiting => Some(ReconnectView::Waiting {
            profile_id: id(),
            attempt: 1,
            until: t0 + Duration::from_secs(2),
        }),
        ViewKind::Offline => Some(ReconnectView::Offline {
            profile_id: id(),
            attempt: 1,
        }),
        ViewKind::Attempting => Some(ReconnectView::Attempting {
            profile_id: id(),
            attempt: 1,
        }),
    }
}

const VIEWS: [ViewKind; 4] = [
    ViewKind::None,
    ViewKind::Waiting,
    ViewKind::Offline,
    ViewKind::Attempting,
];

fn set_busy(m: &mut UiModel, busy: Busy, t0: Instant) {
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
        Busy::TrustFlow => m.set_trust_busy(true),
    }
}

/// T36 (r2 F1): the trusted Disconnect is the menu item's `Disconnect` click taken with no
/// reconnect view, in every Tunnel state × busy shape × reconnect view (none, `Waiting`,
/// `Offline`, `Attempting` of the active Profile): a stale view never stops it.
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
            Busy::TrustFlow,
        ] {
            for kind in VIEWS {
                let (mut m, t0) = model();
                m.on_state(connected(), t0, 0);
                m.on_state(state.clone(), t0, 0);
                set_busy(&mut m, busy, t0);
                let mut twin = m.clone();
                m.on_reconnect(reconnect_view(kind, t0));
                let got = m.on_trusted_disconnect().map(|(p, _)| p).ok();
                twin.on_reconnect(None);
                let menu = twin
                    .on_click(MenuId::Profile(id()), t0)
                    .into_iter()
                    .find_map(|e| match e {
                        Effect::Disconnect(p, _) => Some(p),
                        _ => None,
                    });
                assert_eq!(got, menu, "{state:?} {busy:?} {kind:?}");
            }
        }
    }
}

/// T36 (r2 F1, the review's sibling table): a Tunnel up (`Connecting`, `AwaitingOtp`,
/// `Connected`) × every reconnect view gives `Disconnect` of the active Profile and records it
/// as the pending click; the item's own click with a view reads `Cancel reconnect`.
#[test]
fn disconnect_with_reconnect_view() {
    for state in [
        TunnelState::Connecting { profile_id: id() },
        TunnelState::AwaitingOtp { profile_id: id() },
        connected(),
    ] {
        for kind in VIEWS {
            let (mut m, t0) = model();
            m.on_state(state.clone(), t0, 0);
            m.on_reconnect(reconnect_view(kind, t0));
            let (p, click) = m.on_trusted_disconnect().expect("disconnect");
            assert_eq!(p, id(), "{state:?} {kind:?}");
            assert_eq!(
                m.pending(),
                Some(Pending::Disconnect(id())),
                "{state:?} {kind:?}"
            );
            // The click id is the pending one: its `DisconnectDone` ends the click.
            m.on_disconnect_done(click);
            assert_eq!(
                m.pending(),
                Some(Pending::Stopping(id())),
                "{state:?} {kind:?}"
            );
            // A second join while it runs is refused.
            assert_eq!(
                m.on_trusted_disconnect(),
                Err(TrustedSkip::ClickPending),
                "{state:?} {kind:?}"
            );
        }
    }
    // An unknown Profile's Tunnel (the `Disconnect` item) with its own `Attempting` view.
    let other = ProfileId::parse("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb2").unwrap();
    let (mut m, t0) = model();
    m.on_state(TunnelState::Connecting { profile_id: other }, t0, 0);
    m.on_reconnect(Some(ReconnectView::Attempting {
        profile_id: other,
        attempt: 1,
    }));
    assert_eq!(m.on_trusted_disconnect().map(|(p, _)| p), Ok(other));
    // Another Profile's `Attempting` view disables the active item, not the trusted Disconnect.
    let (mut m, t0) = model();
    m.on_state(connected(), t0, 0);
    m.on_reconnect(Some(ReconnectView::Attempting {
        profile_id: other,
        attempt: 1,
    }));
    assert_eq!(m.on_trusted_disconnect().map(|(p, _)| p), Ok(id()));
}

/// T36: each skip reason, by the closed order (no Tunnel first, then the freeze order); each
/// kind's log tag.
#[test]
fn disconnect_skip_reasons() {
    // No active Tunnel, with and without a reconnect view.
    for state in [TunnelState::Idle {}, exited(), suspended()] {
        for kind in VIEWS {
            let (mut m, t0) = model();
            m.on_state(state.clone(), t0, 0);
            m.on_reconnect(reconnect_view(kind, t0));
            assert_eq!(
                m.on_trusted_disconnect(),
                Err(TrustedSkip::NoTunnel),
                "{state:?} {kind:?}"
            );
            assert_eq!(m.pending(), None);
        }
    }
    // Starting / Down: no state, so no active Tunnel.
    let (mut m, t0) = model();
    assert_eq!(m.on_trusted_disconnect(), Err(TrustedSkip::NoTunnel));
    assert_eq!(m.frozen_by(), Some(TrustedSkip::LinkDown));
    m.on_state(connected(), t0, 0);
    m.on_helper_down();
    assert_eq!(m.on_trusted_disconnect(), Err(TrustedSkip::NoTunnel));
    // Each busy shape gives its own reason, with a Tunnel up and a reconnect view.
    for (busy, want) in [
        (Busy::ClickPending, TrustedSkip::ClickPending),
        (Busy::PromptOpen, TrustedSkip::PromptOpen),
        (Busy::QuitWaiting, TrustedSkip::QuitWaiting),
        (Busy::TrustFlow, TrustedSkip::TrustBusy),
    ] {
        for kind in VIEWS {
            let (mut m, t0) = model();
            m.on_state(connected(), t0, 0);
            set_busy(&mut m, busy, t0);
            m.on_reconnect(reconnect_view(kind, t0));
            let before = m.pending();
            assert_eq!(m.on_trusted_disconnect(), Err(want), "{busy:?} {kind:?}");
            assert_eq!(m.pending(), before, "{busy:?} {kind:?}");
        }
    }
    let tags: Vec<&str> = [
        TrustedSkip::NoTunnel,
        TrustedSkip::LinkDown,
        TrustedSkip::QuitWaiting,
        TrustedSkip::ClickPending,
        TrustedSkip::PromptOpen,
        TrustedSkip::TrustBusy,
    ]
    .iter()
    .map(|s| s.kind())
    .collect();
    assert_eq!(
        tags,
        [
            "no_tunnel",
            "link_down",
            "quit_waiting",
            "click_pending",
            "prompt_open",
            "trust_busy"
        ]
    );
}
