//! Task 010 T13, T13b, T14: the Reconnect policy's rows, items and countdown in the view model.

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::reconnect::GiveUpReason;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn entry(i: &str, name: &str) -> ProfileEntry {
    ProfileEntry {
        id: id(i),
        name: ProfileName::try_from(name).unwrap(),
        auth: crate::profile::Auth::Password,
        address: None,
    }
}

fn exited(i: &str) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        at: 0,
        was_connected: true,
    }
}

/// A model with Work (P1) and Home (P2) after the drop of Work.
fn dropped() -> (UiModel, Instant) {
    let t0 = Instant::now();
    let mut m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
    m.on_state(exited(P1), t0, 0);
    (m, t0)
}

fn waiting(attempt: u32, until: Instant) -> ReconnectView {
    ReconnectView::Waiting {
        profile_id: id(P1),
        attempt,
        until,
    }
}

fn attempting(attempt: u32) -> ReconnectView {
    ReconnectView::Attempting {
        profile_id: id(P1),
        attempt,
    }
}

fn items(v: &View) -> Vec<(bool, bool, String)> {
    [MenuId::Profile(id(P2)), MenuId::Profile(id(P1))]
        .iter()
        .map(|i| {
            let (e, c, l) = v.item(*i).unwrap();
            (e, c, l.to_owned())
        })
        .collect()
}

