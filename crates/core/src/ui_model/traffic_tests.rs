//! Task 027 T12–T15: the traffic counter line in the view model.

#![allow(
    clippy::assert_is_empty,
    reason = "test code: effect lists checked empty"
)]

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::traffic::{CounterLine, Totals};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn id() -> ProfileId {
    ProfileId::parse(P1).unwrap()
}

fn model() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let entry = ProfileEntry {
        id: id(),
        name: ProfileName::try_from("Work").unwrap(),
        auth: Auth::Password,
        address: None,
    };
    (UiModel::new(vec![entry], false, t0), t0)
}

fn states() -> Vec<TunnelState> {
    vec![
        TunnelState::Idle {},
        TunnelState::Connecting { profile_id: id() },
        TunnelState::Connected {
            profile_id: id(),
            ip: IpAddr::V4(Ipv4Addr::new(10, 8, 0, 5)),
            since: 0,
        },
        TunnelState::AwaitingOtp { profile_id: id() },
        TunnelState::Disconnecting {},
        TunnelState::Exited {
            profile_id: id(),
            reason: ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
            at: 0,
            was_connected: true,
        },
        TunnelState::Suspended {
            profile_id: id(),
            at: 0,
        },
    ]
}

const SOME: Option<CounterLine> = Some(CounterLine::Totals(Totals {
    bytes_in: 12_400_000,
    bytes_out: 1_100_000,
}));

/// T12 (AC1, §9b 009): the line exists only for `Up(Connected)` with a session, right under the
/// status line, disabled and unchecked.
#[test]
fn traffic_line_only_while_connected() {
    // Starting and Down: no line even with a session.
    let (mut m, t0) = model();
    m.set_traffic(SOME);
    assert_eq!(m.view(t0).item(MenuId::Traffic), None, "starting");
    m.on_helper_down();
    assert_eq!(m.view(t0).item(MenuId::Traffic), None, "down");
    for s in states() {
        for traffic in [None, Some(CounterLine::Dash), SOME] {
            let (mut m, t0) = model();
            let is_connected = matches!(s, TunnelState::Connected { .. });
            m.on_state(s.clone(), t0, 0);
            m.set_traffic(traffic);
            let v = m.view(t0 + Duration::from_millis(1));
            let shown = v.item(MenuId::Traffic);
            assert_eq!(
                shown.is_some(),
                is_connected && traffic.is_some(),
                "{} {traffic:?}",
                s.kind()
            );
            if let Some((enabled, checked, label)) = shown {
                assert!(!enabled && !checked);
                let want = if traffic == SOME {
                    "↓ 12.4 MB  ↑ 1.1 MB"
                } else {
                    "—"
                };
                assert_eq!(label, want);
                assert!(matches!(
                    &v.items[1],
                    ItemSpec::Item {
                        id: MenuId::Traffic,
                        ..
                    }
                ));
            }
        }
    }
}

/// T13 (AC2): no reading → `—`.
#[test]
fn traffic_line_shows_dash_without_reading() {
    let (mut m, t0) = model();
    m.on_state(states()[2].clone(), t0, 0);
    m.set_traffic(Some(CounterLine::Dash));
    assert_eq!(m.view(t0).item(MenuId::Traffic), Some((false, false, "—")));
}

/// T14 (§9b 009): a label-only change of the line keeps the structure; adding or removing it
/// doesn't.
#[test]
fn traffic_label_change_keeps_structure() {
    let (mut m, t0) = model();
    m.on_state(states()[2].clone(), t0, 0);
    m.set_traffic(Some(CounterLine::Dash));
    let a = m.view(t0);
    m.set_traffic(SOME);
    let b = m.view(t0);
    assert_ne!(a, b);
    assert!(a.same_structure(&b));
    m.set_traffic(None);
    let c = m.view(t0);
    assert!(!b.same_structure(&c));
    assert!(!c.same_structure(&b));
}

/// T15 (`MenuId` closed list): `traffic` round-trips; near misses don't parse; its click does
/// nothing.
#[test]
fn menu_id_traffic_round_trips() {
    assert_eq!(MenuId::parse("traffic"), Some(MenuId::Traffic));
    assert_eq!(MenuId::Traffic.to_string(), "traffic");
    for s in ["Traffic", "traffic ", " traffic", "traffic:1", ""] {
        assert_eq!(MenuId::parse(s), None, "{s:?}");
    }
    let (mut m, t0) = model();
    m.on_state(states()[2].clone(), t0, 0);
    m.set_traffic(SOME);
    assert!(m.on_click(MenuId::Traffic, t0).is_empty());
}
