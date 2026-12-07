//! Task 045.02: the status card's traffic line, reconnect line, Cancel click and Failed action.

#![allow(
    clippy::assert_is_empty,
    reason = "test code: effect lists checked empty"
)]

use std::time::{Duration, Instant};

use super::*;
use crate::helper_setup::HelperHealth as H;
use crate::ipc::ExitKind;
use crate::killswitch::KillSwitchStatus as K;
use crate::popover::{PopoverModel, TRAFFIC_H};
use crate::profile::Fingerprint;
use crate::traffic::{CounterLine, Totals};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const WALL: u64 = 1_800_000_000;
const TOTALS: Totals = Totals {
    bytes_in: 5_242_880,
    bytes_out: 1536,
};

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

fn pin() -> Fingerprint {
    Fingerprint::try_from(PIN).unwrap()
}

fn exit_code() -> ExitReason {
    ExitReason::Exited {
        code_or_signal: ExitKind::Code(1),
    }
}

fn exited_at(i: &str, reason: ExitReason, at: u64) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason,
        at,
        was_connected: true,
    }
}

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.2".parse().unwrap(),
        since: WALL,
    }
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "test helper: the view is passed as on_reconnect's Option"
)]
fn gave_up(reason: GiveUpReason) -> Option<ReconnectView> {
    Some(ReconnectView::GaveUp {
        reason,
        attempts: 8,
    })
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "test helper: the view is passed as on_reconnect's Option"
)]
fn waiting(attempt: u32, until: Instant) -> Option<ReconnectView> {
    Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt,
        until,
    })
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "test helper: the view is passed as on_reconnect's Option"
)]
fn attempting(attempt: u32) -> Option<ReconnectView> {
    Some(ReconnectView::Attempting {
        profile_id: id(P1),
        attempt,
    })
}

/// T4 (AC 1, §8 statistics missing, §13 error paths): the traffic line only while connected to
/// a listed Profile with a reading.
#[test]
fn traffic_line_per_counter() {
    let (mut m, t) = model();
    m.on_state(connected(P1), t, WALL);
    m.set_traffic(Some(CounterLine::Totals(TOTALS)));
    let with = m.view(t);
    assert_eq!(with.card.traffic, Some(TOTALS));
    let pop_with = PopoverModel::of(&with);
    assert_eq!(
        pop_with.traffic,
        Some((
            "↑ 1.5 KB  ↓ 5.0 MB".to_owned(),
            "Sent 1.5 KB, received 5.0 MB".to_owned()
        ))
    );
    m.set_traffic(Some(CounterLine::Dash));
    let dash = m.view(t);
    assert_eq!(dash.card.traffic, None, "no reading: hidden, not 0 B");
    let pop_dash = PopoverModel::of(&dash);
    assert_eq!(pop_dash.traffic, None);
    assert!((pop_with.height() - pop_dash.height() - TRAFFIC_H).abs() < f32::EPSILON);
    m.set_traffic(None);
    assert_eq!(m.view(t).card.traffic, None);
    // A reading but no connected Tunnel: hidden.
    let others = [
        TunnelState::Idle {},
        TunnelState::Connecting { profile_id: id(P1) },
        TunnelState::Disconnecting {},
        exited_at(P1, exit_code(), 1),
    ];
    for s in others {
        let (mut m, t) = model();
        m.on_state(s.clone(), t, WALL);
        m.set_traffic(Some(CounterLine::Totals(TOTALS)));
        assert_eq!(m.view(t).card.traffic, None, "{s:?}");
    }
    // Connected to a Profile that is not listed: no fields, no line.
    let (mut m, t) = model();
    m.on_state(connected("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9"), t, WALL);
    m.set_traffic(Some(CounterLine::Totals(TOTALS)));
    assert_eq!(m.view(t).card.traffic, None);
}