/// T13 (AC9, R3, R8, R9): the reconnect status rows, the give-up texts and the items.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn reconnect_rows_and_items() {
    let (mut m, t0) = dropped();
    // Waiting: icon, text, rounding up.
    m.on_reconnect(Some(waiting(3, t0 + Duration::from_secs(14))));
    let v = m.view(t0);
    assert_eq!(v.icon, IconKind::Reconnecting);
    assert_eq!(v.status, "Reconnecting to Work (attempt 3) in 14 s…");
    assert_eq!(
        m.view(t0 + Duration::from_millis(999)).status,
        "Reconnecting to Work (attempt 3) in 14 s…"
    );
    assert_eq!(
        m.view(t0 + Duration::from_secs(1)).status,
        "Reconnecting to Work (attempt 3) in 13 s…"
    );
    assert_eq!(
        m.view(t0 + Duration::from_secs(20)).status,
        "Reconnecting to Work (attempt 3) in 0 s…"
    );
    // Items while Waiting: Cancel for Work, Home enabled.
    assert_eq!(
        items(&v),
        vec![
            (true, false, "Home".to_owned()),
            (true, false, "Cancel reconnect Work".to_owned()),
        ]
    );
    // The click cancels; it starts no Connect or Disconnect and records no pending click.
    assert_eq!(
        m.on_click(MenuId::Profile(id(P1)), t0),
        vec![Effect::CancelReconnect(id(P1))]
    );
    assert_eq!(m.pending(), None);
    // While the link is Down, the reconnect row wins and Cancel stays enabled.
    m.on_helper_down();
    let v = m.view(t0);
    assert_eq!(v.status, "Reconnecting to Work (attempt 3) in 14 s…");
    assert!(v.item(MenuId::Profile(id(P1))).unwrap().0);
    assert!(!v.item(MenuId::Profile(id(P2))).unwrap().0);

    // Attempting: icon, text; Home disabled even while the Tunnel is Idle/Exited.
    let (mut m, t0) = dropped();
    m.on_reconnect(Some(attempting(3)));
    let v = m.view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (IconKind::Reconnecting, "Reconnecting to Work (attempt 3)…")
    );
    assert_eq!(
        items(&v),
        vec![
            (false, false, "Home".to_owned()),
            (true, false, "Cancel reconnect Work".to_owned()),
        ]
    );
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), vec![]);
    // Attempting with the Tunnel Connecting: the reconnect row and Cancel win over 009's rows.
    m.on_state(TunnelState::Connecting { profile_id: id(P1) }, t0, 0);
    let v = m.view(t0);
    assert_eq!(v.status, "Reconnecting to Work (attempt 3)…");
    assert_eq!(
        items(&v)[1],
        (true, false, "Cancel reconnect Work".to_owned())
    );
    // Task 045.02 (D6): the attempt's Tunnel is connecting, so the click also disconnects it.
    let fx = m.on_click(MenuId::Profile(id(P1)), t0);
    assert!(
        matches!(fx.as_slice(), [Effect::CancelReconnect(a), Effect::Disconnect(b, _)]
            if *a == id(P1) && *b == id(P1)),
        "{fx:?}"
    );
    assert_eq!(m.pending(), Some(Pending::Disconnect(id(P1))));

    // GaveUp: each reason's text, singular and plural, error icon, items as 009.
    let rows = [
        (
            GiveUpReason::TooManyFailures,
            8,
            "Error: reconnect failed — gave up after 8 attempts",
        ),
        (
            GiveUpReason::BudgetExceeded,
            5,
            "Error: reconnect timed out — gave up after 5 attempts",
        ),
        (
            GiveUpReason::AuthFailed,
            1,
            "Error: authentication failed — gave up after 1 attempt",
        ),
        (
            GiveUpReason::CertUntrusted,
            0,
            "Error: server certificate not trusted — gave up after 0 attempts",
        ),
        (
            GiveUpReason::CertMismatch,
            2,
            "Error: server fingerprint mismatch — gave up after 2 attempts",
        ),
        (
            GiveUpReason::NoPassword,
            1,
            "Error: no saved password — gave up after 1 attempt",
        ),
        (
            GiveUpReason::KeychainLocked,
            1,
            "Error: Keychain locked — gave up after 1 attempt",
        ),
        (
            GiveUpReason::KeychainDenied,
            1,
            "Error: Keychain access denied — gave up after 1 attempt",
        ),
        (
            // T29 (task 020).
            GiveUpReason::SignInNeeded,
            1,
            "Error: sign-in needed — gave up after 1 attempt",
        ),
        (
            GiveUpReason::NoFingerprint,
            1,
            "Error: no server fingerprint stored — gave up after 1 attempt",
        ),
    ];
    for (reason, attempts, text) in rows {
        let (mut m, t0) = dropped();
        m.on_reconnect(Some(ReconnectView::GaveUp { reason, attempts }));
        let v = m.view(t0);
        assert_eq!((v.icon, v.status.as_str()), (IconKind::Error, text));
        assert_eq!(
            items(&v),
            vec![
                (true, false, "Home".to_owned()),
                (true, false, "Work".to_owned()),
            ]
        );
    }
    // A notice wins over GaveUp; GaveUp wins over 009's last-error row; Down wins over GaveUp.
    let (mut m, t0) = dropped();
    m.on_reconnect(Some(ReconnectView::GaveUp {
        reason: GiveUpReason::TooManyFailures,
        attempts: 8,
    }));
    let click = match m.on_click(MenuId::Profile(id(P2)), t0).as_slice() {
        [Effect::Connect(_, c)] => *c,
        other => panic!("{other:?}"),
    };
    m.on_connect_outcome(click, ConnectOutcome::Notice(Notice::KeychainLocked));
    assert_eq!(m.view(t0).status, "Keychain locked");
    let (mut m, t0) = dropped();
    m.on_reconnect(Some(ReconnectView::GaveUp {
        reason: GiveUpReason::TooManyFailures,
        attempts: 8,
    }));
    m.on_helper_down();
    assert_eq!(m.view(t0).status, "Helper not running");
    // Back to None: 009's row.
    let (mut m, t0) = dropped();
    m.on_reconnect(Some(waiting(1, t0 + Duration::from_secs(2))));
    m.on_reconnect(None);
    assert_eq!(m.view(t0).status, "Error: openconnect exited");
    // A pending click or a Quit wait disables Cancel.
    let (mut m, t0) = dropped();
    let _ = m.on_click(MenuId::Profile(id(P2)), t0);
    m.on_reconnect(Some(waiting(1, t0 + Duration::from_secs(2))));
    assert!(!m.view(t0).item(MenuId::Profile(id(P1))).unwrap().0);
}

