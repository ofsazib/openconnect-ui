//! Task 032 T32, T33: the kill-switch status rows and the `Turn Off Kill Switch` item.

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::killswitch::KillSwitchStatus as K;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const WALL: u64 = 1_800_000_000;

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn model() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let entry = ProfileEntry {
        id: id(P1),
        name: ProfileName::try_from("Work").unwrap(),
        auth: crate::profile::Auth::Password,
        address: None,
    };
    (UiModel::new(vec![entry], false, t0), t0)
}

fn states() -> Vec<(&'static str, TunnelState)> {
    vec![
        ("idle", TunnelState::Idle {}),
        (
            "exited",
            TunnelState::Exited {
                profile_id: id(P1),
                reason: ExitReason::Exited {
                    code_or_signal: ExitKind::Code(1),
                },
                at: 0,
                was_connected: true,
            },
        ),
        (
            "suspended",
            TunnelState::Suspended {
                profile_id: id(P1),
                at: 0,
            },
        ),
        ("disconnecting", TunnelState::Disconnecting {}),
    ]
}

const ITEM: Option<(bool, bool, &str)> = Some((true, false, "Turn Off Kill Switch"));

/// T32: Active / Degraded × {Idle, Exited, Suspended, Disconnecting} → the error icon, the
/// status row of each, the item enabled.
#[test]
fn kill_switch_rows() {
    for (status, text) in [
        (K::Active, "Kill switch on — internet blocked"),
        (K::Degraded, "Kill switch not applied — traffic may leak"),
    ] {
        for (name, state) in states() {
            let (mut m, t) = model();
            m.on_state(state, t, WALL);
            m.on_kill_switch(status);
            let v = m.view(t);
            assert_eq!(
                (v.icon, v.status.as_str()),
                (IconKind::Error, text),
                "{name} {status:?}"
            );
            assert_eq!(v.item(MenuId::KillSwitchOff), ITEM, "{name} {status:?}");
        }
    }
}

#[test]
fn kill_switch_item_rules_per_link_and_state() {
    // Active / Degraded + Connected → no item, the normal row.
    for status in [K::Active, K::Degraded] {
        let (mut m, t) = model();
        m.on_kill_switch(status);
        m.on_state(
            TunnelState::Connected {
                profile_id: id(P1),
                ip: "10.0.0.1".parse().unwrap(),
                since: WALL,
            },
            t,
            WALL,
        );
        let v = m.view(t);
        assert_eq!(v.icon, IconKind::Connected);
        assert_eq!(v.item(MenuId::KillSwitchOff), None, "{status:?}");
        // Connecting → its own row + the item.
        let (mut m, t) = model();
        m.on_kill_switch(status);
        m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, WALL);
        let v = m.view(t);
        assert_eq!(v.status, "Connecting to Work…");
        assert_eq!(v.item(MenuId::KillSwitchOff), ITEM);
        // Reconnect Waiting → its row + the item.
        let (mut m, t) = model();
        m.on_state(TunnelState::Idle {}, t, WALL);
        m.on_kill_switch(status);
        m.on_reconnect(Some(ReconnectView::Waiting {
            profile_id: id(P1),
            attempt: 2,
            until: t + Duration::from_secs(4),
        }));
        let v = m.view(t);
        assert_eq!(v.icon, IconKind::Reconnecting);
        assert_eq!(v.item(MenuId::KillSwitchOff), ITEM);
    }
    // Inactive → no item, the normal row.
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    let v = m.view(t);
    assert_eq!(v.status, "Disconnected");
    assert_eq!(v.item(MenuId::KillSwitchOff), None);
    // Starting (no answer yet) → no item.
    let (mut m, t) = model();
    m.on_kill_switch(K::Active);
    assert_eq!(m.view(t).item(MenuId::KillSwitchOff), None);
    // Link down → `Helper not running`, no item; HelperDown resets the switch to Inactive.
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.on_kill_switch(K::Active);
    m.on_helper_down();
    let v = m.view(t);
    assert_eq!(v.status, "Helper not running");
    assert_eq!(v.item(MenuId::KillSwitchOff), None);
    assert_eq!(m.kill_switch(), K::Inactive);
    // CancelReconnect leaves the switch on: Idle + Active after the cancel → item shown.
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.on_kill_switch(K::Active);
    m.on_reconnect(Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 1,
        until: t + Duration::from_secs(2),
    }));
    assert_eq!(
        m.on_click(MenuId::Profile(id(P1)), t),
        [Effect::CancelReconnect(id(P1))]
    );
    m.on_reconnect(None);
    assert_eq!(m.view(t).item(MenuId::KillSwitchOff), ITEM);
    // A Quit wait disables it.
    let (mut m, t) = model();
    m.on_kill_switch(K::Active);
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, WALL);
    assert_eq!(m.on_click(MenuId::Quit, t), [Effect::AskQuit]);
    m.on_quit_answer(QuitChoice::DisconnectAndQuit, t);
    assert_eq!(
        m.view(t).item(MenuId::KillSwitchOff),
        Some((false, false, "Turn Off Kill Switch"))
    );
    assert_eq!(m.on_click(MenuId::KillSwitchOff, t), []);
}

