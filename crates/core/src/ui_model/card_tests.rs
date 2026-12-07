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
        address: None,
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
        verb: if on {
            SwitchVerb::Disconnect
        } else {
            SwitchVerb::Connect
        },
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
    assert_eq!(
        v.card.switch,
        Switch {
            verb: SwitchVerb::Cancel,
            ..sw(true, true, Some(MenuId::Profile(id(P2))))
        }
    );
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

/// Task 045.01 T1 (AC1, §13 State "fresh start"): a fresh Disconnected card with a Default
/// Profile has no subtitle; the status line stays `Disconnected` (the menu-bar item's text).
#[test]
fn fresh_disconnected_has_no_subtitle() {
    let (mut m, t) = model();
    m.set_default(Some(id(P1)));
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
    let v = m.view(t);
    assert_eq!(v.card.title, "Disconnected");
    assert_eq!(v.status, "Disconnected");
    assert_eq!(v.card.subtitle, None);
}

/// Connected to `p`, then the user's Disconnect: the click, `Disconnecting`, `Idle`, all at `t`.
fn user_disconnect(m: &mut UiModel, p: &str, t: Instant) {
    let _ = m.on_state(connected(p, WALL), t, WALL);
    let fx = m.on_click(MenuId::Profile(id(p)), t);
    let Some(Effect::Disconnect(_, click)) = fx.first().copied() else {
        panic!("{fx:?}")
    };
    m.on_disconnect_done(click);
    let _ = m.on_state(TunnelState::Disconnecting {}, t, WALL);
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
}

/// Task 045.01 T3 (AC2, §13 State "Connected → Disconnected by user").
#[test]
fn user_disconnect_sets_last_connected() {
    let (mut m, t) = model();
    m.set_default(Some(id(P1)));
    user_disconnect(&mut m, P1, t);
    let v = m.view(t);
    assert_eq!(v.card.title, "Disconnected");
    assert_eq!(
        v.card.subtitle.as_deref(),
        Some("Last connected just now · Work")
    );
    // Five minutes on.
    let later = m.view(t + Duration::from_mins(5));
    assert_eq!(
        later.card.subtitle.as_deref(),
        Some("Last connected 5 min ago · Work")
    );
}

/// Task 045.01 T5 (§13 Error path, §8 "deleted since"): the record's Profile deleted → no
/// subtitle; renamed (same id) → the new name.
#[test]
fn deleted_last_profile_hides_subtitle() {
    let (mut m, t) = model();
    m.set_default(Some(id(P2)));
    user_disconnect(&mut m, P1, t);
    m.set_profiles(vec![entry(P2, "Home")], false);
    assert_eq!(m.view(t).card.subtitle, None);
    m.set_profiles(vec![entry(P1, "Q00"), entry(P2, "Home")], false);
    assert_eq!(
        m.view(t).card.subtitle.as_deref(),
        Some("Last connected just now · Q00")
    );
}

/// Task 045.01 T18: the subtitle table. Connected → `None` (the fields); a status line other
/// than the title → that line; the title repeated → the record, else `None`.
#[test]
fn subtitle_table() {
    type Setup = fn(&mut UiModel, Instant);
    let rows: [(&str, Setup, Option<&str>); 8] = [
        ("starting", |_, _| {}, Some("Starting…")),
        (
            "connected",
            |m, t| drop(m.on_state(connected(P1, WALL), t, WALL)),
            None,
        ),
        (
            "keychain locked",
            |m, t| {
                let _ = m.on_state(TunnelState::Idle {}, t, WALL);
                m.set_notice(Notice::KeychainLocked);
            },
            Some("Keychain locked"),
        ),
        (
            "trusted",
            |m, t| {
                let _ = m.on_state(TunnelState::Idle {}, t, WALL);
                m.set_trusted(Some(crate::trust::Ssid::parse("Home").unwrap()));
            },
            None,
        ),
        (
            "disconnecting",
            |m, t| drop(m.on_state(TunnelState::Disconnecting {}, t, WALL)),
            Some("Disconnecting…"),
        ),
        (
            "error",
            |m, t| drop(m.on_state(exited(P1), t, WALL)),
            Some("Error: openconnect exited"),
        ),
        (
            "idle, record",
            |m, t| user_disconnect(m, P1, t),
            Some("Last connected just now · Work"),
        ),
        (
            "idle, no record",
            |m, t| drop(m.on_state(TunnelState::Idle {}, t, WALL)),
            None,
        ),
    ];
    for (name, setup, want) in rows {
        let (mut m, t) = model();
        m.set_default(Some(id(P1)));
        setup(&mut m, t);
        let v = m.view(t);
        if name == "trusted" {
            // The Trusted network text differs from the title: it is the subtitle.
            assert_ne!(v.status, v.card.title, "{name}");
            assert_eq!(
                v.card.subtitle.as_deref(),
                Some(v.status.as_str()),
                "{name}"
            );
            continue;
        }
        assert_eq!(v.card.subtitle.as_deref(), want, "{name}: {}", v.status);
    }
}