/// T5 (Q4, D2): each reason's kind and each status row's failure.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table of status rows")]
fn failure_kind_table() {
    use FailureKind as F;
    type Setup = fn(&mut UiModel, Instant);
    type Failure = (F, Option<ProfileId>);
    let exits = [
        (ExitReason::AuthFailed, F::AuthRejected),
        (
            ExitReason::CertMismatch { pin: pin() },
            F::FingerprintChanged,
        ),
        (
            ExitReason::CertUntrusted { pin: pin() },
            F::FingerprintChanged,
        ),
        (ExitReason::CookieRejected, F::Other),
        (ExitReason::UnexpectedPrompt, F::Other),
        (ExitReason::OtpTimeout, F::Other),
        (exit_code(), F::Other),
    ];
    for (r, k) in &exits {
        assert_eq!(failure_of_exit(r), *k, "{r:?}");
    }
    let give_ups = [
        (GiveUpReason::AuthFailed, F::AuthRejected),
        (GiveUpReason::CertUntrusted, F::FingerprintChanged),
        (GiveUpReason::CertMismatch, F::FingerprintChanged),
        (GiveUpReason::TooManyFailures, F::Other),
        (GiveUpReason::BudgetExceeded, F::Other),
        (GiveUpReason::NoPassword, F::Other),
        (GiveUpReason::KeychainLocked, F::Other),
        (GiveUpReason::KeychainDenied, F::Other),
        (GiveUpReason::NoFingerprint, F::Other),
        (GiveUpReason::OtpNeeded, F::Other),
        (GiveUpReason::SignInNeeded, F::Other),
    ];
    for (r, k) in give_ups {
        assert_eq!(failure_of_give_up(r), k, "{r:?}");
    }

    let rows: [(&str, Setup, Option<Failure>); 20] = [
        ("starting", |_, _| {}, None),
        (
            "plain idle",
            |m, t| drop(m.on_state(TunnelState::Idle {}, t, WALL)),
            None,
        ),
        (
            "sign-in",
            |m, t| {
                m.on_state(TunnelState::Idle {}, t, WALL);
                let fx = m.on_click(MenuId::Profile(id(P1)), t);
                let Some(Effect::Connect(_, c)) = fx.first().copied() else {
                    panic!("{fx:?}")
                };
                m.on_sign_in_started(c);
            },
            None,
        ),
        (
            "otp",
            |m, t| drop(m.on_state(TunnelState::AwaitingOtp { profile_id: id(P1) }, t, WALL)),
            None,
        ),
        (
            "waiting",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(waiting(1, t + Duration::from_secs(2)));
            },
            None,
        ),
        (
            "attempting",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(attempting(1));
            },
            None,
        ),
        (
            "offline",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(Some(ReconnectView::Offline {
                    profile_id: id(P1),
                    attempt: 1,
                }));
            },
            None,
        ),
        (
            "suspended view",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
            },
            None,
        ),
        (
            "down missing",
            |m, _| {
                m.on_helper_down();
                m.on_helper_check(H::Missing);
            },
            Some((F::HelperMissing, None)),
        ),
        ("down not running", |m, _| m.on_helper_down(), None),
        (
            "kill switch active",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_kill_switch(K::Active);
            },
            None,
        ),
        (
            "kill switch degraded",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_kill_switch(K::Degraded);
            },
            None,
        ),
        (
            "notice",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.set_notice(Notice::HelperBusy);
            },
            None,
        ),
        (
            "trusted",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.set_trusted(Some(crate::trust::Ssid::parse("Office").unwrap()));
            },
            None,
        ),
        (
            "suspended + gave up",
            |m, t| {
                m.on_state(
                    TunnelState::Suspended {
                        profile_id: id(P1),
                        at: 1,
                    },
                    t,
                    WALL,
                );
                m.on_reconnect(gave_up(GiveUpReason::TooManyFailures));
            },
            Some((F::Other, Some(id(P1)))),
        ),
        (
            "exited + gave up",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::AuthFailed));
            },
            Some((F::AuthRejected, Some(id(P1)))),
        ),
        (
            "idle + gave up (last active)",
            |m, t| {
                m.on_state(connected(P1), t, WALL);
                m.on_state(TunnelState::Idle {}, t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::CertMismatch));
            },
            Some((F::FingerprintChanged, Some(id(P1)))),
        ),
        (
            "exited + last error",
            |m, t| drop(m.on_state(exited_at(P1, ExitReason::AuthFailed, 1), t, WALL)),
            Some((F::AuthRejected, Some(id(P1)))),
        ),
        (
            "connected",
            |m, t| drop(m.on_state(connected(P1), t, WALL)),
            None,
        ),
        (
            "disconnecting",
            |m, t| drop(m.on_state(TunnelState::Disconnecting {}, t, WALL)),
            None,
        ),
    ];
    for (name, setup, want) in rows {
        let (mut m, t) = model();
        setup(&mut m, t);
        assert_eq!(m.failure(), want, "{name}");
        let card = m.view(t).card;
        if want.is_none() {
            assert_eq!(card.action, None, "{name}");
        } else {
            assert!(card.action.is_some(), "{name}");
        }
    }
}

