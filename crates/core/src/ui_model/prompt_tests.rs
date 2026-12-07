//! Task 012 T20–T26: the password prompt's triggers, the menu freeze, the prompt's click and the
//! note, in the view model.

use std::time::Instant;

use super::*;
use crate::ipc::ExitKind;
use crate::profile::Fingerprint;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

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

fn connecting(i: &str) -> TunnelState {
    TunnelState::Connecting { profile_id: id(i) }
}

fn connected(i: &str) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.1".parse().unwrap(),
        since: 0,
    }
}

fn exited(i: &str, reason: ExitReason) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason,
        at: 0,
        was_connected: false,
    }
}

fn pin() -> Fingerprint {
    Fingerprint::try_from(PIN).unwrap()
}

/// Every exit reason but `AuthFailed`.
fn other_reasons() -> Vec<ExitReason> {
    vec![
        ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        ExitReason::CertMismatch { pin: pin() },
        ExitReason::CertUntrusted { pin: pin() },
        ExitReason::CookieRejected,
    ]
}

/// Work (P1) and Home (P2), the Helper `Idle`.
fn idle() -> (UiModel, Instant) {
    let t = Instant::now();
    let mut m = UiModel::new(vec![entry(P1, "Work"), entry(P2, "Home")], false, t);
    m.on_state(TunnelState::Idle {}, t, 0);
    (m, t)
}

/// A menu click on P1; returns its click id.
fn click_p1(m: &mut UiModel, t: Instant) -> ClickId {
    match m.on_click(MenuId::Profile(id(P1)), t).as_slice() {
        [Effect::Connect(_, c)] => *c,
        other => panic!("not one Connect: {other:?}"),
    }
}

fn ask(i: &str, c: Cause) -> Vec<Effect> {
    vec![Effect::AskPassword(id(i), c)]
}

/// T20 (AC1 trigger 1, §9b): `NoPassword` asks for the password; no notice text.
#[test]
fn no_password_outcome_asks() {
    let (mut m, t) = idle();
    let c = click_p1(&mut m, t);
    assert_eq!(
        m.on_connect_outcome(c, ConnectOutcome::NoPassword),
        ask(P1, Cause::NoPassword)
    );
    assert_eq!(m.pending(), None);
    assert_eq!(m.view(t).status, "Disconnected");
    // A foreign click id asks nothing.
    let c2 = click_p1(&mut m, t);
    assert_eq!(
        m.on_connect_outcome(ClickId::for_test(u64::MAX), ConnectOutcome::NoPassword),
        []
    );
    assert_eq!(
        m.on_connect_outcome(c2, ConnectOutcome::NoPassword),
        ask(P1, Cause::NoPassword)
    );
}

/// The model after a menu Connect of P1 was sent and `Connecting{P1}` arrived.
fn sent_and_connecting() -> (UiModel, Instant) {
    let (mut m, t) = idle();
    let c = click_p1(&mut m, t);
    m.on_connect_outcome(c, ConnectOutcome::Sent);
    assert_eq!(m.on_state(connecting(P1), t, 0), []);
    (m, t)
}

/// T21 (AC1 trigger 2): `AuthFailed` after a menu connect asks; nothing else does.
#[test]
fn auth_failed_after_user_connect_asks() {
    let (mut m, t) = sent_and_connecting();
    assert_eq!(
        m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
        ask(P1, Cause::AuthFailed)
    );
    // Once: the attempt is cleared.
    assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);

    for r in other_reasons() {
        let (mut m, t) = sent_and_connecting();
        assert_eq!(m.on_state(exited(P1, r.clone()), t, 0), [], "{r:?}");
        assert_eq!(
            m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
            [],
            "{r:?}"
        );
    }
    // A stale AuthFailed (re-sent start state) before Connecting{P1}.
    let (mut m, t) = idle();
    let c = click_p1(&mut m, t);
    m.on_connect_outcome(c, ConnectOutcome::Sent);
    assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
    assert_eq!(m.on_state(connecting(P1), t, 0), []);
    assert_eq!(
        m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
        ask(P1, Cause::AuthFailed)
    );
    // After Connected{P1}: the attempt ended well.
    let (mut m, t) = sent_and_connecting();
    m.on_state(connected(P1), t, 0);
    assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
    // After Connecting of another Profile.
    let (mut m, t) = sent_and_connecting();
    m.on_state(connecting(P2), t, 0);
    assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
    // After a Disconnect click.
    let (mut m, t) = sent_and_connecting();
    assert!(matches!(
        m.on_click(MenuId::Profile(id(P1)), t).as_slice(),
        [Effect::Disconnect(..)]
    ));
    assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
    // After Disconnecting / Idle.
    for s in [TunnelState::Disconnecting {}, TunnelState::Idle {}] {
        let (mut m, t) = sent_and_connecting();
        m.on_state(s, t, 0);
        assert_eq!(m.on_state(connecting(P1), t, 0), []);
        assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
    }
    // An outcome other than Sent ends the attempt.
    for o in [
        ConnectOutcome::Failed,
        ConnectOutcome::AlreadyConnected,
        ConnectOutcome::Notice(Notice::SpawnFailed),
    ] {
        let (mut m, t) = idle();
        let c = click_p1(&mut m, t);
        m.on_connect_outcome(c, o);
        m.on_state(connecting(P1), t, 0);
        assert_eq!(
            m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
            [],
            "{o:?}"
        );
    }
}