/// T32 (F6): after `Cancel sign-in` the switch stays and the item is offered.
#[test]
fn kill_switch_item_after_cancel_sign_in() {
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.on_kill_switch(K::Active);
    let fx = m.on_click(MenuId::Profile(id(P1)), t);
    let Some(Effect::Connect(_, c)) = fx.first().copied() else {
        panic!("{fx:?}")
    };
    m.on_sign_in_started(c);
    let cancel = m.on_click(MenuId::CancelSignIn, t);
    assert_eq!(cancel, [Effect::CancelSignIn(c)]);
    m.on_connect_outcome(c, ConnectOutcome::SignInCancelled);
    let v = m.view(t);
    assert_eq!(v.status, "Kill switch on — internet blocked");
    assert_eq!(v.item(MenuId::KillSwitchOff), ITEM);
}

/// T33: the click → `KillSwitchOff` (+ `CancelReconnect` while the policy waits, attempts or
/// is offline); an absent item's click does nothing.
#[test]
fn turn_off_click() {
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(m.on_click(MenuId::KillSwitchOff, t), []);
    m.on_kill_switch(K::Active);
    assert_eq!(
        m.on_click(MenuId::KillSwitchOff, t),
        [Effect::KillSwitchOff]
    );
    m.on_kill_switch(K::Degraded);
    assert_eq!(
        m.on_click(MenuId::KillSwitchOff, t),
        [Effect::KillSwitchOff]
    );
    for view in [
        ReconnectView::Waiting {
            profile_id: id(P1),
            attempt: 1,
            until: t + Duration::from_secs(2),
        },
        ReconnectView::Attempting {
            profile_id: id(P1),
            attempt: 1,
        },
        ReconnectView::Offline {
            profile_id: id(P1),
            attempt: 1,
        },
    ] {
        m.on_reconnect(Some(view));
        assert_eq!(
            m.on_click(MenuId::KillSwitchOff, t),
            [Effect::KillSwitchOff, Effect::CancelReconnect(id(P1))],
            "{view:?}"
        );
    }
    // Connected: no item, the click does nothing.
    let (mut m, t) = model();
    m.on_kill_switch(K::Active);
    m.on_state(
        TunnelState::Connected {
            profile_id: id(P1),
            ip: "10.0.0.1".parse().unwrap(),
            since: WALL,
        },
        t,
        WALL,
    );
    assert_eq!(m.on_click(MenuId::KillSwitchOff, t), []);
}

#[test]
fn menu_id_round_trip() {
    assert_eq!(MenuId::KillSwitchOff.to_string(), "kill_switch_off");
    assert_eq!(
        MenuId::parse("kill_switch_off"),
        Some(MenuId::KillSwitchOff)
    );
    for bad in [
        "Kill_switch_off",
        "kill_switch_off ",
        "killswitchoff",
        "kill_switch",
    ] {
        assert_eq!(MenuId::parse(bad), None, "{bad}");
    }
}

/// T33 (merge with task 027): the `Traffic` line and `Turn Off Kill Switch` never show together;
/// whichever shows sits right under the status line.
#[test]
fn kill_switch_item_and_traffic_line_exclusive() {
    let traffic = Some(crate::traffic::CounterLine::Dash);
    let connected = TunnelState::Connected {
        profile_id: id(P1),
        ip: "10.0.0.1".parse().unwrap(),
        since: WALL,
    };
    let mut rows = states();
    rows.push(("connected", connected));
    for status in [K::Active, K::Degraded] {
        for (name, state) in rows.clone() {
            let (mut m, t) = model();
            m.on_kill_switch(status);
            m.on_state(state, t, WALL);
            m.set_traffic(traffic);
            let v = m.view(t + Duration::from_millis(1));
            let want = if name == "connected" {
                MenuId::Traffic
            } else {
                MenuId::KillSwitchOff
            };
            let other = if want == MenuId::Traffic {
                MenuId::KillSwitchOff
            } else {
                MenuId::Traffic
            };
            assert!(
                matches!(&v.items[1], ItemSpec::Item { id, .. } if *id == want),
                "{status:?} {name}"
            );
            assert_eq!(v.item(other), None, "{status:?} {name}");
        }
    }
}