/// The card's action and the effects of its click.
fn click_action(m: &mut UiModel, t: Instant) -> (CardAction, Vec<Effect>) {
    let action = m.view(t).card.action.expect("a Failed card has an action");
    let fx = m.on_click(action.target.expect("a target"), t);
    (action, fx)
}

/// T6 (AC 3, AC 4, §13 Desktop 3, F5): one row per Failed row and kind: the exact label,
/// `closes`, `enabled` and the click's effect.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table of Failed rows")]
fn action_click_per_failed_row() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Want {
        Connect,
        Edit,
        Install,
    }
    type Setup = fn(&mut UiModel, Instant);
    let rows: [(&str, Setup, &str, bool, Want); 13] = [
        (
            "suspended + gave up",
            |m, t| {
                m.on_state(
                    TunnelState::Suspended {
                        profile_id: id(P1),
                        at: 1,
                    },
                    t,
                    WALL,
                );
                m.on_reconnect(gave_up(GiveUpReason::TooManyFailures));
            },
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "exited + gave up",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::TooManyFailures));
            },
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "idle + gave up",
            |m, t| {
                m.on_state(connected(P1), t, WALL);
                m.on_state(TunnelState::Idle {}, t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::TooManyFailures));
            },
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "exited + gave up no password",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::NoPassword));
            },
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "exited + gave up keychain locked",
            |m, t| {
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::KeychainLocked));
            },
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "exited + last error",
            |m, t| drop(m.on_state(exited_at(P1, exit_code(), 1), t, WALL)),
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "idle + last error",
            |m, t| {
                m.on_state(connected(P1), t, WALL);
                m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
                m.on_state(TunnelState::Idle {}, t, WALL);
            },
            "Try again",
            false,
            Want::Connect,
        ),
        (
            "exited + gave up cert mismatch",
            |m, t| {
                m.on_state(
                    exited_at(P1, ExitReason::CertMismatch { pin: pin() }, 1),
                    t,
                    WALL,
                );
                m.on_reconnect(gave_up(GiveUpReason::CertMismatch));
            },
            "Review fingerprint…",
            false,
            Want::Connect,
        ),
        (
            "exited + cert mismatch",
            |m, t| {
                drop(m.on_state(
                    exited_at(P1, ExitReason::CertMismatch { pin: pin() }, 1),
                    t,
                    WALL,
                ));
            },
            "Review fingerprint…",
            false,
            Want::Connect,
        ),
        (
            "exited + cert untrusted",
            |m, t| {
                drop(m.on_state(
                    exited_at(P1, ExitReason::CertUntrusted { pin: pin() }, 1),
                    t,
                    WALL,
                ));
            },
            "Review fingerprint…",
            false,
            Want::Connect,
        ),
        (
            "exited + gave up auth",
            |m, t| {
                m.on_state(exited_at(P1, ExitReason::AuthFailed, 1), t, WALL);
                m.on_reconnect(gave_up(GiveUpReason::AuthFailed));
            },
            "Edit Profile…",
            true,
            Want::Edit,
        ),
        (
            "exited + auth failed",
            |m, t| drop(m.on_state(exited_at(P1, ExitReason::AuthFailed, 1), t, WALL)),
            "Edit Profile…",
            true,
            Want::Edit,
        ),
        (
            "helper missing",
            |m, _| {
                m.on_helper_down();
                m.on_helper_check(H::Missing);
            },
            "Install Helper…",
            true,
            Want::Install,
        ),
    ];
    for (name, setup, label, closes, want) in rows {
        let (mut m, t) = model();
        setup(&mut m, t);
        let a0 = m.view(t).card.action;
        assert!(
            a0.as_ref().is_some_and(|a| a.target.is_some()),
            "{name}: {a0:?}"
        );
        let (a, fx) = click_action(&mut m, t);
        assert_eq!(a.label, label, "{name}");
        assert_eq!(a.closes, closes, "{name}");
        assert!(a.enabled, "{name}");
        match want {
            Want::Connect => assert!(
                matches!(fx.as_slice(), [Effect::Connect(p, _)] if *p == id(P1)),
                "{name}: {fx:?}"
            ),
            Want::Edit => assert_eq!(fx, [Effect::EditProfile(id(P1))], "{name}"),
            Want::Install => assert_eq!(
                fx.first(),
                Some(&Effect::HelperOp(HelperOp::Install)),
                "{name}: {fx:?}"
            ),
        }
    }
}

