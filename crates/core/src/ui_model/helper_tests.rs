//! Task 029 UM-*: the Helper install model in the menu (items, status row, the Connect gate).

use std::time::Instant;

use super::*;
use crate::helper_setup::{FailCode, HelperHealth as H, HelperOp, InstallOutcome};
use crate::ipc::Version;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const WALL: u64 = 1_800_000_000;
const APP: Version = Version {
    major: 0,
    minor: 1,
    patch: 0,
};
const OLD: Version = Version {
    major: 0,
    minor: 0,
    patch: 9,
};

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

fn idle_with(h: H) -> (UiModel, Instant) {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Idle {}, t0, WALL);
    m.on_helper_check(h);
    (m, t0)
}

fn outdated() -> H {
    H::Outdated {
        helper: Some(OLD),
        app: APP,
    }
}

fn profile_enabled(m: &UiModel, t: Instant) -> bool {
    m.view(t).item(MenuId::Profile(id(P1))).unwrap().0
}

/// UM-missing-menu (AC 1).
#[test]
fn missing_helper_menu() {
    let (mut m, t0) = model();
    m.on_helper_down();
    m.on_helper_check(H::Missing);
    let v = m.view(t0);
    assert_eq!(v.status, "Install the Helper to connect");
    assert_eq!(v.icon, IconKind::Error);
    assert_eq!(
        v.item(MenuId::Status),
        Some((false, false, "Install the Helper to connect"))
    );
    assert_eq!(
        v.item(MenuId::HelperAction),
        Some((true, false, "Install Helper…"))
    );
    assert!(!profile_enabled(&m, t0));
    // Items order: status, then the install item.
    assert!(matches!(
        &v.items[1],
        ItemSpec::Item {
            id: MenuId::HelperAction,
            ..
        }
    ));
    // `Down` with any other health keeps the old status.
    m.on_helper_check(H::NotResponding);
    assert_eq!(m.view(t0).status, HELPER_DOWN_TEXT);
    assert_eq!(m.view(t0).item(MenuId::HelperAction), None);
}

/// UM-outdated-blocks-connect (AC 1, AC 4).
#[test]
fn outdated_blocks_connect_ok_enables() {
    let (mut m, t0) = idle_with(outdated());
    assert!(!profile_enabled(&m, t0));
    assert_eq!(
        m.view(t0).item(MenuId::HelperAction),
        Some((true, false, "Update Helper…"))
    );
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    m.on_helper_check(H::Ok(APP));
    assert!(profile_enabled(&m, t0));
    assert_eq!(m.view(t0).item(MenuId::HelperAction), None);
}

/// UM-request-effects, UM-second-click-ignored (AC 2, §8).
#[test]
fn install_click_and_second_click() {
    let (mut m, t0) = model();
    m.on_helper_down();
    m.on_helper_check(H::Missing);
    assert_eq!(
        m.on_click(MenuId::HelperAction, t0),
        [Effect::HelperOp(HelperOp::Install)]
    );
    assert_eq!(
        m.view(t0).item(MenuId::HelperAction),
        Some((false, false, "Installing…"))
    );
    assert_eq!(m.on_click(MenuId::HelperAction, t0), []);
    assert_eq!(m.on_helper_request(HelperOp::Install), []);
}

/// UM-mismatch-update (AC 4).
#[test]
fn mismatch_offers_update() {
    let (mut m, t0) = idle_with(H::Ok(APP));
    m.on_helper_check(outdated());
    assert_eq!(
        m.on_click(MenuId::HelperAction, t0),
        [Effect::HelperOp(HelperOp::Update)]
    );
}

/// UM-state-*: the (state, event) rows of §13.
#[test]
fn state_matrix() {
    // missing / Install → Installing → ok
    let (mut m, t0) = model();
    m.on_helper_down();
    m.on_helper_check(H::Missing);
    m.on_click(MenuId::HelperAction, t0);
    assert_eq!(
        m.on_helper_done(HelperOp::Install, InstallOutcome::Done),
        [Effect::CheckHelper, Effect::NudgeLink]
    );
    m.on_helper_check(H::Ok(APP));
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert!(profile_enabled(&m, t0));
    assert_eq!(m.view(t0).item(MenuId::HelperAction), None);
    // ok / mismatch → outdated; outdated / Update → ok
    m.on_helper_check(outdated());
    assert_eq!(
        m.on_helper_request(HelperOp::Update),
        [Effect::HelperOp(HelperOp::Update)]
    );
    m.on_helper_done(HelperOp::Update, InstallOutcome::Done);
    m.on_helper_check(H::Ok(APP));
    assert!(profile_enabled(&m, t0));
    // ok / Remove → missing
    assert_eq!(
        m.on_helper_request(HelperOp::Remove),
        [Effect::HelperOp(HelperOp::Remove)]
    );
    assert_eq!(
        m.view(t0).item(MenuId::HelperAction),
        Some((false, false, "Removing…"))
    );
    m.on_helper_done(HelperOp::Remove, InstallOutcome::Done);
    m.on_helper_check(H::Missing);
    assert_eq!(
        m.view(t0).item(MenuId::HelperAction),
        Some((true, false, "Install Helper…"))
    );
    // Installing / cancelled → missing
    m.on_click(MenuId::HelperAction, t0);
    assert_eq!(
        m.on_helper_done(HelperOp::Install, InstallOutcome::Cancelled),
        []
    );
    assert_eq!(m.helper().health(), H::Missing);
    assert_eq!(
        m.view(t0).item(MenuId::HelperAction),
        Some((true, false, "Install Helper…"))
    );
    assert_eq!(m.view(t0).item(MenuId::HelperNote), None);
}

