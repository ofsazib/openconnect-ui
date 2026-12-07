//! Task 045: the Settings window's live card (state line, uptime, Connect/Disconnect button).

#![allow(
    clippy::many_single_char_names,
    reason = "test code: short names for the model, the time and the button"
)]

use std::time::Instant;

use super::live::{ConnectButton, LiveCard};
use super::text;
use crate::ipc::TunnelState;
use crate::profile::{Auth, ProfileId, ProfileName};
use crate::ui_model::{Dot, IconKind, MenuId, ProfileEntry, UiModel};

fn pid(n: usize) -> ProfileId {
    ProfileId::parse(&format!("aaaaaaaa-aaaa-4aaa-8aaa-{n:012}")).unwrap()
}

fn model(n: usize) -> (UiModel, Instant) {
    let t = Instant::now();
    let entries = (0..n)
        .map(|i| ProfileEntry {
            id: pid(i),
            name: ProfileName::try_from(format!("P{i:02}").as_str()).unwrap(),
            auth: Auth::Password,
            address: None,
        })
        .collect();
    let mut m = UiModel::new(entries, false, t);
    let _ = m.on_state(TunnelState::Idle {}, t, 0);
    (m, t)
}

fn connected(m: &mut UiModel, t: Instant) {
    let _ = m.on_state(
        TunnelState::Connected {
            profile_id: pid(0),
            ip: "10.0.0.7".parse().unwrap(),
            since: 0,
        },
        t,
        0,
    );
}

/// The live card of each Connection state the window draws, and what the model's own items
/// say for `id` (enabled, checked).
fn card_and_item(m: &UiModel, t: Instant, id: ProfileId) -> (LiveCard, Option<(bool, bool)>) {
    let view = m.view(t);
    let item = view.item(MenuId::Profile(id)).map(|(e, c, _)| (e, c));
    (LiveCard::of(&view), item)
}

/// AC3 (Q3): the button of each selection (closed table): checked → `Disconnect`; listed and
/// not checked → `Connect`; `enabled` is the item's; no selection or an unlisted id → `None`.
#[test]
fn connect_button_table() {
    let (mut m, t) = model(2);
    // Idle: both listed, not checked.
    let (card, item) = card_and_item(&m, t, pid(0));
    let (enabled, checked) = item.unwrap();
    assert!(!checked);
    assert_eq!(
        card.connect_button(Some(pid(0))),
        Some(ConnectButton {
            label: text::CONNECT,
            enabled,
            target: MenuId::Profile(pid(0)),
        })
    );
    assert_eq!(card.connect_button(None), None);
    assert_eq!(card.connect_button(Some(pid(9))), None, "no menu item");
    // Connected to P00: its item is checked → Disconnect; P01 → Connect with its own enabled.
    connected(&mut m, t);
    let (card, item) = card_and_item(&m, t, pid(0));
    assert_eq!(item.map(|(_, c)| c), Some(true));
    let b = card.connect_button(Some(pid(0))).unwrap();
    assert_eq!(
        (b.label, b.enabled, b.target),
        (text::DISCONNECT, item.unwrap().0, MenuId::Profile(pid(0)))
    );
    let (card, item) = card_and_item(&m, t, pid(1));
    let b = card.connect_button(Some(pid(1))).unwrap();
    assert_eq!(
        (b.label, b.enabled),
        (text::CONNECT, item.unwrap().0),
        "other Profile"
    );
    // Every state: `enabled` follows the item (a disabled item gives a disabled button).
    for state in [
        TunnelState::Connecting { profile_id: pid(0) },
        TunnelState::AwaitingOtp { profile_id: pid(0) },
        TunnelState::Disconnecting {},
    ] {
        let _ = m.on_state(state.clone(), t, 0);
        for id in [pid(0), pid(1)] {
            let (card, item) = card_and_item(&m, t, id);
            match (card.connect_button(Some(id)), item) {
                (Some(b), Some((e, c))) => {
                    assert_eq!(b.enabled, e, "{state:?} {id:?}");
                    let want = if c { text::DISCONNECT } else { text::CONNECT };
                    assert_eq!(b.label, want, "{state:?} {id:?}");
                }
                (None, None) => {}
                other => panic!("{state:?} {id:?}: {other:?}"),
            }
        }
    }
}

/// AC3 / F4: the state line of the selected Profile, by its dot (closed table), with the
/// uptime only while it is `Up`.
#[test]
fn state_line_table() {
    let (mut m, t) = model(2);
    let (card, _) = card_and_item(&m, t, pid(0));
    assert_eq!(card.state_line(Some(pid(0))), text::NOT_CONNECTED);
    assert_eq!(card.state_line(None), text::NOT_CONNECTED);
    assert_eq!(card.uptime(Some(pid(0))), None);
    assert_eq!(card.headline(), "Disconnected");

    connected(&mut m, t);
    let (card, _) = card_and_item(&m, t, pid(0));
    assert_eq!(card.dot(pid(0)), Dot::Up);
    assert_eq!(card.state_line(Some(pid(0))), "Connected · 10.0.0.7");
    assert_eq!(card.uptime(Some(pid(0))), Some("up 0m"));
    assert_eq!(card.headline(), "Connected · P00");
    // The other Profile is not connected.
    assert_eq!(card.state_line(Some(pid(1))), text::NOT_CONNECTED);
    assert_eq!(card.uptime(Some(pid(1))), None);
    assert_eq!(card.dot(pid(1)), Dot::Off);

    // Busy states (Connecting, AwaitingOtp, Disconnecting): the status line, no uptime.
    for state in [
        TunnelState::Connecting { profile_id: pid(0) },
        TunnelState::AwaitingOtp { profile_id: pid(0) },
        TunnelState::Disconnecting {},
    ] {
        let _ = m.on_state(state.clone(), t, 0);
        let view = m.view(t);
        let card = LiveCard::of(&view);
        assert_eq!(card.dot(pid(0)), Dot::Busy, "{state:?}");
        assert_eq!(card.state_line(Some(pid(0))), view.status, "{state:?}");
        assert_ne!(card.state_line(Some(pid(0))), text::NOT_CONNECTED);
        assert_eq!(card.uptime(Some(pid(0))), None, "{state:?}");
        assert_eq!(card.state_line(Some(pid(1))), text::NOT_CONNECTED);
    }
}

/// The live card copies the menu card's title, icon and marked Profile.
#[test]
fn live_card_follows_menu_card() {
    let (mut m, t) = model(1);
    connected(&mut m, t);
    let view = m.view(t);
    let card = LiveCard::of(&view);
    assert_eq!(card.title, view.card.title);
    assert_eq!(card.icon, IconKind::Connected);
    assert_eq!(card.marked, Some((pid(0), Dot::Up)));
    assert_eq!(card.fields, view.card.fields);
}

/// The text helpers of the restyled window.
#[test]
fn count_and_timeout_lines() {
    assert_eq!(text::profiles_count(0), "0 profiles");
    assert_eq!(text::profiles_count(1), "1 profile");
    assert_eq!(text::profiles_count(3), "3 profiles");
    assert_eq!(text::timeout_line(Some(300)), "openconnect timeout 300 s");
    assert_eq!(text::timeout_line(None), "openconnect default timeout");
}