fn gave_up(reason: GiveUpReason, attempts: u32) -> ReconnectView {
    ReconnectView::GaveUp { reason, attempts }
}

/// T22 (AC1, AC5 trigger 3): a give-up for `AuthFailed` asks once per give-up; no other reason.
#[test]
fn auth_give_up_asks_once() {
    let (mut m, t) = idle();
    m.on_state(exited(P1, ExitReason::AuthFailed), t, 0);
    assert_eq!(
        m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 0))),
        ask(P1, Cause::AuthFailed)
    );
    assert_eq!(
        m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 0))),
        []
    );
    assert_eq!(m.on_reconnect(None), []);
    assert_eq!(
        m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 2))),
        ask(P1, Cause::AuthFailed)
    );
    for r in [
        GiveUpReason::TooManyFailures,
        GiveUpReason::BudgetExceeded,
        GiveUpReason::CertUntrusted,
        GiveUpReason::CertMismatch,
        GiveUpReason::NoPassword,
        GiveUpReason::KeychainLocked,
        GiveUpReason::KeychainDenied,
    ] {
        let (mut m, t) = idle();
        m.on_state(exited(P1, ExitReason::AuthFailed), t, 0);
        assert_eq!(m.on_reconnect(Some(gave_up(r, 1))), [], "{r:?}");
    }
    for s in [TunnelState::Idle {}, connected(P1), connecting(P1)] {
        let (mut m, t) = idle();
        m.on_state(s.clone(), t, 0);
        assert_eq!(
            m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 0))),
            [],
            "{s:?}"
        );
    }
}

/// T23 (§8, D11, G6): while the prompt is open every Profile and `Disconnect` item is disabled.
#[test]
fn prompt_open_freezes_profiles() {
    let (mut m, t) = idle();
    m.set_prompt_open(Some(id(P1)));
    let v = m.view(t);
    for p in [P1, P2] {
        assert_eq!(
            v.item(MenuId::Profile(id(p))).map(|i| i.0),
            Some(false),
            "{p}"
        );
    }
    for i in [MenuId::Settings, MenuId::ViewLogs, MenuId::Quit] {
        assert_eq!(v.item(i).map(|i| i.0), Some(true), "{i:?}");
    }
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t), []);
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t), []);
    // The unknown-active `Disconnect` item.
    m.on_state(connected(UNKNOWN), t, 0);
    assert_eq!(m.view(t).item(MenuId::Disconnect).map(|i| i.0), Some(false));
    assert_eq!(m.on_click(MenuId::Disconnect, t), []);
    m.set_prompt_open(None);
    assert_eq!(m.view(t).item(MenuId::Disconnect).map(|i| i.0), Some(true));
    let (mut m, t) = idle();
    m.set_prompt_open(Some(id(P1)));
    m.set_prompt_open(None);
    assert_eq!(
        m.view(t).item(MenuId::Profile(id(P2))).map(|i| i.0),
        Some(true)
    );
}

