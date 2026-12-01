//! Task 018 T20–T33, T92: the code prompt in the Tunnel state machine.

use std::net::IpAddr;

use proptest::prelude::*;

use super::*;
use crate::ipc::{ExitKind, OtpLabel, TunnelState};
use crate::openconnect::{Prompt, PromptKind};
use crate::profile::Fingerprint;

const T1: Ticket = Ticket(1);
const T2: Ticket = Ticket(2);
const T3: Ticket = Ticket(3);
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn id() -> ProfileId {
    ProfileId::parse("3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f").unwrap()
}

fn label(s: &str) -> OtpLabel {
    OtpLabel::from_line(s.as_bytes()).unwrap()
}

fn prompt_of(text: &str, before_secret: bool) -> Signal {
    Signal::Prompt(Prompt {
        kind: PromptKind::of_line(text.as_bytes()),
        label: OtpLabel::from_line(text.as_bytes()),
        before_secret,
    })
}

fn code_prompt() -> Signal {
    prompt_of("Verification code: ", false)
}

fn sig(signal: Signal) -> Input {
    Input::Signal { signal, at: 5 }
}

fn running(auth: AuthInput) -> Machine {
    let mut m = Machine::new();
    m.handle(Input::Connect {
        ticket: T1,
        profile_id: id(),
        auth,
    });
    m.handle(Input::StartFinished(StartResult::Started));
    m
}

fn awaiting() -> Machine {
    let mut m = running(AuthInput::Password);
    m.handle(sig(code_prompt()));
    assert_eq!(m.status(), TunnelState::AwaitingOtp { profile_id: id() });
    m
}

fn teardown(otp_awaiting: bool) -> Vec<Effect> {
    let mut v = Vec::new();
    if otp_awaiting {
        v.push(Effect::CancelOtpTimer);
    }
    v.extend([
        Effect::Signal(Stage::Int),
        Effect::SetTimer(Stage::Int),
        Effect::Publish(TunnelState::Disconnecting {}),
    ]);
    v
}

fn exited(reason: ExitReason, was_connected: bool) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(),
        reason,
        at: 7,
        was_connected,
    }
}

fn gone() -> Input {
    Input::ChildExited {
        kind: ExitKind::Signal(2),
        at: 7,
    }
}

fn pin() -> Fingerprint {
    Fingerprint::try_from(PIN).unwrap()
}

/// T20: the first code prompt of a password run asks for the code.
#[test]
fn first_prompt_requests() {
    let mut m = running(AuthInput::Password);
    let fx = m.handle(sig(code_prompt()));
    assert_eq!(
        fx,
        vec![
            Effect::RequestOtp {
                profile_id: id(),
                label: label("Verification code: "),
            },
            Effect::SetOtpTimer,
            Effect::Publish(TunnelState::AwaitingOtp { profile_id: id() }),
        ]
    );
}

/// T21: `Status` reports `AwaitingOtp`.
#[test]
fn status_reports_awaiting() {
    let mut m = awaiting();
    assert_eq!(
        m.handle(Input::Status { ticket: T2 }),
        vec![Effect::Reply {
            ticket: T2,
            reply: Reply::Status {
                state: TunnelState::AwaitingOtp { profile_id: id() },
                kill_switch: crate::killswitch::KillSwitchStatus::Inactive,
            }
        }]
    );
}

/// T22: a second prompt while the first is unanswered tears down; nothing is written.
#[test]
fn second_prompt_while_awaiting() {
    let mut m = awaiting();
    let fx = m.handle(sig(code_prompt()));
    assert_eq!(fx, teardown(true));
    assert!(!fx.contains(&Effect::WriteOtp));
    m.handle(gone());
    assert_eq!(m.status(), exited(ExitReason::UnexpectedPrompt, false));
}

/// T23: a prompt after the answer tears down.
#[test]
fn prompt_after_answer() {
    let mut m = awaiting();
    m.handle(Input::ProvideOtp { ticket: T2 });
    assert_eq!(m.handle(sig(code_prompt())), teardown(false));
    m.handle(gone());
    assert_eq!(m.status(), exited(ExitReason::UnexpectedPrompt, false));
}

/// T24: a prompt in a cookie run tears down.
#[test]
fn prompt_in_cookie_run() {
    let mut m = running(AuthInput::Cookie);
    assert_eq!(m.handle(sig(code_prompt())), teardown(false));
    m.handle(gone());
    assert_eq!(m.status(), exited(ExitReason::UnexpectedPrompt, false));
}