/// T7 (§8 Profile deleted, §13 refusals): a Failed card of a Profile no longer listed shows
/// `Try again`, disabled and without a target; no `Edit Profile…` item exists.
#[test]
fn deleted_profile_try_again_disabled() {
    let reasons = [
        ExitReason::AuthFailed,
        ExitReason::CertMismatch { pin: pin() },
        exit_code(),
    ];
    for r in reasons {
        let (mut m, t) = model();
        m.on_state(exited_at(P1, r.clone(), 1), t, WALL);
        m.set_profiles(vec![entry(P2, "Home")], false);
        let v = m.view(t);
        let a = v.card.action.clone().expect("action");
        assert_eq!(a.label, "Try again", "{r:?}");
        assert!(!a.enabled, "{r:?}");
        assert_eq!(a.target, None, "{r:?}");
        assert_eq!(
            v.item(MenuId::EditProfile(id(P1))),
            None,
            "{r:?}: never a menu item"
        );
        assert_eq!(m.on_click(MenuId::EditProfile(id(P1)), t), [], "{r:?}");
        assert_eq!(m.on_click(MenuId::Profile(id(P1)), t), [], "{r:?}");
    }
}

/// T11: `Try again` / `Review fingerprint…` / `Edit Profile…` are enabled exactly as their
/// item is.
#[test]
fn try_again_enabled_follows_item() {
    type Block = fn(&mut UiModel, Instant);
    let blockers: [(&str, Block, bool, bool); 6] = [
        ("none", |_, _| {}, true, true),
        (
            "pending click",
            |m, t| drop(m.on_click(MenuId::Profile(id(P2)), t)),
            false,
            true,
        ),
        (
            "quit wait",
            |m, t| {
                m.on_state(connected(P2), t, WALL);
                drop(m.on_quit_answer(QuitChoice::DisconnectAndQuit, t));
                m.on_state(exited_at(P1, exit_code(), 2), t, WALL);
            },
            false,
            false,
        ),
        (
            "prompt open",
            |m, _| m.set_prompt_open(Some(id(P2))),
            false,
            true,
        ),
        ("trust busy", |m, _| m.set_trust_busy(true), false, true),
        (
            "helper outdated",
            |m, _| {
                m.on_helper_check(H::Outdated {
                    helper: None,
                    app: crate::ipc::Version {
                        major: 0,
                        minor: 1,
                        patch: 0,
                    },
                });
            },
            false,
            true,
        ),
    ];
    for (name, block, connect_enabled, edit_enabled) in blockers {
        // The give-up view stays across a user click (a Connect clears only the last error).
        for (reason, edit) in [
            (GiveUpReason::TooManyFailures, false),
            (GiveUpReason::CertMismatch, false),
            (GiveUpReason::AuthFailed, true),
        ] {
            let (mut m, t) = model();
            m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
            m.on_reconnect(gave_up(reason));
            block(&mut m, t);
            let v = m.view(t);
            let Some(a) = v.card.action.clone() else {
                // The Quit wait's Exited of P1 keeps the card Failed; any other blocker too.
                panic!("{name} {reason:?}: no action");
            };
            if !edit {
                let item = v.item(a.target.unwrap()).map(|(e, _, _)| e);
                assert_eq!(Some(a.enabled), item, "{name} {reason:?}");
            }
            // A click does something exactly when the action is enabled.
            let clicked = !m.on_click(a.target.unwrap(), t).is_empty();
            assert_eq!(clicked, a.enabled, "{name} {reason:?}");
            let want = if edit { edit_enabled } else { connect_enabled };
            assert_eq!(a.enabled, want, "{name} {reason:?}");
        }
    }
}

