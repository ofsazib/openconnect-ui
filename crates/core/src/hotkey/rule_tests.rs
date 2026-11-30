//! T10: the toggle rule over every (link, policy view, sign-in, default) case.

use std::time::Instant;

use super::*;
use crate::ipc::{ExitKind, ExitReason};
use crate::reconnect::GiveUpReason;

fn id(n: u8) -> ProfileId {
    ProfileId::parse(&format!("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaa{n:02}")).unwrap()
}

/// The 9 link inputs, by name.
fn links() -> Vec<(&'static str, Link)> {
    let a = id(1);
    vec![
        ("starting", Link::Starting),
        ("down", Link::Down),
        ("idle", Link::Up(TunnelState::Idle {})),
        (
            "exited",
            Link::Up(TunnelState::Exited {
                profile_id: a,
                reason: ExitReason::Exited {
                    code_or_signal: ExitKind::Code(1),
                },
                at: 0,
                was_connected: true,
            }),
        ),
        (
            "suspended",
            Link::Up(TunnelState::Suspended {
                profile_id: a,
                at: 0,
            }),
        ),
        (
            "connecting",
            Link::Up(TunnelState::Connecting { profile_id: a }),
        ),
        (
            "awaiting_otp",
            Link::Up(TunnelState::AwaitingOtp { profile_id: a }),
        ),
        (
            "connected",
            Link::Up(TunnelState::Connected {
                profile_id: a,
                ip: "10.0.0.2".parse().unwrap(),
                since: 0,
            }),
        ),
        ("disconnecting", Link::Up(TunnelState::Disconnecting {})),
    ]
}

/// The 6 policy views, by name.
fn views() -> Vec<(&'static str, Option<ReconnectView>)> {
    let p = id(3);
    vec![
        ("none", None),
        (
            "waiting",
            Some(ReconnectView::Waiting {
                profile_id: p,
                attempt: 1,
                until: Instant::now(),
            }),
        ),
        (
            "offline",
            Some(ReconnectView::Offline {
                profile_id: p,
                attempt: 1,
            }),
        ),
        (
            "attempting",
            Some(ReconnectView::Attempting {
                profile_id: p,
                attempt: 1,
            }),
        ),
        (
            "suspended",
            Some(ReconnectView::Suspended { profile_id: p }),
        ),
        (
            "gave_up",
            Some(ReconnectView::GaveUp {
                reason: GiveUpReason::TooManyFailures,
                attempts: 3,
            }),
        ),
    ]
}

/// The literal expected action for (link, view), default `d` set, no sign-in (54 rows).
fn expected(link: &str, view: &str) -> ToggleAction {
    let (a, d, p) = (id(1), id(2), id(3));
    match (link, view) {
        (_, "waiting" | "offline" | "attempting") => ToggleAction::CancelReconnect(p),
        ("starting" | "down", "none" | "suspended" | "gave_up") => {
            ToggleAction::Nothing(NothingReason::HelperUnavailable)
        }
        ("idle" | "exited" | "suspended", "none" | "suspended" | "gave_up") => {
            ToggleAction::Connect(d)
        }
        ("connecting" | "awaiting_otp" | "connected", "none" | "suspended" | "gave_up") => {
            ToggleAction::Disconnect(a)
        }
        ("disconnecting", "none" | "suspended" | "gave_up") => {
            ToggleAction::Nothing(NothingReason::Disconnecting)
        }
        other => panic!("no row for {other:?}"),
    }
}

fn input(
    link: &Link,
    view: Option<ReconnectView>,
    d: Option<ProfileId>,
    signing_in: bool,
) -> ToggleInput {
    ToggleInput {
        default: d,
        tunnel: TunnelPhase::of(link),
        policy: PolicyPhase::of(view),
        signing_in,
    }
}

#[test]
fn toggle_table() {
    let d = id(2);
    let mut rows = 0;
    for (ln, link) in links() {
        for (vn, view) in views() {
            assert_eq!(
                toggle(input(&link, view, Some(d), false)),
                expected(ln, vn),
                "{ln} / {vn}"
            );
            assert_eq!(
                toggle(input(&link, view, None, false)),
                ToggleAction::NoDefault,
                "{ln} / {vn} no default"
            );
            assert_eq!(
                toggle(input(&link, view, None, true)),
                ToggleAction::NoDefault,
                "{ln} / {vn} no default, signing in"
            );
            assert_eq!(
                toggle(input(&link, view, Some(d), true)),
                ToggleAction::CancelSignIn,
                "{ln} / {vn} signing in"
            );
            rows += 1;
        }
    }
    assert_eq!(rows, 54);
}

#[test]
fn tags_are_closed() {
    let a = id(1);
    let tags: Vec<_> = [
        ToggleAction::NoDefault,
        ToggleAction::CancelSignIn,
        ToggleAction::CancelReconnect(a),
        ToggleAction::Disconnect(a),
        ToggleAction::Connect(a),
        ToggleAction::Nothing(NothingReason::HelperUnavailable),
        ToggleAction::Nothing(NothingReason::Disconnecting),
    ]
    .into_iter()
    .map(ToggleAction::tag)
    .collect();
    assert_eq!(
        tags,
        [
            "no_default",
            "cancel_sign_in",
            "cancel_reconnect",
            "disconnect",
            "connect",
            "helper_unavailable",
            "disconnecting"
        ]
    );
}
