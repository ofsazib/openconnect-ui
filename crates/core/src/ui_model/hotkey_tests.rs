//! Task 024 T11 (and plan fix PF1), T12, T28: the hotkey in the menu's view model.

use std::time::{Duration, Instant};

use super::*;
use crate::hotkey::{NothingReason, Shortcut};

const D: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const A: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";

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

/// A model with Profiles `D` (the Default Profile) and `A`, link up with `state`.
fn model(state: TunnelState) -> (UiModel, Instant) {
    let t0 = Instant::now();
    let mut m = UiModel::new(vec![entry(D, "Work"), entry(A, "Home")], false, t0);
    m.set_default(Some(id(D)));
    m.on_state(state, t0, 0);
    (m, t0)
}

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.2".parse().unwrap(),
        since: 0,
    }
}

fn waiting(i: &str, t0: Instant) -> ReconnectView {
    ReconnectView::Waiting {
        profile_id: id(i),
        attempt: 1,
        until: t0 + Duration::from_secs(30),
    }
}

/// T11: each action through the menu path.
#[test]
fn on_hotkey_effects() {
    // Idle + default → the menu Connect of `D`, a pending click.
    let (mut m, t0) = model(TunnelState::Idle {});
    let (action, fx) = m.on_hotkey(t0);
    assert_eq!(action, ToggleAction::Connect(id(D)));
    assert!(matches!(fx.as_slice(), [Effect::Connect(p, _)] if *p == id(D)));
    assert_eq!(m.pending(), Some(Pending::Connect(id(D))));
    // Connected of another Profile → its Disconnect.
    let (mut m, t0) = model(connected(A));
    let (action, fx) = m.on_hotkey(t0);
    assert_eq!(action, ToggleAction::Disconnect(id(A)));
    assert!(matches!(fx.as_slice(), [Effect::Disconnect(p, _)] if *p == id(A)));
    // Connected of an unlisted Profile → the `Disconnect` item.
    let (mut m, t0) = model(connected(UNKNOWN));
    let (_, fx) = m.on_hotkey(t0);
    assert!(matches!(fx.as_slice(), [Effect::Disconnect(p, _)] if *p == id(UNKNOWN)));
    // AwaitingOtp (the code dialog freezes nothing) → Disconnect.
    let (mut m, t0) = model(TunnelState::AwaitingOtp { profile_id: id(D) });
    let (_, fx) = m.on_hotkey(t0);
    assert!(matches!(fx.as_slice(), [Effect::Disconnect(p, _)] if *p == id(D)));
    // Policy waiting → Cancel reconnect.
    let (mut m, t0) = model(TunnelState::Idle {});
    m.on_reconnect(Some(waiting(A, t0)));
    let (_, fx) = m.on_hotkey(t0);
    assert_eq!(fx, [Effect::CancelReconnect(id(A))]);
    // Disconnecting, Down, Starting → nothing.
    let (mut m, t0) = model(TunnelState::Disconnecting {});
    assert_eq!(
        m.on_hotkey(t0),
        (ToggleAction::Nothing(NothingReason::Disconnecting), vec![])
    );
    let (mut m, t0) = model(TunnelState::Idle {});
    m.on_helper_down();
    assert_eq!(
        m.on_hotkey(t0),
        (
            ToggleAction::Nothing(NothingReason::HelperUnavailable),
            vec![]
        )
    );
    let t0 = Instant::now();
    let mut m = UiModel::new(vec![entry(D, "Work")], false, t0);
    m.set_default(Some(id(D)));
    assert_eq!(m.on_hotkey(t0).1, Vec::<Effect>::new());
}