/// T12 (AC 2, §13 Desktop 2): the countdown line on a fake clock, its stable AccessKit label and
/// the `Cancel` verb.
#[test]
fn countdown_subtitle_fake_clock() {
    let (mut m, t0) = model();
    m.on_state(exited_at(P1, exit_code(), 1), t0, WALL);
    m.on_reconnect(waiting(3, t0 + Duration::from_secs(8)));
    let at = |m: &UiModel, d: Duration| m.view(t0 + d).card;
    let ms = Duration::from_millis;
    for (d, want) in [
        (ms(0), "Reconnecting… attempt 3 · next try in 8 s"),
        (ms(1000), "Reconnecting… attempt 3 · next try in 7 s"),
        (ms(7500), "Reconnecting… attempt 3 · next try in 1 s"),
        (ms(8000), "Reconnecting… attempt 3 · trying now"),
        (ms(9000), "Reconnecting… attempt 3 · trying now"),
    ] {
        let c = at(&m, d);
        assert_eq!(c.subtitle.as_deref(), Some(want), "{d:?}");
        assert_eq!(
            c.subtitle_label.as_deref(),
            Some("Reconnecting… attempt 3"),
            "{d:?}"
        );
        assert_eq!(c.switch.verb, SwitchVerb::Cancel, "{d:?}");
        assert_eq!(c.action, None, "{d:?}");
    }
    let pop = PopoverModel::of(&m.view(t0));
    assert_eq!(pop.switch_text, "Cancel");
    m.on_reconnect(attempting(3));
    let c = m.view(t0).card;
    assert_eq!(
        c.subtitle.as_deref(),
        Some("Reconnecting… attempt 3 · trying now")
    );
    m.on_reconnect(waiting(4, t0 + Duration::from_secs(16)));
    assert_eq!(
        m.view(t0).card.subtitle_label.as_deref(),
        Some("Reconnecting… attempt 4")
    );
    // The status line is unchanged (NFR-UX-002).
    assert_eq!(
        m.view(t0).status,
        "Reconnecting to Work (attempt 4) in 16 s…"
    );
}

/// The effects of the Cancel click with the reconnect view `Attempting{3}` for P1 and `state`.
fn cancel_with(state: Option<TunnelState>) -> (UiModel, Instant, Vec<Effect>) {
    let (mut m, t) = model();
    match state {
        Some(TunnelState::Disconnecting {}) => {
            m.on_state(connected(P1), t, WALL);
            m.on_state(TunnelState::Disconnecting {}, t, WALL);
        }
        Some(s) => drop(m.on_state(s, t, WALL)),
        None => {
            m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
            m.on_helper_down();
        }
    }
    m.on_reconnect(attempting(3));
    let fx = m.on_click(MenuId::Profile(id(P1)), t);
    (m, t, fx)
}