/// r2 F1: a prompt with no label is refused in the one answering cell, whatever its kind (a
/// `Code` with no label is built here; the tracker never gives one), and nothing is written.
#[test]
fn prompt_without_label_refused() {
    for kind in [
        PromptKind::Code,
        PromptKind::Other,
        PromptKind::SecretField,
        PromptKind::IdentityField,
        PromptKind::CertQuestion,
    ] {
        let mut m = running(AuthInput::Password);
        let fx = m.handle(sig(Signal::Prompt(Prompt {
            label: None,
            kind,
            before_secret: false,
        })));
        assert_eq!(fx, teardown(false), "{kind:?}");
        assert!(!fx.iter().any(|e| matches!(e, Effect::RequestOtp { .. })));
        m.handle(gone());
        assert_eq!(m.status(), exited(ExitReason::UnexpectedPrompt, false));
    }
    // After a failure signal, the recorded reason ends the run.
    let mut m = running(AuthInput::Password);
    m.handle(sig(Signal::AuthFailed));
    let fx = m.handle(sig(Signal::Prompt(Prompt {
        label: None,
        kind: PromptKind::Other,
        before_secret: false,
    })));
    assert_eq!(fx, teardown(false));
    m.handle(gone());
    assert_eq!(m.status(), exited(ExitReason::AuthFailed, false));
}

/// T25: after a failure signal a prompt is never answered; the run ends with that failure.
#[test]
fn prompt_after_failure_keeps_reason() {
    let rows = [
        (Signal::AuthFailed, ExitReason::AuthFailed),
        (
            Signal::CertUntrusted { pin: pin() },
            ExitReason::CertUntrusted { pin: pin() },
        ),
        (
            Signal::CertMismatch { pin: pin() },
            ExitReason::CertMismatch { pin: pin() },
        ),
        (Signal::CookieRejected, ExitReason::CookieRejected),
    ];
    for (failure, reason) in rows {
        let mut m = running(AuthInput::Password);
        m.handle(sig(failure));
        let fx = m.handle(sig(prompt_of(
            "Enter 'yes' to accept, 'no' to abort; anything else to view: ",
            false,
        )));
        assert_eq!(fx, teardown(false), "{reason:?}");
        let mut m2 = running(AuthInput::Password);
        m2.handle(sig(Signal::AuthFailed));
        assert_eq!(m2.handle(sig(code_prompt())), teardown(false));
        m.handle(gone());
        assert_eq!(m.status(), exited(reason.clone(), false), "{reason:?}");
    }
}

/// T26: a prompt after `Connected` tears down; `was_connected` holds.
#[test]
fn prompt_after_connected() {
    let mut m = running(AuthInput::Password);
    m.handle(sig(Signal::Connected {
        ip: "10.0.0.5".parse::<IpAddr>().unwrap(),
    }));
    let fx = m.handle(sig(code_prompt()));
    assert_eq!(
        fx[..2],
        [Effect::Signal(Stage::Int), Effect::SetTimer(Stage::Int)]
    );
    m.handle(gone());
    assert_eq!(m.status(), exited(ExitReason::UnexpectedPrompt, true));
}

/// Machines in each phase (with a name).
fn phases() -> Vec<(&'static str, Machine)> {
    let mut starting = Machine::new();
    starting.handle(Input::Connect {
        ticket: T1,
        profile_id: id(),
        auth: AuthInput::Password,
    });
    let mut stopping = running(AuthInput::Password);
    stopping.handle(Input::Disconnect { ticket: T2 });
    let mut ex = running(AuthInput::Password);
    ex.handle(gone());
    let mut answered = awaiting();
    answered.handle(Input::ProvideOtp { ticket: T2 });
    vec![
        ("idle", Machine::new()),
        ("starting", starting),
        ("running password", running(AuthInput::Password)),
        ("running cookie", running(AuthInput::Cookie)),
        ("awaiting", awaiting()),
        ("answered", answered),
        ("stopping", stopping),
        ("exited", ex),
    ]
}

/// T27, T92: only the first code-kind prompt of a password run, read after the secret write,
/// asks for the code; every other (phase, prompt) pair does not.
#[test]
fn every_phase_prompt_pair() {
    // A label built here, whatever kind it gets.
    let built = prompt_of("Zz9 built-in-test:", false);
    let shapes = [
        ("code", code_prompt(), true),
        (
            "code before secret",
            prompt_of("Verification code: ", true),
            false,
        ),
        (
            "cert",
            prompt_of(
                "Enter 'yes' to accept, 'no' to abort; anything else to view: ",
                false,
            ),
            false,
        ),
        ("password", prompt_of("Password:", false), false),
        ("username", prompt_of("Username:", false), false),
        ("group", prompt_of("GROUP: [a|b]:", false), false),
        ("other", prompt_of("Continue:", false), false),
        ("built", built, false),
    ];
    for (pname, base) in phases() {
        for (sname, shape, kind_ok) in &shapes {
            let mut m = base.clone();
            let fx = m.handle(sig(shape.clone()));
            let asked = fx.iter().any(|e| matches!(e, Effect::RequestOtp { .. }));
            let want = *kind_ok && pname == "running password";
            assert_eq!(asked, want, "{pname} {sname}");
        }
    }
}

