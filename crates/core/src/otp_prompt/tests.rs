//! Task 018 T70–T76, T78: the code dialog's state model without the OS.

use std::time::{Duration, Instant};

use secrecy::ExposeSecret;

use super::*;
use crate::ipc::{ExitKind, ExitReason};
use crate::profile::{ProfileFields, ProfileInput};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const CODE: &str = "PLANTED-otp-018";
const LABEL: &str = "PLANTED-label-018:";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn work() -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(P1), fields)
}

fn label(s: &str) -> OtpLabel {
    OtpLabel::from_line(s.as_bytes()).unwrap()
}

fn type_code(s: &mut OtpState, text: &str) {
    match s.edit() {
        Some(Secret::Edit(b)) => {
            b.clear();
            b.insert_text(text, 0);
        }
        _ => panic!("not editable"),
    }
}

fn opened(t: Instant) -> OtpState {
    let mut s = OtpState::new();
    let fx = s.on_requested(id(P1), Some(&work()), label("Verification code: "), t);
    assert_eq!(fx, vec![OtpEffect::Show]);
    s
}

/// T70: the texts at open.
#[test]
fn open_texts() {
    let t = Instant::now();
    let s = opened(t);
    let v = s.view(t).unwrap();
    assert_eq!(v.title, "Code for Work");
    assert_eq!(v.hint, "The server asks: \"Verification code: \"");
    assert_eq!(v.countdown, "60 s left");
    assert!(v.field && v.cancel && !v.connect);
    assert_eq!(v.error, None);
    assert_eq!(s.profile(), Some(id(P1)));
}

/// T71: an unknown Profile's title.
#[test]
fn unknown_profile_title() {
    let t = Instant::now();
    let mut s = OtpState::new();
    let _ = s.on_requested(id(P2), None, label("Code:"), t);
    assert_eq!(s.view(t).unwrap().title, "Code for unknown Profile");
}

/// T72: Connect sends once; Cancel cancels; an invalid code shows its rule.
#[test]
fn connect_and_cancel() {
    let t = Instant::now();
    let mut s = opened(t);
    type_code(&mut s, CODE);
    assert!(s.view(t).unwrap().connect);
    let fx = s.update(OtpMsg::Connect);
    match fx.as_slice() {
        [OtpEffect::Send { profile_id, code }] => {
            assert_eq!(*profile_id, id(P1));
            assert_eq!(code.expose_secret(), CODE);
        }
        other => panic!("{other:?}"),
    }
    let v = s.view(t).unwrap();
    assert!(!v.field && !v.connect && !v.cancel);
    assert_eq!(s.update(OtpMsg::Connect), Vec::<OtpEffect>::new());
    assert_eq!(s.update(OtpMsg::Cancel), Vec::<OtpEffect>::new());
    match s.edit() {
        Some(Secret::Show(b)) => assert!(b.is_empty()),
        _ => panic!("editable while sending"),
    }

    let mut s = opened(t);
    assert_eq!(
        s.update(OtpMsg::Cancel),
        vec![OtpEffect::Close, OtpEffect::Cancel { profile_id: id(P1) }]
    );
    assert!(s.view(t).is_none());

    for (text, want) in [
        ("", "Required"),
        (&"1".repeat(65)[..], "At most 64 characters"),
        ("12 34", "Letters, digits and symbols only, no spaces"),
        ("12é", "Letters, digits and symbols only, no spaces"),
    ] {
        let mut s = opened(t);
        type_code(&mut s, text);
        assert!(s.update(OtpMsg::Connect).is_empty(), "{text:?}");
        assert_eq!(s.view(t).unwrap().error, Some(want), "{text:?}");
        assert!(s.view(t).unwrap().field);
    }
}

/// T73: every (phase, message) pair.
#[test]
fn every_phase_msg_pair() {
    let t = Instant::now();
    let mut hidden = OtpState::new();
    for m in [OtpMsg::Connect, OtpMsg::Cancel, OtpMsg::CloseRequested] {
        assert!(hidden.update(m).is_empty(), "{m:?}");
    }
    let mut s = opened(t);
    assert_eq!(
        s.update(OtpMsg::CloseRequested),
        vec![OtpEffect::Close, OtpEffect::Cancel { profile_id: id(P1) }]
    );
    let mut s = opened(t);
    type_code(&mut s, "123456");
    let _ = s.update(OtpMsg::Connect);
    assert_eq!(s.update(OtpMsg::CloseRequested), vec![OtpEffect::Close]);
    assert!(s.profile().is_none());
}

