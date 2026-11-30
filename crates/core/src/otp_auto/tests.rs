//! Task 019 T13–T15: the auto-answer state's transition table.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::profile::Fingerprint;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const LABEL: &str = "PLANTED-label-019:";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn label() -> OtpLabel {
    OtpLabel::from_line(LABEL.as_bytes()).unwrap()
}

/// Requests a code for `p`; returns the token of a `ReadTotp`, `None` for a `Dialog`.
fn request(a: &mut AutoOtp, p: ProfileId, now: Instant) -> Option<LiveToken> {
    let mut fx = a.on_requested(p, label(), now);
    assert_eq!(fx.len(), 1);
    match fx.remove(0) {
        AutoEffect::ReadTotp { profile_id, token } => {
            assert_eq!(profile_id, p);
            assert!(token.is_live());
            Some(token)
        }
        AutoEffect::Dialog {
            profile_id,
            requested_at,
            ..
        } => {
            assert_eq!((profile_id, requested_at), (p, now));
            None
        }
    }
}

fn exited(p: ProfileId, reason: ExitReason) -> TunnelState {
    TunnelState::Exited {
        profile_id: p,
        reason,
        at: 1,
        was_connected: false,
    }
}

fn connected(p: ProfileId) -> TunnelState {
    TunnelState::Connected {
        profile_id: p,
        ip: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        since: 1,
    }
}

fn pin() -> Fingerprint {
    Fingerprint::try_from("pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=").unwrap()
}

/// Every `ExitReason`, with whether it marks a rejected automatic code (D3).
fn reasons() -> Vec<(ExitReason, bool)> {
    vec![
        (ExitReason::AuthFailed, true),
        (ExitReason::UnexpectedPrompt, true),
        (ExitReason::OtpTimeout, false),
        (ExitReason::CookieRejected, false),
        (ExitReason::CertUntrusted { pin: pin() }, false),
        (ExitReason::CertMismatch { pin: pin() }, false),
        (
            ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
            false,
        ),
    ]
}