/// T28: a prompt read before the secret write, or reaching the machine in `Starting`, is
/// refused.
#[test]
fn prompt_before_secret() {
    let mut m = running(AuthInput::Password);
    assert_eq!(
        m.handle(sig(prompt_of("Verification code: ", true))),
        teardown(false)
    );
    let mut s = Machine::new();
    s.handle(Input::Connect {
        ticket: T1,
        profile_id: id(),
        auth: AuthInput::Password,
    });
    assert_eq!(s.handle(sig(code_prompt())), Vec::<Effect>::new());
    let fx = s.handle(Input::StartFinished(StartResult::Started));
    assert_eq!(
        fx,
        vec![
            Effect::Reply {
                ticket: T1,
                reply: Reply::Connecting { profile_id: id() }
            },
            Effect::Signal(Stage::Int),
            Effect::SetTimer(Stage::Int),
            Effect::Publish(TunnelState::Disconnecting {}),
        ]
    );
    s.handle(gone());
    assert_eq!(s.status(), exited(ExitReason::UnexpectedPrompt, false));
}

/// T29: the code timer tears down with `OtpTimeout`; elsewhere `OtpDeadline` does nothing.
#[test]
fn otp_deadline_times_out() {
    let mut m = awaiting();
    assert_eq!(
        m.handle(Input::OtpDeadline),
        vec![
            Effect::Signal(Stage::Int),
            Effect::SetTimer(Stage::Int),
            Effect::Publish(TunnelState::Disconnecting {}),
        ]
    );
    m.handle(gone());
    assert_eq!(m.status(), exited(ExitReason::OtpTimeout, false));
    for (name, base) in phases() {
        if name == "awaiting" {
            continue;
        }
        let mut m = base.clone();
        assert!(m.handle(Input::OtpDeadline).is_empty(), "{name}");
        assert_eq!(m.status(), base.status(), "{name}");
    }
}

/// T30: a `Disconnect` or `Shutdown` joining a Helper-side teardown.
#[test]
fn self_teardown_with_waiters_and_shutdown() {
    let mut m = awaiting();
    m.handle(Input::OtpDeadline);
    assert_eq!(
        m.handle(Input::Disconnect { ticket: T2 }),
        Vec::<Effect>::new()
    );
    assert_eq!(m.handle(Input::Shutdown), Vec::<Effect>::new());
    let fx = m.handle(gone());
    assert_eq!(
        fx,
        vec![
            Effect::CancelTimer,
            Effect::Reply {
                ticket: T2,
                reply: Reply::Disconnected {
                    how: Teardown::Clean
                }
            },
            Effect::ShutdownDone,
            Effect::Publish(exited(ExitReason::OtpTimeout, false)),
        ]
    );
}

/// T31: `ProvideOtp` only while awaiting; a second one is refused.
#[test]
fn provide_otp_only_when_awaiting() {
    let mut m = awaiting();
    assert_eq!(
        m.handle(Input::ProvideOtp { ticket: T2 }),
        vec![
            Effect::CancelOtpTimer,
            Effect::WriteOtp,
            Effect::Reply {
                ticket: T2,
                reply: Reply::Connecting { profile_id: id() }
            },
            Effect::Publish(TunnelState::Connecting { profile_id: id() }),
        ]
    );
    assert_eq!(
        m.handle(Input::ProvideOtp { ticket: T3 }),
        vec![Effect::Reply {
            ticket: T3,
            reply: Reply::Refused {
                error: TunnelError::NotAwaitingOtp
            }
        }]
    );
    for (name, base) in phases() {
        if name == "awaiting" {
            continue;
        }
        let mut m = base.clone();
        assert_eq!(
            m.handle(Input::ProvideOtp { ticket: T3 }),
            vec![Effect::Reply {
                ticket: T3,
                reply: Reply::Refused {
                    error: TunnelError::NotAwaitingOtp
                }
            }],
            "{name}"
        );
        assert_eq!(m.status(), base.status(), "{name}");
    }
}

/// T32: the deadline and the code race: whichever the machine takes first wins.
#[test]
fn race_both_orders() {
    let mut m = awaiting();
    m.handle(Input::OtpDeadline);
    let fx = m.handle(Input::ProvideOtp { ticket: T2 });
    assert!(!fx.contains(&Effect::WriteOtp));
    assert_eq!(
        fx,
        vec![Effect::Reply {
            ticket: T2,
            reply: Reply::Refused {
                error: TunnelError::NotAwaitingOtp
            }
        }]
    );
    let mut m = awaiting();
    assert!(
        m.handle(Input::ProvideOtp { ticket: T2 })
            .contains(&Effect::WriteOtp)
    );
    assert_eq!(m.handle(Input::OtpDeadline), Vec::<Effect>::new());
    assert_eq!(m.status(), TunnelState::Connecting { profile_id: id() });
}