/// UM-fail-note (AC 6).
#[test]
fn failure_note_item() {
    let (mut m, t0) = idle_with(H::Missing);
    m.on_helper_request(HelperOp::Install);
    m.on_helper_done(HelperOp::Install, InstallOutcome::Failed(FailCode(3)));
    assert_eq!(
        m.view(t0).item(MenuId::HelperNote),
        Some((false, false, "Helper install failed (exit 3)"))
    );
    assert_eq!(m.on_click(MenuId::HelperNote, t0), []);
    m.on_helper_request(HelperOp::Install);
    assert_eq!(m.view(t0).item(MenuId::HelperNote), None);
    let (mut r, t1) = idle_with(H::Ok(APP));
    r.on_helper_request(HelperOp::Remove);
    r.on_helper_done(HelperOp::Remove, InstallOutcome::Failed(FailCode(3)));
    assert_eq!(
        r.view(t1).item(MenuId::HelperNote),
        Some((false, false, "Helper removal failed (exit 3)"))
    );
}

/// UM-not-responding (D3).
#[test]
fn not_responding_adds_no_tray_item() {
    let (m, t0) = idle_with(H::NotResponding);
    assert_eq!(m.view(t0).item(MenuId::HelperAction), None);
    assert!(profile_enabled(&m, t0));
    let row = m.helper_row();
    assert_eq!(row.install, Some((HelperOp::Install, "Install…")));
    assert!(row.remove);
}

/// UM-connect-entries-gated (plan fix F1): every model path that starts a user Connect × every
/// blocking Helper state → no Connect; control rows with `Ok`, `Checking`, `NotResponding`.
#[test]
fn connect_entries_gated() {
    type Entry = fn(&mut UiModel, Instant) -> bool;
    type Setup = fn(&mut UiModel);
    let entries: [(&str, Entry); 5] = [
        ("menu click", |m, t| {
            m.on_click(MenuId::Profile(id(P1)), t)
                .iter()
                .any(|e| matches!(e, Effect::Connect(..)))
        }),
        ("hotkey", |m, t| {
            m.set_default(Some(id(P1)));
            m.on_hotkey(t)
                .1
                .iter()
                .any(|e| matches!(e, Effect::Connect(..)))
        }),
        ("launch connect", |m, t| {
            m.on_launch_connect(id(P1), t)
                .iter()
                .any(|e| matches!(e, Effect::Connect(..)))
        }),
        ("password prompt", |m, _| {
            m.begin_prompt_connect(id(P1)).is_some()
        }),
        // The trust flow's `TrustEffect::Connect` runs as this click in the controller.
        ("trust accept", |m, t| {
            m.on_click(MenuId::Profile(id(P1)), t)
                .iter()
                .any(|e| matches!(e, Effect::Connect(..)))
        }),
    ];
    let blocking: [(&str, Setup); 6] = [
        ("missing", |m| m.on_helper_check(H::Missing)),
        ("outdated", |m| m.on_helper_check(outdated())),
        ("outdated unknown", |m| {
            m.on_helper_check(H::Outdated {
                helper: None,
                app: APP,
            });
        }),
        ("installing", |m| {
            m.on_helper_check(H::Missing);
            m.on_helper_request(HelperOp::Install);
        }),
        ("updating", |m| {
            m.on_helper_check(outdated());
            m.on_helper_request(HelperOp::Update);
        }),
        ("removing", |m| {
            m.on_helper_check(H::Ok(APP));
            m.on_helper_request(HelperOp::Remove);
        }),
    ];
    let allowed: [(&str, Setup); 3] = [
        ("ok", |m| m.on_helper_check(H::Ok(APP))),
        ("checking", |_| {}),
        ("not responding", |m| m.on_helper_check(H::NotResponding)),
    ];
    for (entry, run) in entries {
        for (state, setup) in blocking {
            let (mut m, t0) = model();
            m.on_state(TunnelState::Idle {}, t0, WALL);
            setup(&mut m);
            assert!(!run(&mut m, t0), "{entry} while {state}");
            assert_eq!(m.pending(), None, "{entry} while {state}");
        }
        for (state, setup) in allowed {
            let (mut m, t0) = model();
            m.on_state(TunnelState::Idle {}, t0, WALL);
            setup(&mut m);
            assert!(run(&mut m, t0), "{entry} while {state}");
        }
    }
}