/// T13: one assertion per row of the transition table.
#[test]
#[allow(clippy::too_many_lines, reason = "one table, row by row")]
fn transition_table() {
    let t = Instant::now();
    let (p1, p2) = (id(P1), id(P2));

    // on_requested, automatic → ReadTotp; a second request disarms the first.
    let mut a = AutoOtp::new();
    let first = request(&mut a, p1, t).unwrap();
    let second = request(&mut a, p1, t).unwrap();
    assert!(!first.is_live() && second.is_live());
    assert_ne!(first.attempt(), second.attempt());

    // on_done of a stale attempt: nothing, even SendFailed.
    assert_eq!(
        a.on_done(first.attempt(), TotpOutcome::SendFailed),
        Vec::new()
    );
    assert!(second.is_live());

    // on_done(Sent): pending none, answered stays (AuthFailed then makes p1 manual).
    assert_eq!(a.on_done(second.attempt(), TotpOutcome::Sent), Vec::new());
    assert!(!second.is_live());
    a.on_state(&exited(p1, ExitReason::AuthFailed));
    assert!(a.is_manual(p1));

    // on_requested, manual → Dialog, nothing pending.
    assert!(request(&mut a, p1, t).is_none());

    // on_done(NotAwaiting | Stale): no dialog, answered cleared.
    for outcome in [TotpOutcome::NotAwaiting, TotpOutcome::Stale] {
        let mut a = AutoOtp::new();
        let tok = request(&mut a, p1, t).unwrap();
        assert_eq!(a.on_done(tok.attempt(), outcome), Vec::new(), "{outcome:?}");
        assert!(!tok.is_live());
        a.on_state(&exited(p1, ExitReason::AuthFailed));
        assert!(!a.is_manual(p1), "{outcome:?}: answered was cleared");
    }

    // on_done(SendFailed | Unavailable(e)): Dialog with the request's label and time.
    for outcome in [
        TotpOutcome::SendFailed,
        TotpOutcome::Unavailable(CredentialError::NotFound),
        TotpOutcome::Unavailable(CredentialError::Locked),
        TotpOutcome::Unavailable(CredentialError::AccessDenied),
        TotpOutcome::Unavailable(CredentialError::InvalidTotp),
        TotpOutcome::Unavailable(CredentialError::Other(-1)),
    ] {
        let mut a = AutoOtp::new();
        let tok = request(&mut a, p1, t).unwrap();
        let fx = a.on_done(tok.attempt(), outcome);
        assert_eq!(
            fx,
            vec![AutoEffect::Dialog {
                profile_id: p1,
                label: label(),
                requested_at: t
            }],
            "{outcome:?}"
        );
        assert!(!tok.is_live());
        assert_eq!(a.on_done(tok.attempt(), outcome), Vec::new(), "only once");
        a.on_state(&exited(p1, ExitReason::AuthFailed));
        assert!(
            !a.is_manual(p1),
            "{outcome:?}: the dialog answered, not the Agent"
        );
    }

    // AwaitingOtp / Connecting of the pending Profile: unchanged; of another: disarmed.
    for same in [
        TunnelState::AwaitingOtp { profile_id: p1 },
        TunnelState::Connecting { profile_id: p1 },
    ] {
        let mut a = AutoOtp::new();
        let tok = request(&mut a, p1, t).unwrap();
        a.on_state(&same);
        assert!(tok.is_live(), "{same:?}");
    }
    for other in [
        TunnelState::AwaitingOtp { profile_id: p2 },
        TunnelState::Connecting { profile_id: p2 },
    ] {
        let mut a = AutoOtp::new();
        let tok = request(&mut a, p1, t).unwrap();
        a.on_state(&other);
        assert!(!tok.is_live(), "{other:?}");
    }
    // Nothing pending: AwaitingOtp changes nothing.
    let mut a = AutoOtp::new();
    a.on_state(&TunnelState::AwaitingOtp { profile_id: p1 });
    assert!(!a.is_manual(p1));

    // Exited: each reason by name; every other end state disarms and clears answered.
    for (reason, rejected) in reasons() {
        let mut a = AutoOtp::new();
        let tok = request(&mut a, p1, t).unwrap();
        a.on_state(&exited(p1, reason.clone()));
        assert!(!tok.is_live(), "{reason:?}");
        assert_eq!(a.is_manual(p1), rejected, "{reason:?}");
    }
    for end in [
        TunnelState::Idle {},
        TunnelState::Disconnecting {},
        TunnelState::Suspended {
            profile_id: p1,
            at: 1,
        },
        connected(p1),
    ] {
        let mut a = AutoOtp::new();
        let tok = request(&mut a, p1, t).unwrap();
        a.on_state(&end);
        assert!(!tok.is_live(), "{end:?}");
        a.on_state(&exited(p1, ExitReason::AuthFailed));
        assert!(!a.is_manual(p1), "{end:?} cleared answered");
    }

    // Helper down and Quit disarm.
    let mut a = AutoOtp::new();
    let tok = request(&mut a, p1, t).unwrap();
    a.on_helper_down();
    assert!(!tok.is_live());
    let tok = request(&mut a, p1, t).unwrap();
    a.on_quit();
    assert!(!tok.is_live());
    assert_eq!(
        a.on_done(tok.attempt(), TotpOutcome::SendFailed),
        Vec::new()
    );
}

/// T14: a rejected automatic code gives one manual round per Profile, ended by a success.
#[test]
fn manual_round_then_auto() {
    let t = Instant::now();
    let (p1, p2) = (id(P1), id(P2));
    let mut a = AutoOtp::new();
    let tok = request(&mut a, p1, t).unwrap();
    a.on_done(tok.attempt(), TotpOutcome::Sent);
    a.on_state(&TunnelState::Connecting { profile_id: p1 });
    a.on_state(&exited(p1, ExitReason::AuthFailed));
    assert!(request(&mut a, p1, t).is_none(), "manual round");
    // The manual code is rejected too: still manual.
    a.on_state(&exited(p1, ExitReason::AuthFailed));
    assert!(request(&mut a, p1, t + Duration::from_secs(1)).is_none());
    // P2 stays automatic meanwhile.
    let tok2 = request(&mut a, p2, t).unwrap();
    assert!(tok2.is_live());
    // AuthFailed of P1 while P2 was answered: P2 does not turn manual, P1 stays manual.
    a.on_state(&exited(p1, ExitReason::AuthFailed));
    assert!(!a.is_manual(p2));
    // A success of P1 makes it automatic again.
    a.on_state(&connected(p1));
    assert!(!a.is_manual(p1));
    assert!(request(&mut a, p1, t).is_some());
    // Exited of P2 while P1 answered: neither turns manual.
    a.on_state(&exited(p2, ExitReason::AuthFailed));
    assert!(!a.is_manual(p1) && !a.is_manual(p2));
}

/// T15: `Debug` holds ids and counts only.
#[test]
fn debug_has_no_label() {
    let mut a = AutoOtp::new();
    let tok = request(&mut a, id(P1), Instant::now()).unwrap();
    for text in [format!("{a:?}"), format!("{a:#?}"), format!("{tok:?}")] {
        assert!(!text.contains("PLANTED"), "{text}");
    }
    assert!(format!("{a:?}").contains(P1));
}
