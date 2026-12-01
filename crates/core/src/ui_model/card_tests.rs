//! Task 043 T11–T15, T34: the popover's status card (title, fields, switch, marked Profile).

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::killswitch::KillSwitchStatus as K;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const WALL: u64 = 1_800_000_000;

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn entry(i: &str, name: &str) -> ProfileEntry {
    ProfileEntry {
        id: id(i),
        name: ProfileName::try_from(name).unwrap(),
        auth: Auth::Password,
    }
}

fn model() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
    (m, t0)
}

fn connected(i: &str, since: u64) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.2".parse().unwrap(),
        since,
    }
}

fn exited(i: &str) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at: 0,
        was_connected: false,
    }
}

/// The `(enabled, checked)` of `id`'s item in `v`.
fn item_of(v: &View, id: MenuId) -> Option<bool> {
    v.item(id).map(|(e, _, _)| e)
}

/// T11 (AC 4, §13 card and error lines): each status-table row's card title and status text;
/// the fields only while connected.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table of status rows")]
fn card_per_connection_state() {
    type Setup = fn(&mut UiModel, Instant);
    let rows: [(&str, Setup, &str, &str); 11] = [
        ("starting", |_, _| {}, "Disconnected", "Starting…"),
        (
            "idle",
            |m, t| drop(m.on_state(TunnelState::Idle {}, t, WALL)),
            "Disconnected",
            "Disconnected",
        ),
        (
            "connecting",
            |m, t| drop(m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, WALL)),
            "Connecting",
            "Connecting to Work…",
        ),
        (
            "connected",
            |m, t| drop(m.on_state(connected(P1, WALL - 83 * 60), t, WALL)),
            "Connected",
            "Work · 10.0.0.2 · up 1h 23m",
        ),
        (
            "waiting",
            |m, t| {
                drop(m.on_state(TunnelState::Idle {}, t, WALL));
                drop(m.on_reconnect(Some(ReconnectView::Waiting {
                    profile_id: id(P1),
                    attempt: 2,
                    until: t + Duration::from_secs(5),
                })));
            },
            "Reconnecting",
            "Reconnecting to Work (attempt 2) in 5 s…",
        ),
        (
            "attempting",
            |m, t| {
                drop(m.on_state(TunnelState::Idle {}, t, WALL));
                drop(m.on_reconnect(Some(ReconnectView::Attempting {
                    profile_id: id(P1),
                    attempt: 3,
                })));
            },
            "Reconnecting",
            "Reconnecting to Work (attempt 3)…",
        ),
        (
            "offline",
            |m, t| {
                drop(m.on_state(TunnelState::Idle {}, t, WALL));
                drop(m.on_reconnect(Some(ReconnectView::Offline {
                    profile_id: id(P1),
                    attempt: 1,
                })));
            },
            "Reconnecting",
            "Waiting for network — Work",
        ),
        (
            "helper down",
            |m, _| m.on_helper_down(),
            "Error",
            "Helper not running",
        ),
        (
            "exit reason",
            |m, t| {
                drop(m.on_state(TunnelState::Idle {}, t, WALL));
                drop(m.on_state(exited(P1), t, WALL));
            },
            "Error",
            "Error: openconnect exited",
        ),
        (
            "gave up",
            |m, t| {
                drop(m.on_state(TunnelState::Idle {}, t, WALL));
                drop(m.on_reconnect(Some(ReconnectView::GaveUp {
                    reason: crate::reconnect::GiveUpReason::TooManyFailures,
                    attempts: 1,
                })));
            },
            "Error",
            "",
        ),
        (
            "kill switch on",
            |m, t| {
                drop(m.on_state(TunnelState::Idle {}, t, WALL));
                m.on_kill_switch(K::Active);
            },
            "Error",
            "Kill switch on — internet blocked",
        ),
    ];
    for (name, setup, title, status) in rows {
        let (mut m, t) = model();
        setup(&mut m, t);
        let v = m.view(t);
        assert_eq!(v.card.title, title, "{name}");
        if status.is_empty() {
            assert!(v.status.starts_with("Error: "), "{name}: {}", v.status);
            assert!(
                v.status.ends_with("gave up after 1 attempt"),
                "{name}: {}",
                v.status
            );
        } else {
            assert_eq!(v.status, status, "{name}");
        }
        assert_eq!(v.card.fields.is_empty(), name != "connected", "{name}");
    }
}