/// UM-hotkey-blocked (sibling): a hotkey press while missing does nothing.
#[test]
fn hotkey_blocked_while_missing() {
    let (mut m, t0) = idle_with(H::Missing);
    m.set_default(Some(id(P1)));
    let (_, fx) = m.on_hotkey(t0);
    assert_eq!(fx, []);
}

/// A Disconnect stays available while the Helper is outdated (D4: only items that would
/// connect are gated).
#[test]
fn disconnect_not_gated() {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t0, WALL);
    m.on_helper_check(outdated());
    assert!(profile_enabled(&m, t0));
    assert!(matches!(
        m.on_click(MenuId::Profile(id(P1)), t0).as_slice(),
        [Effect::Disconnect(..)]
    ));
}

/// Quit waiting refuses a Helper request from Settings.
#[test]
fn request_refused_while_quitting() {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t0, WALL);
    m.on_helper_check(H::Ok(APP));
    m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    assert_eq!(m.on_helper_request(HelperOp::Remove), []);
}

/// The two new menu ids round-trip.
#[test]
fn helper_menu_ids_round_trip() {
    for m in [MenuId::HelperAction, MenuId::HelperNote] {
        assert_eq!(MenuId::parse(&m.to_string()), Some(m));
    }
    assert_eq!(MenuId::HelperAction.to_string(), "helper_action");
    assert_eq!(MenuId::HelperNote.to_string(), "helper_note");
    assert_eq!(MenuId::parse("Helper_action"), None);
}

/// Task 029.01 D3: `Uninstall` disconnects a connecting, code-waiting or connected Tunnel first,
/// then requests the op; an idle Tunnel gets only the op.
#[test]
fn uninstall_confirm_disconnects_first() {
    let states = [
        TunnelState::Connecting { profile_id: id(P1) },
        TunnelState::AwaitingOtp { profile_id: id(P1) },
    ];
    for state in states {
        let (mut m, t0) = model();
        m.on_state(state.clone(), t0, WALL);
        m.on_helper_check(H::Ok(APP));
        let fx = m.on_uninstall_confirm();
        assert!(
            matches!(
                fx.as_slice(),
                [Effect::Disconnect(p, _), Effect::HelperOp(HelperOp::Uninstall)] if *p == id(P1)
            ),
            "{state:?}: {fx:?}"
        );
    }
    let (mut m, _) = idle_with(H::Ok(APP));
    assert_eq!(
        m.on_uninstall_confirm(),
        [Effect::HelperOp(HelperOp::Uninstall)]
    );
}

/// Task 029.01 D3: a Profile the Reconnect policy waits for is cancelled first.
#[test]
fn uninstall_confirm_cancels_a_reconnect() {
    let (mut m, t0) = idle_with(H::Missing);
    m.on_reconnect(Some(crate::reconnect::ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 1,
        until: t0 + Duration::from_secs(5),
    }));
    assert_eq!(
        m.on_uninstall_confirm(),
        [
            Effect::CancelReconnect(id(P1)),
            Effect::HelperOp(HelperOp::Uninstall)
        ]
    );
}

/// Task 029.01 §13.8 (UM): while Uninstall runs, the row's button is disabled, the tray item
/// reads `Uninstalling…` (disabled) and a second request or confirm does nothing.
#[test]
fn uninstall_running_disables_the_button_and_a_second_click() {
    let (mut m, t0) = idle_with(H::Ok(APP));
    assert_eq!(
        m.on_uninstall_confirm(),
        [Effect::HelperOp(HelperOp::Uninstall)]
    );
    assert!(!m.helper_row().uninstall_enabled);
    assert_eq!(m.helper().running(), Some(HelperOp::Uninstall));
    let v = m.view(t0);
    let (enabled, _, label) = v.item(MenuId::HelperAction).unwrap();
    assert!(!enabled);
    assert_eq!(label, "Uninstalling…");
    assert_eq!(m.on_uninstall_confirm(), []);
    assert_eq!(m.on_helper_request(HelperOp::Uninstall), []);
    assert_eq!(m.on_helper_request(HelperOp::Remove), []);
    // The op's Done → FinishUninstall; a Failed one → its note and a check.
    assert_eq!(
        m.on_helper_done(HelperOp::Uninstall, InstallOutcome::Done),
        [Effect::FinishUninstall]
    );
    let (mut m, _) = idle_with(H::Ok(APP));
    m.on_uninstall_confirm();
    assert_eq!(
        m.on_helper_done(HelperOp::Uninstall, InstallOutcome::Failed(FailCode(3))),
        [Effect::CheckHelper]
    );
    assert_eq!(
        m.helper_row().note.as_deref(),
        Some("Uninstall failed (exit 3)")
    );
}

/// Task 029.01: a waiting Quit refuses the confirm.
#[test]
fn uninstall_confirm_refused_while_quitting() {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t0, WALL);
    m.on_helper_check(H::Ok(APP));
    m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    assert_eq!(m.on_uninstall_confirm(), []);
}