/// T14 (AC9 countdown): while Waiting the deadlines step 1 s apart down to `until`; the status
/// changes once per step.
#[test]
fn reconnect_countdown_deadlines() {
    let (mut m, t0) = dropped();
    let until = t0 + Duration::from_millis(14_300);
    m.on_reconnect(Some(waiting(3, until)));
    let mut now = t0;
    let mut texts = vec![m.view(now).status];
    let mut deadlines = Vec::new();
    while let Some(d) = m.next_deadline(now) {
        assert!(d > now);
        deadlines.push(d);
        now = d;
        texts.push(m.view(now).status);
    }
    assert_eq!(deadlines.len(), 15, "{deadlines:?}");
    assert_eq!(*deadlines.last().unwrap(), until);
    assert_eq!(deadlines[0], t0 + Duration::from_millis(300));
    for w in deadlines.windows(2) {
        assert_eq!(w[1] - w[0], Duration::from_secs(1));
    }
    assert_eq!(texts[0], "Reconnecting to Work (attempt 3) in 15 s…");
    assert_eq!(texts[1], "Reconnecting to Work (attempt 3) in 14 s…");
    assert_eq!(
        texts.last().unwrap(),
        "Reconnecting to Work (attempt 3) in 0 s…"
    );
    for w in texts.windows(2) {
        assert_ne!(w[0], w[1]);
    }
    // Attempting and GaveUp add no deadline.
    m.on_reconnect(Some(attempting(3)));
    assert_eq!(m.next_deadline(t0), None);
}

const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";

fn suspended(i: &str) -> TunnelState {
    TunnelState::Suspended {
        profile_id: id(i),
        at: 5,
    }
}

/// Task 014 §9b (009 view row): the Tunnel `Suspended` and the policy `Suspended` read
/// `Paused for sleep — <name>` with the disconnected icon; every Profile item is enabled (a
/// Connect), none checked.
#[test]
fn paused_for_sleep_rows() {
    let t0 = Instant::now();
    let mut m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
    m.on_state(suspended(P1), t0, 0);
    let v = m.view(t0);
    assert_eq!(v.icon, IconKind::Disconnected);
    assert_eq!(v.status, "Paused for sleep — Work");
    assert_eq!(
        items(&v),
        vec![
            (true, false, "Home".to_owned()),
            (true, false, "Work".to_owned())
        ]
    );
    assert_eq!(m.active_profile(), None);
    m.on_state(suspended(UNKNOWN), t0, 0);
    assert_eq!(m.view(t0).status, "Paused for sleep — unknown Profile");
    // The policy's `Suspended` row wins over the link (Helper restarted during sleep: `Idle`).
    m.on_state(TunnelState::Idle {}, t0, 0);
    m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
    let v = m.view(t0);
    assert_eq!(v.icon, IconKind::Disconnected);
    assert_eq!(v.status, "Paused for sleep — Work");
    assert_eq!(items(&v)[1], (true, false, "Work".to_owned()));
}

/// D3: the policy `Offline` row and its `Cancel reconnect` item.
#[test]
fn offline_row_and_cancel_item() {
    let (mut m, t0) = dropped();
    m.on_reconnect(Some(ReconnectView::Offline {
        profile_id: id(P1),
        attempt: 2,
    }));
    let v = m.view(t0);
    assert_eq!(v.icon, IconKind::Reconnecting);
    assert_eq!(v.status, "Waiting for network — Work");
    assert_eq!(
        items(&v),
        vec![
            (true, false, "Home".to_owned()),
            (true, false, "Cancel reconnect Work".to_owned())
        ]
    );
    assert_eq!(
        m.on_click(MenuId::Profile(id(P1)), t0),
        vec![Effect::CancelReconnect(id(P1))]
    );
}

/// A `Suspended` state is not fresh for a Connect click, and ends a `Disconnect and Quit` wait.
#[test]
fn suspended_is_not_fresh_for_connect() {
    assert!(!is_fresh(Pending::Connect(id(P1)), &suspended(P1)));
    assert!(!is_fresh(Pending::Disconnect(id(P1)), &suspended(P1)));
}