/// T12 (AC 4): the connected fields are the status line's three parts; an unknown Profile has
/// none.
#[test]
fn connected_fields_are_the_status_parts() {
    let (mut m, t) = model();
    m.on_state(connected(P1, WALL - 83 * 60), t, WALL);
    let v = m.view(t);
    assert_eq!(
        v.card.fields,
        [
            (CardField::Profile, "Work".to_owned()),
            (CardField::Ip, "10.0.0.2".to_owned()),
            (CardField::Uptime, "up 1h 23m".to_owned()),
        ]
    );
    let joined: Vec<&str> = v.card.fields.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(joined.join(" · "), v.status);
    let (mut m, t) = model();
    m.on_state(connected(UNKNOWN, WALL), t, WALL);
    let v = m.view(t);
    assert_eq!(v.status, "Connected (unknown Profile)");
    assert_eq!(v.card.fields.len(), 0);
}

/// The switch rows the model is in, each checked against the items: the target's item exists
/// and `enabled` is copied from it; without a target the switch is disabled.
fn assert_switch_copies_item(v: &View, ctx: &str) {
    match v.card.switch.target {
        Some(target) => assert_eq!(item_of(v, target), Some(v.card.switch.enabled), "{ctx}"),
        None => assert!(!v.card.switch.enabled, "{ctx}"),
    }
}

/// T13 (AC 5, P11): rows 1–6 of the switch table, each target's `enabled` copied from its item,
/// including a pending click and a Quit wait.
#[test]
fn switch_table_rows() {
    let sw = |on, enabled, target| Switch {
        on,
        enabled,
        target,
    };
    // Row 1: the active Profile's `Disconnect` item.
    let (mut m, t) = model();
    m.on_state(connected(P1, WALL), t, WALL);
    let v = m.view(t);
    assert_eq!(v.card.switch, sw(true, true, Some(MenuId::Profile(id(P1)))));
    assert_switch_copies_item(&v, "row 1");
    // Row 1 while a Quit waits: disabled with its item.
    let _ = m.on_quit_answer(QuitChoice::DisconnectAndQuit, t);
    let v = m.view(t);
    assert_eq!(
        v.card.switch,
        sw(true, false, Some(MenuId::Profile(id(P1))))
    );
    assert_switch_copies_item(&v, "row 1 quitting");
    // Row 2: the active Profile is not listed → `Disconnect`.
    let (mut m, t) = model();
    m.on_state(connected(UNKNOWN, WALL), t, WALL);
    let v = m.view(t);
    assert_eq!(v.card.switch, sw(true, true, Some(MenuId::Disconnect)));
    assert_switch_copies_item(&v, "row 2");
    // Row 3: the reconnecting Profile's `Cancel reconnect` item.
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.on_reconnect(Some(ReconnectView::Waiting {
        profile_id: id(P2),
        attempt: 1,
        until: t + Duration::from_secs(9),
    }));
    let v = m.view(t);
    assert_eq!(v.card.switch, sw(true, true, Some(MenuId::Profile(id(P2)))));
    assert_switch_copies_item(&v, "row 3");
    // Row 4: a sign-in runs → `Cancel sign-in` (a pending click disables the Profile items).
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    let fx = m.on_click(MenuId::Profile(id(P1)), t);
    let Some(Effect::Connect(_, c)) = fx.first().copied() else {
        panic!("{fx:?}")
    };
    m.on_sign_in_started(c);
    let v = m.view(t);
    assert_eq!(v.card.switch, sw(true, true, Some(MenuId::CancelSignIn)));
    assert_switch_copies_item(&v, "row 4");
    // Row 5: idle with a listed Default Profile.
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.set_default(Some(id(P2)));
    let v = m.view(t);
    assert_eq!(
        v.card.switch,
        sw(false, true, Some(MenuId::Profile(id(P2))))
    );
    assert_switch_copies_item(&v, "row 5");
    // Row 5 with a pending click: disabled with its item.
    let fx = m.on_click(MenuId::Profile(id(P1)), t);
    assert!(matches!(fx.as_slice(), [Effect::Connect(..)]), "{fx:?}");
    let v = m.view(t);
    assert_eq!(
        v.card.switch,
        sw(false, false, Some(MenuId::Profile(id(P2))))
    );
    assert_switch_copies_item(&v, "row 5 pending");
    // Row 6: no Default Profile, or one that is not listed, or starting.
    for default in [None, Some(id(UNKNOWN))] {
        let (mut m, t) = model();
        m.on_state(TunnelState::Idle {}, t, WALL);
        m.set_default(default);
        let v = m.view(t);
        assert_eq!(v.card.switch, sw(false, false, None), "{default:?}");
    }
    let (mut m, t) = model();
    m.set_default(Some(id(P1)));
    let v = m.view(t);
    assert_eq!(
        v.card.switch,
        sw(false, false, Some(MenuId::Profile(id(P1))))
    );
    assert_switch_copies_item(&v, "starting");
}