/// T74: the countdown and its deadline.
#[test]
fn countdown_and_deadline() {
    let t = Instant::now();
    let s = opened(t);
    for (after, want) in [
        (Duration::ZERO, "60 s left"),
        (Duration::from_millis(500), "60 s left"),
        (Duration::from_secs(1), "59 s left"),
        (Duration::from_millis(59_500), "1 s left"),
        (Duration::from_secs(61), "0 s left"),
    ] {
        assert_eq!(s.view(t + after).unwrap().countdown, want, "{after:?}");
    }
    assert_eq!(s.next_deadline(t), Some(t + Duration::from_secs(1)));
    assert_eq!(
        s.next_deadline(t + Duration::from_millis(1500)),
        Some(t + Duration::from_secs(2))
    );
    assert_eq!(s.next_deadline(t + Duration::from_secs(60)), None);
    assert_eq!(OtpState::new().next_deadline(t), None);
}

/// T75: Tunnel states, the Helper going down and the send's outcome.
#[test]
fn state_and_helper_rows() {
    let t = Instant::now();
    let p1 = id(P1);
    let mut s = opened(t);
    assert_eq!(
        s.on_state(&TunnelState::AwaitingOtp { profile_id: p1 }),
        Vec::<OtpEffect>::new()
    );
    assert_eq!(s.on_helper_down(), Vec::<OtpEffect>::new());
    assert!(s.profile().is_some());
    let closing = [
        TunnelState::Idle {},
        TunnelState::Connecting { profile_id: p1 },
        TunnelState::AwaitingOtp { profile_id: id(P2) },
        TunnelState::Connected {
            profile_id: p1,
            ip: "10.0.0.1".parse().unwrap(),
            since: 0,
        },
        TunnelState::Disconnecting {},
        TunnelState::Suspended {
            profile_id: p1,
            at: 0,
        },
        TunnelState::Exited {
            profile_id: p1,
            reason: ExitReason::OtpTimeout,
            at: 0,
            was_connected: false,
        },
        TunnelState::Exited {
            profile_id: p1,
            reason: ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
            at: 0,
            was_connected: false,
        },
    ];
    for state in &closing {
        let mut s = opened(t);
        assert_eq!(s.on_state(state), vec![OtpEffect::Close], "{state:?}");
    }
    // Sending: Helper down closes; each outcome closes.
    for outcome in [
        OtpOutcome::Sent,
        OtpOutcome::NotAwaiting,
        OtpOutcome::Failed,
    ] {
        let mut s = opened(t);
        type_code(&mut s, "123456");
        let _ = s.update(OtpMsg::Connect);
        assert_eq!(s.on_sent(outcome), vec![OtpEffect::Close], "{outcome:?}");
    }
    let mut s = opened(t);
    assert_eq!(s.on_sent(OtpOutcome::Sent), Vec::<OtpEffect>::new());
    type_code(&mut s, "123456");
    let _ = s.update(OtpMsg::Connect);
    assert_eq!(s.on_helper_down(), vec![OtpEffect::Close]);
    // Window failed while editing = Cancel.
    let mut s = opened(t);
    assert_eq!(
        s.on_window_failed(),
        vec![OtpEffect::Close, OtpEffect::Cancel { profile_id: p1 }]
    );
    // Profiles: renamed / gone.
    let mut s = opened(t);
    s.on_profiles(&[]);
    assert_eq!(s.view(t).unwrap().title, "Code for unknown Profile");
    s.on_profiles(&[work()]);
    assert_eq!(s.view(t).unwrap().title, "Code for Work");
    s.on_quit();
    assert!(s.view(t).is_none());
}

/// T76: `Debug` holds no planted code or label.
#[test]
fn debug_redacted() {
    let t = Instant::now();
    let mut s = OtpState::new();
    let _ = s.on_requested(id(P1), Some(&work()), label(LABEL), t);
    type_code(&mut s, CODE);
    let view = s.view(t).unwrap();
    let text = format!("{s:?} {view:?}");
    let fx = s.update(OtpMsg::Connect);
    let text = format!("{text} {fx:?} {fx:#?}");
    assert!(!text.contains(CODE), "{text}");
    assert!(!text.contains("PLANTED-label"), "{text}");
}

/// T78: a second request reuses the dialog with a fresh field and focus.
#[test]
fn second_request_reuses() {
    let t = Instant::now();
    let mut s = opened(t);
    type_code(&mut s, "123");
    let f1 = s.view(t).unwrap().focus;
    let later = t + Duration::from_secs(5);
    let fx = s.on_requested(id(P1), Some(&work()), label("Response:"), later);
    assert_eq!(fx, vec![OtpEffect::Show]);
    let v = s.view(later).unwrap();
    assert_ne!(v.focus, f1);
    assert!(!v.connect);
    assert_eq!(v.countdown, "60 s left");
    assert_eq!(v.hint, "The server asks: \"Response:\"");
}