/// T24 (D14, F1): the prompt's click is allowed only where a menu Connect is; it records the
/// pending click but no user attempt.
#[test]
fn begin_prompt_connect_rules() {
    let (mut m, t) = idle();
    let c = m.begin_prompt_connect(id(P1)).unwrap();
    assert_eq!(m.pending(), Some(Pending::Connect(id(P1))));
    // Pending: refused.
    assert_eq!(m.begin_prompt_connect(id(P2)), None);
    m.on_connect_outcome(c, ConnectOutcome::Sent);
    assert_eq!(m.on_state(connecting(P1), t, 0), []);
    assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
    // Exited: allowed.
    assert!(m.begin_prompt_connect(id(P1)).is_some());

    let t0 = Instant::now();
    let fresh = || UiModel::new(vec![entry(P1, "Work")], false, t0);
    // Starting, Down.
    assert_eq!(fresh().begin_prompt_connect(id(P1)), None);
    let mut m = fresh();
    m.on_helper_down();
    assert_eq!(m.begin_prompt_connect(id(P1)), None);
    for s in [connecting(P1), connected(P1), TunnelState::Disconnecting {}] {
        let mut m = fresh();
        m.on_state(s.clone(), t0, 0);
        assert_eq!(m.begin_prompt_connect(id(P1)), None, "{s:?}");
    }
    // Unknown Profile.
    let mut m = fresh();
    m.on_state(TunnelState::Idle {}, t0, 0);
    assert_eq!(m.begin_prompt_connect(id(UNKNOWN)), None);
    // Reconnect attempting.
    m.on_reconnect(Some(ReconnectView::Attempting {
        profile_id: id(P1),
        attempt: 1,
    }));
    assert_eq!(m.begin_prompt_connect(id(P1)), None);
    // Reconnect waiting: allowed (as the menu).
    m.on_reconnect(Some(ReconnectView::Waiting {
        profile_id: id(P1),
        attempt: 1,
        until: t0,
    }));
    assert!(m.begin_prompt_connect(id(P1)).is_some());
    // A Quit wait.
    let mut m2 = fresh();
    m2.on_state(connected(P1), t0, 0);
    m2.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    m2.on_state(TunnelState::Disconnecting {}, t0, 0);
    assert_eq!(m2.begin_prompt_connect(id(P1)), None);
}

/// T25 (§8, D6): the note texts; the Tunnel's status stays; cleared by a click or a state.
#[test]
fn save_note_texts() {
    let rows = [
        (
            CredentialError::Locked,
            "Password not saved: Keychain locked",
        ),
        (
            CredentialError::AccessDenied,
            "Password not saved: Keychain access denied",
        ),
        (
            CredentialError::Other(-1),
            "Password not saved: Keychain error",
        ),
        (
            CredentialError::NotFound,
            "Password not saved: Keychain error",
        ),
        (
            CredentialError::InvalidInput(crate::credentials::PasswordRule::Empty),
            "Password not saved: Keychain error",
        ),
    ];
    for (e, text) in rows {
        let (mut m, t) = idle();
        m.on_state(connected(P1), t, 0);
        m.on_password_saved(id(P1), SaveOutcome::Failed(e));
        let v = m.view(t);
        assert_eq!(v.item(MenuId::Note), Some((false, false, text)), "{e:?}");
        assert!(v.status.starts_with("Work · 10.0.0.1"), "{}", v.status);
        // A re-sent Connected of the same Profile keeps it; Idle clears it.
        m.on_state(connected(P1), t, 0);
        assert!(m.view(t).item(MenuId::Note).is_some());
        m.on_state(TunnelState::Idle {}, t, 0);
        assert_eq!(m.view(t).item(MenuId::Note), None);
    }
    for o in [SaveOutcome::Stored, SaveOutcome::Skipped] {
        let (mut m, t) = idle();
        m.on_state(connected(P1), t, 0);
        m.on_password_saved(id(P1), o);
        assert_eq!(m.view(t).item(MenuId::Note), None, "{o:?}");
    }
    // A click clears it.
    let (mut m, t) = idle();
    m.on_state(connected(P1), t, 0);
    m.on_password_saved(id(P1), SaveOutcome::Failed(CredentialError::Locked));
    m.on_click(MenuId::Profile(id(P1)), t);
    assert_eq!(m.view(t).item(MenuId::Note), None);
    // A click on the note does nothing.
    let (mut m, t) = idle();
    m.on_state(connected(P1), t, 0);
    m.on_password_saved(id(P1), SaveOutcome::Failed(CredentialError::Locked));
    assert_eq!(m.on_click(MenuId::Note, t), []);
}

/// T26 (D6): the note's menu id round-trips.
#[test]
fn note_id_round_trip() {
    assert_eq!(MenuId::parse("note"), Some(MenuId::Note));
    assert_eq!(MenuId::Note.to_string(), "note");
}

// Task 018 T56, T59, T60.

fn awaiting(i: &str) -> TunnelState {
    TunnelState::AwaitingOtp { profile_id: id(i) }
}