/// T14 (AC 5): while connected the switch's click disconnects; while idle with a Default
/// Profile it connects that Profile.
#[test]
fn switch_click_disconnects_and_connects() {
    let (mut m, t) = model();
    m.on_state(connected(P1, WALL), t, WALL);
    let target = m.view(t).card.switch.target.unwrap();
    let fx = m.on_click(target, t);
    assert!(
        matches!(fx.as_slice(), [Effect::Disconnect(p, _)] if *p == id(P1)),
        "{fx:?}"
    );
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.set_default(Some(id(P2)));
    let target = m.view(t).card.switch.target.unwrap();
    let fx = m.on_click(target, t);
    assert!(
        matches!(fx.as_slice(), [Effect::Connect(p, _)] if *p == id(P2)),
        "{fx:?}"
    );
}

/// T15 (G1, P4): a row id taken from a view drawn while idle does nothing once another
/// Profile connects (its item is disabled since).
#[test]
fn stale_popover_click_does_nothing() {
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    let stale = m.view(t);
    assert_eq!(item_of(&stale, MenuId::Profile(id(P2))), Some(true));
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, WALL);
    let before = m.view(t);
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t), []);
    assert_eq!(m.view(t), before);
}

/// T34: the marked Profile and its dot per state.
#[test]
fn marked_profile_dot_per_state() {
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(m.view(t).card.marked, None);
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, WALL);
    assert_eq!(m.view(t).card.marked, Some((id(P1), Dot::Busy)));
    m.on_state(TunnelState::AwaitingOtp { profile_id: id(P1) }, t, WALL);
    assert_eq!(m.view(t).card.marked, Some((id(P1), Dot::Busy)));
    m.on_state(connected(P1, WALL), t, WALL);
    assert_eq!(m.view(t).card.marked, Some((id(P1), Dot::Up)));
    m.on_state(TunnelState::Disconnecting {}, t, WALL);
    assert_eq!(m.view(t).card.marked, Some((id(P1), Dot::Busy)));
    for view in [
        ReconnectView::Waiting {
            profile_id: id(P2),
            attempt: 1,
            until: t + Duration::from_secs(3),
        },
        ReconnectView::Offline {
            profile_id: id(P2),
            attempt: 1,
        },
        ReconnectView::Attempting {
            profile_id: id(P2),
            attempt: 1,
        },
    ] {
        let (mut m, t) = model();
        m.on_state(TunnelState::Idle {}, t, WALL);
        m.on_reconnect(Some(view));
        assert_eq!(m.view(t).card.marked, Some((id(P2), Dot::Busy)), "{view:?}");
    }
}

/// `empty` follows the `NoProfiles` item: `NoProfiles`, `Unreadable`, or `None` with Profiles.
#[test]
fn empty_kind_follows_the_placeholder() {
    let t = Instant::now();
    let m = UiModel::new(Vec::new(), false, t);
    assert_eq!(m.view(t).empty, Some(EmptyKind::NoProfiles));
    let m = UiModel::new(Vec::new(), true, t);
    assert_eq!(m.view(t).empty, Some(EmptyKind::Unreadable));
    let (m, t) = model();
    assert_eq!(m.view(t).empty, None);
}