/// Task 014 r1 F1 (§6 last AC, §8, §13 last row): a wake run that gives up without sending
/// `Connect` leaves the Helper `Suspended`; the policy's `GaveUp` wins over the Tunnel
/// `Suspended` row and shows 010's give-up row with the `Error` icon, for every give-up reason.
#[test]
fn give_up_wins_over_tunnel_suspended() {
    let t0 = Instant::now();
    let fresh = || tunnel_suspended(t0);
    // The review's probe, literal texts.
    for (reason, want) in [
        (
            GiveUpReason::KeychainLocked,
            "Error: Keychain locked — gave up after 1 attempt",
        ),
        (
            GiveUpReason::KeychainDenied,
            "Error: Keychain access denied — gave up after 1 attempt",
        ),
        (
            GiveUpReason::NoPassword,
            "Error: no saved password — gave up after 1 attempt",
        ),
    ] {
        let mut m = fresh();
        m.on_reconnect(Some(ReconnectView::GaveUp {
            reason,
            attempts: 1,
        }));
        let v = m.view(t0);
        assert_eq!(v.icon, IconKind::Error, "{reason:?}");
        assert_eq!(v.status, want, "{reason:?}");
        // Every Profile item stays enabled (a Connect), none checked.
        assert_eq!(
            items(&v),
            vec![
                (true, false, "Home".to_owned()),
                (true, false, "Work".to_owned())
            ]
        );
    }
    // Every reason × both plural forms, against the Idle/Exited row of the same view.
    let all = [
        GiveUpReason::TooManyFailures,
        GiveUpReason::BudgetExceeded,
        GiveUpReason::AuthFailed,
        GiveUpReason::CertUntrusted,
        GiveUpReason::CertMismatch,
        GiveUpReason::NoPassword,
        GiveUpReason::KeychainLocked,
        GiveUpReason::KeychainDenied,
    ];
    for reason in all {
        for (attempts, unit) in [(0, "attempts"), (1, "attempt"), (2, "attempts")] {
            let view = Some(ReconnectView::GaveUp { reason, attempts });
            let want = format!("Error: {} — gave up after {attempts} {unit}", reason.text());
            let mut m = fresh();
            m.on_reconnect(view);
            let v = m.view(t0);
            assert_eq!(
                (v.icon, v.status.as_str()),
                (IconKind::Error, want.as_str())
            );
            let (mut idle, _) = dropped();
            idle.on_state(TunnelState::Idle {}, t0, 0);
            idle.on_reconnect(view);
            assert_eq!(idle.view(t0).status, want, "same row as Idle");
        }
    }
}

/// A model with Work (P1) and Home (P2) and the Tunnel `Suspended{P1}`.
fn tunnel_suspended(t0: Instant) -> UiModel {
    let mut m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t0);
    m.on_state(suspended(P1), t0, 0);
    m
}

/// Task 014 r1 F1: with the Tunnel `Suspended`, the policy's `Suspended`, `Attempting` and
/// `Offline` views and no view keep their rows; `Disconnecting` keeps its row over a give-up
/// while it lasts.
#[test]
fn tunnel_suspended_rows_besides_give_up() {
    let t0 = Instant::now();
    let fresh = || tunnel_suspended(t0);
    // Policy Suspended + Tunnel Suspended → Paused for sleep.
    let mut m = fresh();
    m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
    let v = m.view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (IconKind::Disconnected, "Paused for sleep — Work")
    );
    // No policy view → Paused for sleep.
    let v = fresh().view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (IconKind::Disconnected, "Paused for sleep — Work")
    );
    // The policy's running views keep their own rows over a Tunnel Suspended.
    let mut m = fresh();
    m.on_reconnect(Some(attempting(1)));
    assert_eq!(m.view(t0).status, "Reconnecting to Work (attempt 1)…");
    m.on_reconnect(Some(ReconnectView::Offline {
        profile_id: id(P1),
        attempt: 1,
    }));
    assert_eq!(m.view(t0).status, "Waiting for network — Work");
    // Disconnecting keeps its row over a give-up while it lasts; then Suspended shows the give-up.
    let mut m = fresh();
    m.on_reconnect(Some(ReconnectView::GaveUp {
        reason: GiveUpReason::KeychainLocked,
        attempts: 1,
    }));
    m.on_state(TunnelState::Disconnecting {}, t0, 0);
    let v = m.view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (IconKind::Disconnected, "Disconnecting…")
    );
    m.on_state(suspended(P1), t0, 0);
    assert_eq!(
        m.view(t0).status,
        "Error: Keychain locked — gave up after 1 attempt"
    );
    // The give-up cleared (a new run's view) → Paused for sleep again.
    m.on_reconnect(None);
    assert_eq!(m.view(t0).status, "Paused for sleep — Work");
}