/// T56: an `AuthFailed` after the run asked a code asks with `CodeRejected`; without one,
/// `AuthFailed`; a reconnect give-up after a code prompt too.
#[test]
fn code_rejected_cause() {
    let (mut m, t) = sent_and_connecting();
    assert_eq!(m.on_state(awaiting(P1), t, 0), Vec::<Effect>::new());
    assert_eq!(m.on_state(connecting(P1), t, 0), Vec::<Effect>::new());
    assert_eq!(
        m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
        ask(P1, Cause::CodeRejected)
    );
    let (mut m, t) = sent_and_connecting();
    assert_eq!(
        m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
        ask(P1, Cause::AuthFailed)
    );
    // Source 3 after a code prompt.
    let (mut m, t) = idle();
    m.on_state(awaiting(P1), t, 0);
    m.on_state(exited(P1, ExitReason::AuthFailed), t, 0);
    assert_eq!(
        m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 1))),
        ask(P1, Cause::CodeRejected)
    );
    // `Connected` clears it.
    let (mut m, t) = idle();
    m.on_state(awaiting(P1), t, 0);
    m.on_state(connected(P1), t, 0);
    m.on_state(exited(P1, ExitReason::AuthFailed), t, 0);
    assert_eq!(
        m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 1))),
        ask(P1, Cause::AuthFailed)
    );
    assert_eq!(Cause::CodeRejected.kind(), "code_rejected");
}

/// T59: the status line, icon and items while `AwaitingOtp`; it is a fresh state of the click.
#[test]
fn awaiting_status_and_items() {
    let (mut m, t) = idle();
    let click = click_p1(&mut m, t);
    m.on_state(awaiting(P1), t, 0);
    assert_eq!(
        m.on_connect_outcome(click, ConnectOutcome::Sent),
        Vec::<Effect>::new()
    );
    assert_eq!(m.pending(), None, "AwaitingOtp is fresh for the click");
    let view = m.view(t);
    assert_eq!(view.status, "Waiting for code — Work");
    assert_eq!(view.icon, IconKind::Connecting);
    let (enabled, checked, label) = view.item(MenuId::Profile(id(P1))).unwrap();
    assert!(enabled && checked);
    assert_eq!(label, "Disconnect Work");
    assert!(!view.item(MenuId::Profile(id(P2))).unwrap().0);
    assert_eq!(m.active_profile(), Some(id(P1)));
    // Wins over a reconnect view.
    m.on_reconnect(Some(ReconnectView::Attempting {
        profile_id: id(P1),
        attempt: 2,
    }));
    assert_eq!(m.view(t).status, "Waiting for code — Work");
    // Unknown Profile.
    let (mut m, t) = idle();
    m.on_state(awaiting(UNKNOWN), t, 0);
    assert_eq!(m.view(t).status, "Waiting for code — unknown Profile");
    // Cancel: a fresh click id, no pending click.
    let (mut m, t) = idle();
    m.on_state(awaiting(P1), t, 0);
    match m.otp_cancel(id(P1)).as_slice() {
        [Effect::CancelOtp(p, _)] => assert_eq!(*p, id(P1)),
        other => panic!("{other:?}"),
    }
    assert_eq!(m.pending(), None);
}

/// T60: no label reaches the menu; the two new reasons' texts.
#[test]
fn label_never_in_menu() {
    let (mut m, t) = idle();
    m.on_state(awaiting(P1), t, 0);
    let v = m.view(t);
    let text = format!("{v:?}");
    assert!(!text.contains("PLANTED-label"), "{text}");
    assert_eq!(
        reason_text(&ExitReason::UnexpectedPrompt),
        "server asked for more than a code"
    );
    assert_eq!(reason_text(&ExitReason::OtpTimeout), "code timed out");
    m.on_state(exited(P1, ExitReason::OtpTimeout), t, 0);
    assert_eq!(m.view(t).status, "Error: code timed out");
}

fn suspended(i: &str) -> TunnelState {
    TunnelState::Suspended {
        profile_id: id(i),
        at: 0,
    }
}