/// PF1: which menu states block which action (T11a–T11j at the model).
#[test]
fn blocked_table() {
    // T11b/c: the password prompt blocks Connect and Disconnect.
    for state in [
        TunnelState::Connecting { profile_id: id(A) },
        TunnelState::Idle {},
    ] {
        let (mut m, t0) = model(state.clone());
        m.set_prompt_open(Some(id(A)));
        assert_eq!(m.frozen_by(), Some(TrustedSkip::PromptOpen));
        assert_eq!(m.on_hotkey(t0).1, Vec::<Effect>::new(), "{state:?}");
    }
    // T11d: the trust flow blocks Connect and Disconnect.
    for state in [TunnelState::Idle {}, connected(A)] {
        let (mut m, t0) = model(state.clone());
        m.set_trust_busy(true);
        assert_eq!(m.on_hotkey(t0).1, Vec::<Effect>::new(), "{state:?}");
    }
    // T11e: a pending click blocks Connect and Disconnect.
    for state in [TunnelState::Idle {}, connected(A)] {
        let (mut m, t0) = model(state.clone());
        assert_ne!(m.on_hotkey(t0).1, Vec::<Effect>::new());
        assert_eq!(m.frozen_by(), Some(TrustedSkip::ClickPending));
        let t1 = t0 + Duration::from_millis(600);
        assert_eq!(m.on_hotkey(t1).1, Vec::<Effect>::new(), "{state:?}");
    }
    // T11f: a Quit wait blocks every action (it needs a busy Tunnel).
    for state in [connected(A), TunnelState::Connecting { profile_id: id(A) }] {
        let (mut m, t0) = model(state.clone());
        assert_ne!(
            m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0),
            Vec::<Effect>::new()
        );
        assert_eq!(m.frozen_by(), Some(TrustedSkip::QuitWaiting));
        assert_eq!(m.on_hotkey(t0).1, Vec::<Effect>::new(), "{state:?}");
    }
    // T11f (review r1 F1): a Quit wait blocks Cancel reconnect too (policy attempting, Tunnel
    // connecting: the reachable Quit-wait shape of a running policy).
    let (mut m, t0) = model(TunnelState::Connecting { profile_id: id(A) });
    m.on_reconnect(Some(ReconnectView::Attempting {
        profile_id: id(A),
        attempt: 1,
    }));
    assert_ne!(
        m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0),
        Vec::<Effect>::new()
    );
    assert_eq!(m.frozen_by(), Some(TrustedSkip::QuitWaiting));
    assert_eq!(
        m.on_hotkey(t0),
        (ToggleAction::CancelReconnect(id(A)), Vec::<Effect>::new())
    );
    // T11g: the trust flow does not block Cancel reconnect.
    let (mut m, t0) = model(TunnelState::Connecting { profile_id: id(A) });
    m.on_reconnect(Some(ReconnectView::Attempting {
        profile_id: id(A),
        attempt: 1,
    }));
    m.set_trust_busy(true);
    // Task 045.02 (D6): the attempt's Tunnel is connecting, so the click also disconnects it.
    let fx = m.on_hotkey(t0).1;
    assert!(
        matches!(fx.as_slice(), [Effect::CancelReconnect(a), Effect::Disconnect(b, _)]
            if *a == id(A) && *b == id(A)),
        "{fx:?}"
    );
    // T11h: a pending click blocks Cancel reconnect.
    let (mut m, t0) = model(connected(A));
    assert_ne!(m.on_click(MenuId::Profile(id(A)), t0), Vec::<Effect>::new());
    m.on_reconnect(Some(waiting(A, t0)));
    assert_eq!(m.on_hotkey(t0).1, Vec::<Effect>::new());
    // T11i: a sign-in (a pending click) → Cancel sign-in of that click.
    let (mut m, t0) = model(TunnelState::Idle {});
    let fx = m.on_click(MenuId::Profile(id(D)), t0);
    let Some(Effect::Connect(_, click)) = fx.first().copied() else {
        panic!("no connect");
    };
    m.on_sign_in_started(click);
    assert_eq!(
        m.on_hotkey(t0),
        (
            ToggleAction::CancelSignIn,
            vec![Effect::CancelSignIn(click)]
        )
    );
    // T11j: Cancel reconnect of an unlisted Profile: no item → nothing.
    let (mut m, t0) = model(TunnelState::Idle {});
    m.on_reconnect(Some(waiting(UNKNOWN, t0)));
    assert_eq!(
        m.on_hotkey(t0),
        (ToggleAction::CancelReconnect(id(UNKNOWN)), vec![])
    );
}

/// T12: no Default Profile (unset or deleted) → nothing and the note for 5 s.
#[test]
fn no_default_note() {
    for default in [None, Some(id(UNKNOWN))] {
        let (mut m, t0) = model(TunnelState::Idle {});
        m.set_default(default);
        let (action, fx) = m.on_hotkey(t0);
        assert_eq!(action, ToggleAction::NoDefault);
        assert_eq!(fx, Vec::<Effect>::new());
        assert_eq!(m.pending(), None);
        for t in [t0, t0 + Duration::from_millis(4_999)] {
            assert_eq!(
                m.view(t).item(MenuId::HotkeyNote),
                Some((false, false, "No default Profile")),
                "{default:?}"
            );
        }
        assert_eq!(m.view(t0 + HOTKEY_NOTE_FOR).item(MenuId::HotkeyNote), None);
        assert!(m.next_deadline(t0).unwrap() <= t0 + HOTKEY_NOTE_FOR);
        assert_eq!(m.next_deadline(t0 + HOTKEY_NOTE_FOR), None);
        // The note sits after the status line.
        let v = m.view(t0);
        assert!(matches!(
            v.items.get(1),
            Some(ItemSpec::Item {
                id: MenuId::HotkeyNote,
                ..
            })
        ));
    }
}

/// T28: the note's id and the key-equivalent hint.
#[test]
fn menu_hint_and_ids() {
    assert_eq!(MenuId::parse("hotkey_note"), Some(MenuId::HotkeyNote));
    assert_eq!(MenuId::HotkeyNote.to_string(), "hotkey_note");
    let s = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
    let (mut m, t0) = model(TunnelState::Idle {});
    assert_eq!(m.view(t0).hint, None);
    let before = m.view(t0);
    m.set_hotkey(Some(s));
    let after = m.view(t0);
    assert_eq!(after.hint, Some((MenuId::Profile(id(D)), s)));
    assert!(!before.same_structure(&after));
    assert!(after.same_structure(&m.view(t0)));
    m.set_default(Some(id(UNKNOWN)));
    assert_eq!(m.view(t0).hint, None);
    m.set_default(None);
    assert_eq!(m.view(t0).hint, None);
}