/// P14–P16: leaving `AwaitingOtp` by `Disconnect`, `Shutdown` or the child's exit cancels the
/// timer.
#[test]
fn leaving_awaiting_cancels_the_timer() {
    let mut m = awaiting();
    assert_eq!(
        m.handle(Input::Disconnect { ticket: T2 })[0],
        Effect::CancelOtpTimer
    );
    let mut m = awaiting();
    assert_eq!(m.handle(Input::Shutdown)[0], Effect::CancelOtpTimer);
    let mut m = awaiting();
    assert_eq!(m.handle(gone())[0], Effect::CancelOtpTimer);
    assert_eq!(
        m.status(),
        exited(
            ExitReason::Exited {
                code_or_signal: ExitKind::Signal(2)
            },
            false
        )
    );
}

fn any_input() -> impl Strategy<Value = Input> {
    prop_oneof![
        Just(Input::Connect {
            ticket: T1,
            profile_id: id(),
            auth: AuthInput::Password
        }),
        Just(Input::Connect {
            ticket: T1,
            profile_id: id(),
            auth: AuthInput::Cookie
        }),
        Just(Input::Disconnect { ticket: T2 }),
        Just(Input::Shutdown),
        Just(Input::StartFinished(StartResult::Started)),
        Just(gone()),
        Just(Input::Deadline(Stage::Int)),
        Just(Input::Deadline(Stage::Term)),
        Just(Input::ProvideOtp { ticket: T3 }),
        Just(Input::OtpDeadline),
        Just(sig(code_prompt())),
        Just(sig(prompt_of("Password:", false))),
        Just(sig(Signal::AuthFailed)),
    ]
}

proptest! {
    /// T33: per `Connect`, at most one `RequestOtp` and one `WriteOtp`; a `WriteOtp` only after
    /// a `RequestOtp` of the same run with no teardown signal between.
    #[test]
    fn proptest_otp_sequences(inputs in proptest::collection::vec(any_input(), 0..40)) {
        let mut m = Machine::new();
        let (mut requests, mut writes, mut asked) = (0, 0, false);
        for input in inputs {
            if matches!(input, Input::Connect { .. }) && matches!(m.status(), TunnelState::Idle {} | TunnelState::Exited { .. }) {
                requests = 0;
                writes = 0;
                asked = false;
            }
            for e in m.handle(input) {
                match e {
                    Effect::RequestOtp { .. } => { requests += 1; asked = true; }
                    Effect::WriteOtp => { prop_assert!(asked); writes += 1; }
                    Effect::Signal(_) => asked = false,
                    _ => {}
                }
            }
            prop_assert!(requests <= 1);
            prop_assert!(writes <= 1);
        }
    }
}

/// D16 (task 014 merged): `Suspend` while a code is asked runs the suspend as from `Running`:
/// the code timer is cancelled, SIGHUP is sent, and the child's exit ends `Suspended`.
#[test]
fn suspend_while_awaiting_otp() {
    let mut m = awaiting();
    assert_eq!(
        m.handle(Input::Suspend { ticket: T2 }),
        vec![
            Effect::CancelOtpTimer,
            Effect::Signal(Stage::Hup),
            Effect::SetTimer(Stage::Hup),
            Effect::Publish(TunnelState::Disconnecting {}),
        ]
    );
    // A late code and a late timer change nothing.
    assert_eq!(
        m.handle(Input::ProvideOtp { ticket: T3 }),
        vec![Effect::Reply {
            ticket: T3,
            reply: Reply::Refused {
                error: TunnelError::NotAwaitingOtp
            }
        }]
    );
    assert_eq!(m.handle(Input::OtpDeadline), Vec::<Effect>::new());
    let fx = m.handle(gone());
    assert!(fx.contains(&Effect::Reply {
        ticket: T2,
        reply: Reply::Suspended {
            how: crate::ipc::SuspendHow::Hangup
        }
    }));
    assert_eq!(
        m.status(),
        TunnelState::Suspended {
            profile_id: id(),
            at: 7
        }
    );
    // Once answered (or never asked), a suspend has no timer to cancel.
    let mut m = awaiting();
    m.handle(Input::ProvideOtp { ticket: T2 });
    assert_eq!(
        m.handle(Input::Suspend { ticket: T3 })[0],
        Effect::Signal(Stage::Hup)
    );
}