/// Task 014 post-merge (S2): a `Suspended` never asks for the password. Before the user
/// attempt's `Connecting` it is the start state re-sent (the attempt stays, so its
/// `AuthFailed` still asks); after it the attempt ends (a later `AuthFailed` asks nothing).
#[test]
fn suspended_never_asks() {
    for st in [suspended(P1), suspended(P2)] {
        // Before Connecting{P1}: ignored, the attempt kept.
        let (mut m, t) = idle();
        let c = click_p1(&mut m, t);
        m.on_connect_outcome(c, ConnectOutcome::Sent);
        assert_eq!(m.on_state(st.clone(), t, 0), [], "{st:?}");
        assert_eq!(m.on_state(connecting(P1), t, 0), []);
        assert_eq!(
            m.on_state(exited(P1, ExitReason::AuthFailed), t, 0),
            ask(P1, Cause::AuthFailed),
            "{st:?}"
        );
        // After Connecting{P1}: no ask, the attempt cleared.
        let (mut m, t) = sent_and_connecting();
        assert_eq!(m.on_state(st.clone(), t, 0), [], "{st:?}");
        assert_eq!(m.on_state(exited(P1, ExitReason::AuthFailed), t, 0), []);
        // No attempt: nothing.
        let (mut m, t) = idle();
        assert_eq!(m.on_state(st.clone(), t, 0), [], "{st:?}");
    }
}

/// Task 014 post-merge (S3): the sleep/wake Reconnect views ask nothing, and a give-up for
/// `AuthFailed` while the state is `Suspended` is skipped (only `Exited{p, AuthFailed}` asks).
#[test]
fn sleep_views_and_suspended_give_up_ask_nothing() {
    let (mut m, t) = idle();
    m.on_state(suspended(P1), t, 0);
    for v in [
        ReconnectView::Suspended { profile_id: id(P1) },
        ReconnectView::Offline {
            profile_id: id(P1),
            attempt: 1,
        },
        ReconnectView::Attempting {
            profile_id: id(P1),
            attempt: 1,
        },
        gave_up(GiveUpReason::AuthFailed, 0),
    ] {
        assert_eq!(m.on_reconnect(Some(v)), [], "{v:?}");
    }
    // The same give-up after the wake run's Exited{P1, AuthFailed} asks (a real rejection).
    m.on_reconnect(None);
    m.on_state(connecting(P1), t, 0);
    m.on_state(exited(P1, ExitReason::AuthFailed), t, 0);
    assert_eq!(
        m.on_reconnect(Some(gave_up(GiveUpReason::AuthFailed, 1))),
        ask(P1, Cause::AuthFailed)
    );
}

/// Task 014 post-merge (S4): the prompt's click is allowed in `Suspended` (as a menu Connect
/// is: the Helper accepts `Connect` there), refused while the wake run attempts.
#[test]
fn begin_prompt_connect_in_suspended() {
    for st in [suspended(P1), suspended(P2)] {
        let (mut m, t) = idle();
        m.on_state(st.clone(), t, 0);
        assert!(
            m.view(t)
                .item(MenuId::Profile(id(P1)))
                .is_some_and(|(e, _, _)| e),
            "{st:?}"
        );
        m.on_reconnect(Some(ReconnectView::Suspended { profile_id: id(P1) }));
        assert!(m.begin_prompt_connect(id(P1)).is_some(), "{st:?}");
        let (mut m, t) = idle();
        m.on_state(st.clone(), t, 0);
        m.on_reconnect(Some(ReconnectView::Attempting {
            profile_id: id(P1),
            attempt: 1,
        }));
        assert_eq!(m.begin_prompt_connect(id(P1)), None, "{st:?}");
    }
}

/// T33 (AC8): no password prompt for an SSO Profile, from an `AuthFailed` exit after its menu
/// Connect (source 2) or a `GaveUp{AuthFailed}` view (source 3).
#[test]
fn no_password_prompt_for_sso() {
    let t = Instant::now();
    let p = ProfileId::parse(P1).unwrap();
    let sso = ProfileEntry {
        id: p,
        name: crate::profile::ProfileName::try_from("Work").unwrap(),
        auth: crate::profile::Auth::Sso,
        address: None,
    };
    let mut m = UiModel::new(vec![sso], false, t);
    m.on_state(TunnelState::Idle {}, t, 0);
    let c = match m.on_click(MenuId::Profile(p), t).as_slice() {
        [Effect::Connect(_, c)] => *c,
        other => panic!("{other:?}"),
    };
    m.on_connect_outcome(c, ConnectOutcome::Sent);
    m.on_state(TunnelState::Connecting { profile_id: p }, t, 0);
    let exit = TunnelState::Exited {
        profile_id: p,
        reason: ExitReason::AuthFailed,
        at: 0,
        was_connected: false,
    };
    assert_eq!(m.on_state(exit, t, 0), vec![]);
    assert_eq!(
        m.on_reconnect(Some(ReconnectView::GaveUp {
            reason: GiveUpReason::AuthFailed,
            attempts: 1
        })),
        vec![]
    );
}