/// T14 core (§8 Cancel twice / during attempt start, F7): the Cancel click per Tunnel state
/// (plan D6 table).
#[test]
fn cancel_click_effects() {
    let disconnects = [
        TunnelState::Connecting { profile_id: id(P1) },
        TunnelState::AwaitingOtp { profile_id: id(P1) },
        connected(P1),
    ];
    for s in disconnects {
        let (mut m, t, fx) = cancel_with(Some(s.clone()));
        assert!(
            matches!(fx.as_slice(), [Effect::CancelReconnect(a), Effect::Disconnect(b, _)]
                if *a == id(P1) && *b == id(P1)),
            "{s:?}: {fx:?}"
        );
        assert_eq!(m.pending(), Some(Pending::Disconnect(id(P1))), "{s:?}");
        // A second click before any state: the item is frozen → nothing (one Disconnect).
        assert_eq!(m.on_click(MenuId::Profile(id(P1)), t), [], "{s:?}");
    }
    let quiet = [
        Some(TunnelState::Idle {}),
        Some(exited_at(P1, exit_code(), 1)),
        Some(TunnelState::Disconnecting {}),
        Some(TunnelState::Suspended {
            profile_id: id(P1),
            at: 1,
        }),
        None,
        Some(connected(P2)),
        Some(TunnelState::Connecting { profile_id: id(P2) }),
    ];
    for s in quiet {
        let (m, _, fx) = cancel_with(s.clone());
        assert_eq!(fx, [Effect::CancelReconnect(id(P1))], "{s:?}");
        assert_eq!(m.pending(), None, "{s:?}");
    }
    // Waiting with the drop's Exited: CancelReconnect only.
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
    m.on_reconnect(waiting(1, t + Duration::from_secs(2)));
    assert_eq!(
        m.on_click(MenuId::Profile(id(P1)), t),
        [Effect::CancelReconnect(id(P1))]
    );
    assert_eq!(m.pending(), None);
}

/// T17 (§13 transitions 2): a reconnect attempt that succeeds shows the Connected card with
/// the traffic line.
#[test]
fn reconnect_success_card_with_traffic() {
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
    m.on_reconnect(attempting(1));
    m.on_state(connected(P1), t, WALL);
    m.on_reconnect(None);
    m.set_traffic(Some(CounterLine::Totals(TOTALS)));
    let c = m.view(t).card;
    assert_eq!(c.title, "Connected");
    assert_eq!(c.traffic, Some(TOTALS));
    assert_eq!(c.action, None);
    assert_eq!(c.switch.verb, SwitchVerb::Disconnect);
}

/// T19 (§13 transitions 4): Cancel when already disconnected is a no-op; no `Cancel` verb.
#[test]
fn cancel_when_disconnected_noop() {
    let (mut m, t) = model();
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.set_default(Some(id(P1)));
    let c = m.view(t).card;
    assert_eq!(c.switch.verb, SwitchVerb::Connect);
    let fx = m.on_click(MenuId::Profile(id(P1)), t);
    assert!(matches!(fx.as_slice(), [Effect::Connect(..)]), "{fx:?}");
    assert!(!fx.iter().any(|e| matches!(e, Effect::CancelReconnect(_))));
}

/// T22 (§8 deadline passed, §9b busy loop, §13 Desktop 4): the countdown asks for a repaint at
/// each whole second to the deadline, none faster, and none after it.
#[test]
fn countdown_repaint_step() {
    let (mut m, t0) = model();
    m.on_state(TunnelState::Idle {}, t0, WALL);
    let until = t0 + Duration::from_millis(8400);
    m.on_reconnect(waiting(1, until));
    let mut t = t0;
    let mut seen = Vec::new();
    while let Some(next) = m.next_deadline(t) {
        assert!(next > t, "no busy loop");
        seen.push(next);
        t = next;
        if seen.len() > 20 {
            break;
        }
    }
    assert_eq!(seen.len(), 9, "{seen:?}");
    assert_eq!(seen[0] - t0, Duration::from_millis(400));
    for w in seen.windows(2) {
        assert_eq!(w[1] - w[0], Duration::from_secs(1));
    }
    assert_eq!(seen.last().copied(), Some(until));
    assert_eq!(m.next_deadline(until + Duration::from_secs(1)), None);
    m.on_reconnect(attempting(1));
    assert_eq!(m.next_deadline(until), None);
}