/// Task 045.01 T19: the record is written when the state leaves `Connected` (to `Idle`,
/// `Exited`, `Suspended`, `Disconnecting`), and only then; a later session replaces it; a
/// Helper-link loss writes none (Known limit K2).
#[test]
fn last_connected_written_on_leaving_connected_only() {
    let suspended = TunnelState::Suspended {
        profile_id: id(P1),
        at: 0,
    };
    for (name, next) in [
        ("idle", TunnelState::Idle {}),
        ("exited", exited(P1)),
        ("suspended", suspended),
        ("disconnecting", TunnelState::Disconnecting {}),
    ] {
        let (mut m, t) = model();
        let _ = m.on_state(connected(P1, WALL), t, WALL);
        let _ = m.on_state(next, t, WALL);
        assert_eq!(m.last_connected, Some((id(P1), t)), "{name}");
    }
    let none: [(&str, TunnelState, TunnelState); 3] = [
        (
            "connecting → idle",
            TunnelState::Connecting { profile_id: id(P1) },
            TunnelState::Idle {},
        ),
        ("idle → idle", TunnelState::Idle {}, TunnelState::Idle {}),
        (
            "awaiting otp → exited",
            TunnelState::AwaitingOtp { profile_id: id(P1) },
            exited(P1),
        ),
    ];
    for (name, a, b) in none {
        let (mut m, t) = model();
        let _ = m.on_state(a, t, WALL);
        let _ = m.on_state(b, t, WALL);
        assert_eq!(m.last_connected, None, "{name}");
    }
    // A later session replaces the record.
    let (mut m, t) = model();
    user_disconnect(&mut m, P1, t);
    let t2 = t + Duration::from_secs(10);
    user_disconnect(&mut m, P2, t2);
    assert_eq!(m.last_connected, Some((id(P2), t2)));
    // Connected → Helper down → Idle: no record.
    let (mut m, t) = model();
    m.set_default(Some(id(P1)));
    let _ = m.on_state(connected(P1, WALL), t, WALL);
    m.on_helper_down();
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(m.last_connected, None);
    assert_eq!(m.view(t).card.subtitle, None);
}

/// Task 045.01 T20: while the record shows, the next deadline is its next minute under one
/// hour, then its next hour; none while connected.
#[test]
fn last_connected_ticks_each_minute_then_hour() {
    let s = Duration::from_secs;
    let (mut m, t) = model();
    user_disconnect(&mut m, P1, t);
    // `t` is the record's instant (the uptime anchor of `connected(_, WALL)` is `t` too).
    assert_eq!(m.next_deadline(t + s(10)), Some(t + s(60)));
    assert_eq!(m.next_deadline(t + s(59 * 60 + 30)), Some(t + s(3600)));
    assert_eq!(m.next_deadline(t + s(61 * 60)), Some(t + s(7200)));
    // Connected (anchor `t + 10 s`): the uptime step, not the record's `t + 11 min`.
    let _ = m.on_state(connected(P1, WALL), t + s(10), WALL);
    assert_eq!(
        m.next_deadline(t + s(10 * 60 + 55)),
        Some(t + s(11 * 60 + 10))
    );
}

/// Task 045.04 AC2, §8: Disconnected with Profiles listed and no Default Profile, the subtitle
/// is the hint and the switch stays disabled with no target; it replaces the last-connected
/// line. A Default Profile (one Profile or two), a status line other than the title, a busy
/// state and the empty list show no hint.
#[test]
fn no_default_hint_subtitle() {
    // No Default, fresh Idle: the hint, the switch disabled.
    let (mut m, t) = model();
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
    let v = m.view(t);
    assert_eq!(v.status, "Disconnected");
    assert_eq!(v.card.subtitle.as_deref(), Some(text::NO_DEFAULT_HINT));
    assert_eq!(
        text::NO_DEFAULT_HINT,
        "Choose a Profile below, or set a Default in Settings."
    );
    assert!(!v.card.switch.enabled);
    assert_eq!(v.card.switch.target, None);
    // No Default after a user Disconnect: the hint wins over the last-connected line.
    let (mut m, t) = model();
    user_disconnect(&mut m, P1, t);
    assert_eq!(
        m.view(t).card.subtitle.as_deref(),
        Some(text::NO_DEFAULT_HINT)
    );
    // A Default that names no listed Profile counts as none.
    let (mut m, t) = model();
    m.set_default(Some(id(UNKNOWN)));
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(
        m.view(t).card.subtitle.as_deref(),
        Some(text::NO_DEFAULT_HINT)
    );
    // One Profile set as Default: no hint, the switch enabled.
    let t = Instant::now();
    let mut one = UiModel::new(vec![entry(P1, "Work")], false, t);
    one.set_default(Some(id(P1)));
    let _ = one.on_state(TunnelState::Idle {}, t, WALL);
    let v = one.view(t);
    assert_eq!(v.card.subtitle, None);
    assert!(v.card.switch.enabled);
    // Two Profiles, one Default: no hint.
    let (mut m, t) = model();
    m.set_default(Some(id(P2)));
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(m.view(t).card.subtitle, None);
    // No Default but another status line (Keychain locked, Error, Connected): that line or
    // the fields, never the hint.
    let (mut m, t) = model();
    let _ = m.on_state(TunnelState::Idle {}, t, WALL);
    m.set_notice(Notice::KeychainLocked);
    assert_eq!(m.view(t).card.subtitle.as_deref(), Some("Keychain locked"));
    let (mut m, t) = model();
    let _ = m.on_state(exited(P1), t, WALL);
    assert_ne!(
        m.view(t).card.subtitle.as_deref(),
        Some(text::NO_DEFAULT_HINT)
    );
    let (mut m, t) = model();
    let _ = m.on_state(connected(P1, WALL), t, WALL);
    assert_eq!(m.view(t).card.subtitle, None);
    // No Profiles (the empty state's `Add Profile…` row): no hint.
    let t = Instant::now();
    let mut empty = UiModel::new(Vec::new(), false, t);
    let _ = empty.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(empty.view(t).card.subtitle, None);
}