/// T31 (§8 sleep while Reconnecting): the paused view keeps its status line; after wake the
/// countdown follows the policy's new deadline.
#[test]
fn suspended_view_keeps_status() {
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
    m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
    let c = m.view(t).card;
    assert_eq!(c.subtitle.as_deref(), Some("Paused for sleep — Work"));
    assert_eq!(c.subtitle_label, None);
    assert_eq!(c.action, None);
    m.on_reconnect(Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 2,
        until: t + Duration::from_secs(4),
    }));
    assert_eq!(
        m.view(t).card.subtitle.as_deref(),
        Some("Reconnecting… attempt 2 · next try in 4 s")
    );
}

/// T32 (Q3b): the Cancel click clears the drop's error; a re-sent identical `Exited` keeps it
/// cleared; a new `Exited` shows its error; without a click the error stays.
#[test]
fn cancel_clears_error_until_new_exit() {
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 5), t, WALL);
    m.on_reconnect(waiting(1, t + Duration::from_secs(2)));
    assert_eq!(
        m.on_click(MenuId::Profile(id(P1)), t),
        [Effect::CancelReconnect(id(P1))]
    );
    m.on_reconnect(None);
    let v = m.view(t);
    assert_eq!(v.status, "Disconnected");
    assert_eq!(v.card.title, "Disconnected");
    assert_eq!(v.card.action, None);
    m.on_state(exited_at(P1, exit_code(), 5), t, WALL);
    assert_eq!(m.view(t).status, "Disconnected", "re-sent Exited");
    m.on_state(exited_at(P1, exit_code(), 6), t, WALL);
    assert_eq!(m.view(t).status, "Error: openconnect exited", "new Exited");
    // Another state between clears the dismissal: the same Exited then shows again.
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 5), t, WALL);
    m.on_reconnect(waiting(1, t + Duration::from_secs(2)));
    let _ = m.on_click(MenuId::Profile(id(P1)), t);
    m.on_reconnect(None);
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.on_state(exited_at(P1, exit_code(), 5), t, WALL);
    assert_eq!(m.view(t).status, "Error: openconnect exited");
    // Control: no click → the error stays.
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 5), t, WALL);
    m.on_reconnect(waiting(1, t + Duration::from_secs(2)));
    m.on_reconnect(None);
    assert_eq!(m.view(t).status, "Error: openconnect exited");
}

/// T33 (siblings): the hotkey runs the item's click (Cancel + Disconnect); Turn Off Kill Switch
/// cancels only and keeps the error.
#[test]
fn hotkey_cancel_is_the_click() {
    let (mut m, t) = model();
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t, WALL);
    m.on_reconnect(attempting(2));
    m.set_default(Some(id(P1)));
    let (action, fx) = m.on_hotkey(t);
    assert_eq!(action, ToggleAction::CancelReconnect(id(P1)));
    assert!(
        matches!(fx.as_slice(), [Effect::CancelReconnect(a), Effect::Disconnect(b, _)]
            if *a == id(P1) && *b == id(P1)),
        "{fx:?}"
    );
    let (mut m, t) = model();
    m.on_state(exited_at(P1, exit_code(), 1), t, WALL);
    m.on_kill_switch(K::Active);
    m.on_reconnect(waiting(1, t + Duration::from_secs(2)));
    assert_eq!(
        m.on_click(MenuId::KillSwitchOff, t),
        [Effect::KillSwitchOff, Effect::CancelReconnect(id(P1))]
    );
    m.on_reconnect(None);
    m.on_kill_switch(K::Inactive);
    assert_eq!(m.view(t).status, "Error: openconnect exited");
}
