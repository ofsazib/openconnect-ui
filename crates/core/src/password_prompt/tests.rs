//! Task 012 T01–T13, T04b: the password prompt's state model without the OS.

use proptest::prelude::*;
use secrecy::ExposeSecret;

use super::*;
use crate::ipc::ExitKind;
use crate::profile::{Fingerprint, ProfileFields, ProfileInput};
use crate::ui_model::Notice;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const PW: &str = "PLANTED-pw-012";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str, user: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: user.into(),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn work() -> Profile {
    profile(P1, "Work", "alice")
}

fn home() -> Profile {
    profile(P2, "Home", "bob")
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

fn suspended(i: &str) -> TunnelState {
    TunnelState::Suspended {
        profile_id: id(i),
        at: 0,
    }
}

fn pin() -> Fingerprint {
    Fingerprint::try_from(PIN).unwrap()
}

/// Every exit reason.
fn reasons() -> Vec<ExitReason> {
    vec![
        ExitReason::AuthFailed,
        ExitReason::Exited {
            code_or_signal: ExitKind::Code(1),
        },
        ExitReason::CertMismatch { pin: pin() },
        ExitReason::CertUntrusted { pin: pin() },
        ExitReason::CookieRejected,
    ]
}

fn type_text(s: &mut PromptState, text: &str) {
    match s.edit() {
        Some(Secret::Edit(b)) => {
            b.clear();
            b.insert_text(text, 0);
        }
        _ => panic!("field not editable"),
    }
}

fn kinds(effects: &[PromptEffect]) -> Vec<&'static str> {
    effects
        .iter()
        .map(|e| match e {
            PromptEffect::Show => "Show",
            PromptEffect::Close => "Close",
            PromptEffect::Probe { .. } => "Probe",
            PromptEffect::Connect { .. } => "Connect",
            PromptEffect::Store { .. } => "Store",
        })
        .collect()
}

fn probe_of(effects: &[PromptEffect]) -> ProbeId {
    effects
        .iter()
        .find_map(|e| match e {
            PromptEffect::Probe { probe, .. } => Some(*probe),
            _ => None,
        })
        .unwrap()
}

/// Opened for Work, `PW` typed, Remember as given.
fn editing(remember: bool) -> PromptState {
    let mut s = PromptState::new();
    s.open(&work(), Cause::NoPassword);
    type_text(&mut s, PW);
    s.update(PromptMsg::SetRemember(remember));
    s
}

/// Work's `Connect` sent as click 7.
fn in_flight(remember: bool) -> PromptState {
    let mut s = editing(remember);
    let fx = s.update(PromptMsg::Connect);
    assert_eq!(kinds(&fx), ["Connect"]);
    s.on_click_started(ClickId::for_test(7));
    s
}

/// As [`in_flight`], with `Connecting{Work}` seen.
fn seen(remember: bool) -> PromptState {
    let mut s = in_flight(remember);
    assert!(s.on_state(&connecting(P1)).is_empty());
    s
}

/// T01 (AC1): the texts per cause.
#[test]
fn open_texts_per_cause() {
    let mut s = PromptState::new();
    let fx = s.open(&work(), Cause::NoPassword);
    assert_eq!(kinds(&fx), ["Show", "Probe"]);
    match &fx[1] {
        PromptEffect::Probe {
            profile_id,
            username,
            ..
        } => {
            assert_eq!(*profile_id, id(P1));
            assert_eq!(username.as_str(), "alice");
        }
        _ => panic!(),
    }
    let v = s.view().unwrap();
    assert_eq!(v.title, "Connect to Work");
    assert_eq!(v.body, "Password for alice");
    assert!(!v.failed && v.field && v.cancel && v.remember_enabled);
    assert!(!v.connect, "empty field");
    assert!(!v.remember);
    assert_eq!(v.error, None);
    let mut s = PromptState::new();
    s.open(&work(), Cause::AuthFailed);
    let v = s.view().unwrap();
    assert!(v.failed);
    assert_eq!(FAILED_TEXT, "Authentication failed — try again");
    assert_eq!(s.profile(), Some(id(P1)));
}

/// T02 (AC2): a valid password gives exactly one `Connect` with it; the controls go disabled.
#[test]
fn valid_connect_emits_one() {
    let mut s = editing(false);
    assert!(s.view().unwrap().connect);
    let fx = s.update(PromptMsg::Connect);
    match fx.as_slice() {
        [
            PromptEffect::Connect {
                profile_id,
                password,
            },
        ] => {
            assert_eq!(*profile_id, id(P1));
            assert_eq!(password.expose_secret(), PW);
        }
        other => panic!("{other:?}"),
    }
    let v = s.view().unwrap();
    assert_eq!(v.body, "Connecting…");
    assert!(!v.field && !v.remember_enabled && !v.connect && !v.cancel && !v.failed);
    assert!(s.connecting());
    assert!(s.update(PromptMsg::Connect).is_empty());
    match s.edit() {
        Some(Secret::Show(b)) => assert!(b.is_empty()),
        _ => panic!("field editable while connecting"),
    }
}

/// T03 (AC2, §8, §8b): the password rule's refusals show inline and send nothing; 1024 bytes
/// pass.
#[test]
fn invalid_password_inline_error() {
    let long = "a".repeat(1025);
    let rows: [(&str, &str); 5] = [
        ("", "Required"),
        ("a\nb", "Must not contain a line break"),
        ("a\rb", "Must not contain a line break"),
        ("a\0b", "Must not contain NUL"),
        (&long, "At most 1024 bytes"),
    ];
    for (text, error) in rows {
        let mut s = PromptState::new();
        s.open(&work(), Cause::NoPassword);
        type_text(&mut s, text);
        assert!(s.update(PromptMsg::Connect).is_empty(), "{error}");
        assert!(!s.connecting());
        assert_eq!(s.view().unwrap().error, Some(error));
        match s.edit() {
            Some(Secret::Edit(b)) => assert_eq!(b.as_str(), text),
            _ => panic!(),
        }
    }
    let mut s = PromptState::new();
    s.open(&work(), Cause::NoPassword);
    type_text(&mut s, &"a".repeat(1024));
    match s.update(PromptMsg::Connect).as_slice() {
        [PromptEffect::Connect { password, .. }] => {
            assert_eq!(password.expose_secret().len(), 1024);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(s.view().unwrap().error, None);
}

/// One input of the T04 table.
type Input = (&'static str, fn(&mut PromptState) -> Vec<PromptEffect>);

fn t04_inputs() -> Vec<Input> {
    vec![
        ("Connected{P1}", |s| s.on_state(&connected(P1))),
        ("AuthFailed", |s| {
            s.on_state(&exited(P1, ExitReason::AuthFailed))
        }),
        ("Exited{code}", |s| {
            s.on_state(&exited(
                P1,
                ExitReason::Exited {
                    code_or_signal: ExitKind::Code(1),
                },
            ))
        }),
        ("CertMismatch", |s| {
            s.on_state(&exited(P1, ExitReason::CertMismatch { pin: pin() }))
        }),
        ("CertUntrusted", |s| {
            s.on_state(&exited(P1, ExitReason::CertUntrusted { pin: pin() }))
        }),
        ("CookieRejected", |s| {
            s.on_state(&exited(P1, ExitReason::CookieRejected))
        }),
        ("Idle", |s| s.on_state(&TunnelState::Idle {})),
        ("Disconnecting", |s| {
            s.on_state(&TunnelState::Disconnecting {})
        }),
        ("Connecting{P2}", |s| s.on_state(&connecting(P2))),
        ("Connected{P2}", |s| s.on_state(&connected(P2))),
        ("Exited{P2}", |s| {
            s.on_state(&exited(P2, ExitReason::AuthFailed))
        }),
        ("Suspended{P1}", |s| s.on_state(&suspended(P1))),
        ("Suspended{P2}", |s| s.on_state(&suspended(P2))),
        ("AlreadyConnected", |s| {
            s.on_connect_outcome(ClickId::for_test(7), ConnectOutcome::AlreadyConnected)
        }),
        ("Failed", |s| {
            s.on_connect_outcome(ClickId::for_test(7), ConnectOutcome::Failed)
        }),
        ("NoPassword", |s| {
            s.on_connect_outcome(ClickId::for_test(7), ConnectOutcome::NoPassword)
        }),
        ("Notice", |s| {
            s.on_connect_outcome(
                ClickId::for_test(7),
                ConnectOutcome::Notice(Notice::OpenconnectUnavailable),
            )
        }),
        ("HelperDown", PromptState::on_helper_down),
        ("CloseRequested", |s| s.update(PromptMsg::CloseRequested)),
        ("Quit", |s| {
            s.on_quit();
            Vec::new()
        }),
        ("ProfileGone", |s| s.on_profiles(&[home()])),
        ("StartRefused", PromptState::on_start_refused),
    ]
}

/// T04 (AC3, §8b, state matrix): `Store` only for (Remember on, `Connected{P1}`) from
/// `Connecting(P1)`, with the typed password and the sent username.
#[test]
fn store_only_for_remember_and_connected() {
    for remember in [true, false] {
        for (name, input) in t04_inputs() {
            let mut s = seen(remember);
            let fx = input(&mut s);
            let stores: Vec<_> = fx
                .iter()
                .filter_map(|e| match e {
                    PromptEffect::Store {
                        profile_id,
                        username,
                        password,
                    } => Some((*profile_id, username.as_str().to_owned(), password)),
                    _ => None,
                })
                .collect();
            if remember && name == "Connected{P1}" {
                assert_eq!(stores.len(), 1, "{name}");
                assert_eq!(stores[0].0, id(P1));
                assert_eq!(stores[0].1, "alice");
                assert_eq!(stores[0].2.expose_secret(), PW);
                assert_eq!(kinds(&fx), ["Store", "Close"]);
            } else {
                assert!(stores.is_empty(), "{name} remember={remember}");
            }
            if name == "Connected{P1}" && !remember {
                assert_eq!(kinds(&fx), ["Close"]);
            }
        }
    }
    // Editing (reopened after AuthFailed), Remember on, + Connected{P1} → closes, no Store.
    let mut s = seen(true);
    assert_eq!(
        kinds(&s.on_state(&exited(P1, ExitReason::AuthFailed))),
        ["Show"]
    );
    assert_eq!(kinds(&s.on_state(&connected(P1))), ["Close"]);
    // Editing(P2) after a switch from P1 + Connected{P1}.
    let mut s = editing(true);
    s.open(&home(), Cause::AuthFailed);
    assert_eq!(kinds(&s.on_state(&connected(P1))), ["Close"]);
    // Hidden + Connected{P1}.
    let mut s = PromptState::new();
    assert!(s.on_state(&connected(P1)).is_empty());
    // Closed mid-connect, then Connected{P1}.
    let mut s = seen(true);
    assert_eq!(kinds(&s.update(PromptMsg::CloseRequested)), ["Close"]);
    assert!(s.on_state(&connected(P1)).is_empty());
}

/// One step of T04b's sequences (defined here, so no detector in the code knows it).
#[derive(Debug, Clone)]
enum Step {
    Open(bool, bool),
    Type(bool),
    Msg(u8),
    ClickStarted,
    StartRefused,
    Outcome(u8),
    HelperDown,
    Profiles(bool),
    Quit,
    Probe(bool),
    State(u8, bool),
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (any::<bool>(), any::<bool>()).prop_map(|(a, b)| Step::Open(a, b)),
        3 => any::<bool>().prop_map(Step::Type),
        4 => (0u8..5).prop_map(Step::Msg),
        1 => Just(Step::ClickStarted),
        1 => Just(Step::StartRefused),
        1 => (0u8..5).prop_map(Step::Outcome),
        1 => Just(Step::HelperDown),
        1 => any::<bool>().prop_map(Step::Profiles),
        1 => Just(Step::Quit),
        1 => any::<bool>().prop_map(Step::Probe),
        5 => ((0u8..11), any::<bool>()).prop_map(|(k, b)| Step::State(k, b)),
    ]
}

fn state_of(k: u8, p1: bool) -> TunnelState {
    let p = if p1 { P1 } else { P2 };
    match k {
        0 => TunnelState::Idle {},
        1 => connecting(p),
        2 | 3 => connected(p),
        4 => TunnelState::Disconnecting {},
        10 => suspended(p),
        k => exited(p, reasons()[usize::from(k - 5) % 5].clone()),
    }
}

/// What a `Connecting` pre-state holds, read through the public API: its Profile, and the
/// username and password its `Connect` effect carried.
struct Sent {
    profile: ProfileId,
    username: String,
    password: String,
    remember: bool,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]
    /// T04b (G1 default branch, F4): over random sequences of every input — `Connected` of
    /// each Profile in every phase included — each `Store` comes only from a step whose
    /// pre-state is `Connecting` of that Profile with Remember on, and carries the password and
    /// username that phase's `Connect` sent.
    #[test]
    fn store_only_from_connecting_with_remember(steps in prop::collection::vec(step_strategy(), 1..40)) {
        let mut s = PromptState::new();
        let mut sent: Option<Sent> = None;
        let mut last_probe: Option<ProbeId> = None;
        for step in steps {
            let pre_connecting = s.connecting();
            let pre_remember = s.view().is_some_and(|v| v.remember);
            let fx = match step.clone() {
                Step::Open(p1, auth) => {
                    let p = if p1 { work() } else { home() };
                    let c = if auth { Cause::AuthFailed } else { Cause::NoPassword };
                    let fx = s.open(&p, c);
                    if let Some(PromptEffect::Probe { probe, .. }) = fx.iter().find(|e| matches!(e, PromptEffect::Probe { .. })) {
                        last_probe = Some(*probe);
                    }
                    fx
                }
                Step::Type(good) => {
                    if let Some(Secret::Edit(b)) = s.edit() {
                        b.clear();
                        b.insert_text(if good { PW } else { "a\nb" }, 0);
                    }
                    Vec::new()
                }
                Step::Msg(k) => s.update(match k {
                    0 => PromptMsg::Connect,
                    1 => PromptMsg::Cancel,
                    2 => PromptMsg::CloseRequested,
                    3 => PromptMsg::SetRemember(true),
                    _ => PromptMsg::SetRemember(false),
                }),
                Step::ClickStarted => { s.on_click_started(ClickId::for_test(7)); Vec::new() }
                Step::StartRefused => s.on_start_refused(),
                Step::Outcome(k) => s.on_connect_outcome(ClickId::for_test(7), match k {
                    0 => ConnectOutcome::Sent,
                    1 => ConnectOutcome::Failed,
                    2 => ConnectOutcome::AlreadyConnected,
                    3 => ConnectOutcome::NoPassword,
                    _ => ConnectOutcome::Notice(Notice::SpawnFailed),
                }),
                Step::HelperDown => s.on_helper_down(),
                Step::Profiles(both) => if both { s.on_profiles(&[work(), home()]) } else { s.on_profiles(&[home()]) },
                Step::Quit => { s.on_quit(); Vec::new() }
                Step::Probe(yes) => {
                    if let Some(p) = last_probe { s.on_probe(p, Ok(yes)); }
                    Vec::new()
                }
                Step::State(k, p1) => s.on_state(&state_of(k, p1)),
            };
            for e in &fx {
                match e {
                    PromptEffect::Connect { profile_id, password } => {
                        let p = if *profile_id == id(P1) { "alice" } else { "bob" };
                        sent = Some(Sent {
                            profile: *profile_id,
                            username: p.to_owned(),
                            password: password.expose_secret().to_owned(),
                            remember: s.view().is_some_and(|v| v.remember),
                        });
                    }
                    PromptEffect::Store { profile_id, username, password } => {
                        prop_assert!(pre_connecting, "Store from a non-Connecting phase: {step:?}");
                        prop_assert!(pre_remember, "Store with Remember off: {step:?}");
                        let Step::State(k, p1) = step else {
                            return Err(TestCaseError::fail(format!("Store on {step:?}")));
                        };
                        let st = state_of(k, p1);
                        let same = matches!(st, TunnelState::Connected { profile_id: c, .. } if c == *profile_id);
                        prop_assert!(same, "Store on another state");
                        let Some(sent) = &sent else {
                            return Err(TestCaseError::fail("Store before any Connect"));
                        };
                        prop_assert!(sent.remember);
                        prop_assert_eq!(sent.profile, *profile_id);
                        prop_assert_eq!(username.as_str(), sent.username.as_str());
                        prop_assert_eq!(password.expose_secret(), sent.password.as_str());
                    }
                    PromptEffect::Show | PromptEffect::Close | PromptEffect::Probe { .. } => {}
                }
            }
        }
    }
}

/// T05 (AC4): the dialog's own `AuthFailed` reopens it with the failure text, an empty field
/// and Remember kept; a stale one before `Connecting` changes nothing.
#[test]
fn auth_failed_reopens_empty() {
    for remember in [true, false] {
        let mut s = seen(remember);
        let fx = s.on_state(&exited(P1, ExitReason::AuthFailed));
        assert_eq!(kinds(&fx), ["Show"]);
        let v = s.view().unwrap();
        assert!(v.failed && v.field && !v.connect);
        assert_eq!(v.remember, remember);
        assert_eq!(v.body, "Password for alice");
        match s.edit() {
            Some(Secret::Edit(b)) => assert!(b.is_empty()),
            _ => panic!(),
        }
    }
    let mut s = in_flight(true);
    assert!(s.on_state(&exited(P1, ExitReason::AuthFailed)).is_empty());
    assert!(s.connecting());
    for r in reasons().into_iter().skip(1) {
        let mut s = in_flight(true);
        assert!(s.on_state(&exited(P1, r.clone())).is_empty(), "{r:?}");
        assert!(s.on_state(&TunnelState::Idle {}).is_empty());
        assert!(s.connecting());
    }
    // The reopen's focus value changes.
    let mut s = seen(false);
    let before = s.view().unwrap().focus;
    s.on_state(&exited(P1, ExitReason::AuthFailed));
    assert_ne!(s.view().unwrap().focus, before);
}

/// T06 (AC7, §4c): a trigger while open reuses the one dialog.
#[test]
fn trigger_while_open_reuses() {
    let mut s2 = PromptState::new();
    s2.open(&work(), Cause::NoPassword);
    type_text(&mut s2, "x\n");
    s2.update(PromptMsg::Connect);
    assert!(s2.view().unwrap().error.is_some());
    let fx = s2.open(&home(), Cause::AuthFailed);
    assert_eq!(kinds(&fx), ["Show", "Probe"]);
    let v = s2.view().unwrap();
    assert_eq!(v.title, "Connect to Home");
    assert_eq!(v.body, "Password for bob");
    assert!(v.failed);
    assert_eq!(v.error, None);
    match s2.edit() {
        Some(Secret::Edit(b)) => assert!(b.is_empty()),
        _ => panic!(),
    }
    // Connecting(P1) + another trigger: ignored.
    let mut s = in_flight(false);
    assert!(s.open(&home(), Cause::NoPassword).is_empty());
    assert!(s.open(&work(), Cause::NoPassword).is_empty());
    assert!(s.open(&home(), Cause::AuthFailed).is_empty());
    assert!(s.connecting());
    assert_eq!(s.profile(), Some(id(P1)));
    // Connecting(P1) + its own AuthFailed trigger: the reopen.
    assert_eq!(kinds(&s.open(&work(), Cause::AuthFailed)), ["Show"]);
    assert!(s.view().unwrap().failed);
}

/// T07 (AC6, D7): Cancel and the close button drop everything.
#[test]
fn cancel_drops() {
    let mut s = editing(true);
    assert_eq!(kinds(&s.update(PromptMsg::Cancel)), ["Close"]);
    assert!(s.view().is_none());
    assert!(s.edit().is_none());
    let mut s = seen(true);
    assert!(s.update(PromptMsg::Cancel).is_empty());
    assert!(s.connecting());
    assert_eq!(kinds(&s.update(PromptMsg::CloseRequested)), ["Close"]);
    assert!(s.on_state(&connected(P1)).is_empty());
    // A closed dialog is not reopened by its connect's AuthFailed.
    let mut s = seen(true);
    s.update(PromptMsg::CloseRequested);
    assert!(s.on_state(&exited(P1, ExitReason::AuthFailed)).is_empty());
    assert!(s.view().is_none());
}

/// T08 (G5, F2): every phase × every message and every Tunnel state.
#[test]
fn message_filter_table() {
    type Make = fn() -> PromptState;
    let phases: [(&str, Make); 3] = [
        ("Hidden", PromptState::new),
        ("Editing", || editing(false)),
        ("Connecting", || seen(false)),
    ];
    let msgs = [
        PromptMsg::Connect,
        PromptMsg::Cancel,
        PromptMsg::CloseRequested,
        PromptMsg::SetRemember(true),
    ];
    for (phase, make) in phases {
        for msg in msgs {
            let mut s = make();
            let fx = kinds(&s.update(msg));
            let want: &[&str] = match (phase, msg) {
                ("Editing", PromptMsg::Connect) => &["Connect"],
                ("Editing" | "Connecting", PromptMsg::CloseRequested)
                | ("Editing", PromptMsg::Cancel) => &["Close"],
                _ => &[],
            };
            assert_eq!(fx, want, "{phase} {msg:?}");
            if phase == "Editing" && msg == PromptMsg::SetRemember(true) {
                assert!(s.view().unwrap().remember);
            }
            if phase == "Connecting" && msg == PromptMsg::SetRemember(true) {
                assert!(!s.view().unwrap().remember);
            }
        }
        let mut states = vec![
            TunnelState::Idle {},
            TunnelState::Disconnecting {},
            connecting(P1),
            connecting(P2),
            connected(P1),
            connected(P2),
            suspended(P1),
            suspended(P2),
        ];
        for r in reasons() {
            states.push(exited(P1, r.clone()));
            states.push(exited(P2, r));
        }
        for st in states {
            let mut s = make();
            let fx = kinds(&s.on_state(&st));
            let want: &[&str] = match (phase, &st) {
                ("Hidden", _)
                | (
                    "Editing",
                    TunnelState::Idle {}
                    | TunnelState::Exited { .. }
                    | TunnelState::Suspended { .. },
                ) => &[],
                ("Connecting", TunnelState::Connecting { profile_id }) if *profile_id == id(P1) => {
                    &[]
                }
                (
                    "Connecting",
                    TunnelState::Exited {
                        profile_id,
                        reason: ExitReason::AuthFailed,
                        ..
                    },
                ) if *profile_id == id(P1) => &["Show"],
                _ => &["Close"],
            };
            assert_eq!(fx, want, "{phase} {st:?}");
        }
    }
}

/// T09 (D2): Remember's prefill.
#[test]
fn remember_prefill() {
    let mut s = PromptState::new();
    let fx = s.open(&work(), Cause::NoPassword);
    let p = probe_of(&fx);
    assert!(!s.view().unwrap().remember);
    for r in [Ok(false), Err(CredentialError::Locked)] {
        s.on_probe(p, r);
        assert!(!s.view().unwrap().remember, "{r:?}");
    }
    s.on_probe(p, Ok(true));
    assert!(s.view().unwrap().remember);
    // A user toggle wins.
    let mut s = PromptState::new();
    let p = probe_of(&s.open(&work(), Cause::NoPassword));
    s.update(PromptMsg::SetRemember(false));
    s.on_probe(p, Ok(true));
    assert!(!s.view().unwrap().remember);
    // An older probe is ignored.
    let mut s = PromptState::new();
    let old = probe_of(&s.open(&work(), Cause::NoPassword));
    let new = probe_of(&s.open(&home(), Cause::NoPassword));
    assert_ne!(old, new);
    s.on_probe(old, Ok(true));
    assert!(!s.view().unwrap().remember);
    s.on_probe(new, Ok(true));
    assert!(s.view().unwrap().remember);
    // The last dialog Connect's choice is remembered for the Profile.
    let mut s = editing(true);
    s.update(PromptMsg::Connect);
    s.update(PromptMsg::CloseRequested);
    s.open(&work(), Cause::NoPassword);
    assert!(s.view().unwrap().remember);
    s.update(PromptMsg::CloseRequested);
    s.open(&home(), Cause::NoPassword);
    assert!(!s.view().unwrap().remember);
    // While connecting, a probe answer changes nothing.
    let mut s = PromptState::new();
    let p = probe_of(&s.open(&work(), Cause::NoPassword));
    type_text(&mut s, PW);
    s.update(PromptMsg::Connect);
    s.on_probe(p, Ok(true));
    assert!(!s.view().unwrap().remember);
}

/// T10 (§8): Profile changes.
#[test]
fn profiles_update() {
    let mut s = editing(false);
    assert_eq!(kinds(&s.on_profiles(&[home()])), ["Close"]);
    assert!(s.view().is_none());
    let mut s = editing(false);
    assert!(
        s.on_profiles(&[profile(P1, "Office", "carol"), home()])
            .is_empty()
    );
    let v = s.view().unwrap();
    assert_eq!(v.title, "Connect to Office");
    assert_eq!(v.body, "Password for carol");
    // Connecting: the sent username is stored.
    let mut s = seen(true);
    s.on_profiles(&[profile(P1, "Work", "carol")]);
    match s.on_state(&connected(P1)).as_slice() {
        [PromptEffect::Store { username, .. }, PromptEffect::Close] => {
            assert_eq!(username.as_str(), "alice");
        }
        other => panic!("{other:?}"),
    }
    let mut s = seen(true);
    assert_eq!(kinds(&s.on_profiles(&[])), ["Close"]);
}

/// T11 (AC8, §8b): no `Debug` shows the password, the name or the username.
#[test]
fn debug_redacted() {
    let mut texts = Vec::new();
    let s = editing(true);
    texts.push(format!("{s:?}"));
    texts.push(format!("{s:#?}"));
    texts.push(format!("{:?}", s.view().unwrap()));
    let mut s = editing(true);
    for e in s.update(PromptMsg::Connect) {
        texts.push(format!("{e:?}"));
    }
    texts.push(format!("{s:#?}"));
    s.on_click_started(ClickId::for_test(7));
    s.on_state(&connecting(P1));
    for e in s.on_state(&connected(P1)) {
        texts.push(format!("{e:#?}"));
    }
    let mut s = PromptState::new();
    for e in s.open(&work(), Cause::NoPassword) {
        texts.push(format!("{e:?}"));
    }
    assert!(texts.iter().any(|t| t.contains("Store")));
    for t in texts {
        for bad in [PW, "Work", "alice"] {
            assert!(!t.contains(bad), "{bad} in {t}");
        }
    }
}

/// T12 (G4): the field is handed over editable only while editing.
#[test]
fn edit_access_follows_phase() {
    assert!(PromptState::new().edit().is_none());
    assert!(matches!(editing(false).edit(), Some(Secret::Edit(_))));
    assert!(matches!(in_flight(false).edit(), Some(Secret::Show(_))));
}

/// T13 (D14): a refused start closes the dialog; nothing is stored later.
#[test]
fn start_refused_closes() {
    let mut s = in_flight(true);
    assert_eq!(kinds(&s.on_start_refused()), ["Close"]);
    assert!(s.on_state(&connected(P1)).is_empty());
    assert!(editing(true).on_start_refused().is_empty());
    // An outcome of another click is ignored; `Sent` keeps the dialog.
    let mut s = in_flight(true);
    assert!(
        s.on_connect_outcome(ClickId::for_test(8), ConnectOutcome::Failed)
            .is_empty()
    );
    assert!(
        s.on_connect_outcome(ClickId::for_test(7), ConnectOutcome::Sent)
            .is_empty()
    );
    assert!(s.connecting());
}

/// Fix round 2 (r1 N1): before `p`'s `Connecting`, every `Idle` / `Exited` (of any Profile) is
/// the start state re-sent; after it, another Profile's `Exited` closes.
#[test]
fn start_state_before_connecting_ignored() {
    let mut states = vec![TunnelState::Idle {}, suspended(P1), suspended(P2)];
    for r in reasons() {
        states.push(exited(P1, r.clone()));
        states.push(exited(P2, r));
    }
    for st in states {
        let mut s = in_flight(true);
        assert!(s.on_state(&st).is_empty(), "{st:?}");
        assert!(s.connecting(), "{st:?}");
        assert!(s.on_state(&connecting(P1)).is_empty());
        let want: &[&str] = match &st {
            TunnelState::Exited {
                profile_id,
                reason: ExitReason::AuthFailed,
                ..
            } if *profile_id == id(P1) => &["Show"],
            _ => &["Close"],
        };
        assert_eq!(kinds(&s.on_state(&st)), want, "after seen: {st:?}");
    }
    // A start state re-sent, then the dialog's own Connected still stores.
    let mut s = in_flight(true);
    s.on_state(&exited(P2, ExitReason::AuthFailed));
    s.on_state(&connecting(P1));
    assert_eq!(kinds(&s.on_state(&connected(P1))), ["Store", "Close"]);
}

/// Fix round 2 (sec N2): after an `AuthFailed` reopen, a late answer of the open's check does
/// not tick an unchecked Remember.
#[test]
fn late_probe_after_reopen_ignored() {
    let mut s = PromptState::new();
    let p = probe_of(&s.open(&work(), Cause::NoPassword));
    type_text(&mut s, PW);
    s.update(PromptMsg::Connect);
    s.on_state(&connecting(P1));
    assert_eq!(
        kinds(&s.on_state(&exited(P1, ExitReason::AuthFailed))),
        ["Show"]
    );
    assert!(!s.view().unwrap().remember);
    s.on_probe(p, Ok(true));
    assert!(!s.view().unwrap().remember, "late answer ignored");
}

/// Fix round 2 (r1 F1): a window that could not be opened closes the dialog in every phase;
/// nothing is stored later.
#[test]
fn window_failed_closes() {
    let mut s = PromptState::new();
    assert!(s.on_window_failed().is_empty());
    let mut s = editing(true);
    assert_eq!(kinds(&s.on_window_failed()), ["Close"]);
    assert!(s.view().is_none() && s.profile().is_none());
    let mut s = seen(true);
    assert_eq!(kinds(&s.on_window_failed()), ["Close"]);
    assert!(s.on_state(&connected(P1)).is_empty());
}

// Task 018 T57, T58.

fn awaiting(i: &str) -> TunnelState {
    TunnelState::AwaitingOtp { profile_id: id(i) }
}

/// T57: `CodeRejected` shows its own failure line; its own `Connecting` that asked a code
/// reopens with it.
#[test]
fn code_rejected_text_and_reopen() {
    let mut s = PromptState::new();
    s.open(&work(), Cause::CodeRejected);
    let v = s.view().unwrap();
    assert!(v.failed);
    assert_eq!(v.failed_text, FAILED_CODE_TEXT);
    assert_eq!(
        FAILED_CODE_TEXT,
        "The password or code was rejected — try again"
    );
    let mut s = seen(false);
    assert!(s.on_state(&awaiting(P1)).is_empty());
    assert!(s.connecting());
    assert!(s.on_state(&connecting(P1)).is_empty());
    assert_eq!(
        kinds(&s.on_state(&exited(P1, ExitReason::AuthFailed))),
        ["Show"]
    );
    let v = s.view().unwrap();
    assert!(v.failed && v.field);
    assert_eq!(v.failed_text, FAILED_CODE_TEXT);
    // Without a code prompt: the 012 text.
    let mut s = seen(false);
    let _ = s.on_state(&exited(P1, ExitReason::AuthFailed));
    assert_eq!(s.view().unwrap().failed_text, FAILED_TEXT);
}

/// T58: `AwaitingOtp` closes an editing prompt, counts as its own `Connecting`, and closes
/// for another Profile.
#[test]
fn awaiting_otp_rows() {
    let mut s = editing(false);
    assert_eq!(kinds(&s.on_state(&awaiting(P1))), ["Close"]);
    let mut s = in_flight(false);
    assert!(s.on_state(&awaiting(P1)).is_empty());
    assert!(s.connecting());
    // Seen: an `Idle` now closes (it is not the start state re-sent).
    assert_eq!(kinds(&s.on_state(&TunnelState::Idle {})), ["Close"]);
    let mut s = in_flight(false);
    assert_eq!(kinds(&s.on_state(&awaiting(P2))), ["Close"]);
}

/// Task 014 post-merge (S1): a `Suspended` (the Mac went to sleep) is never an authentication
/// failure. An open `Editing` dialog stays open with its typed text and Remember; a dialog
/// whose `Connect` is in flight ignores it before its `Connecting` (the start state re-sent) and
/// closes after it (the attempt ended, its password dropped): it never reopens, never stores.
#[test]
fn suspended_never_reopens() {
    for st in [suspended(P1), suspended(P2)] {
        // Editing: unchanged, the typed text and Remember kept.
        let mut s = editing(true);
        assert!(s.on_state(&st).is_empty(), "{st:?}");
        let v = s.view().unwrap();
        assert!(v.remember, "{st:?}");
        assert_eq!(s.profile(), Some(id(P1)));
        assert_eq!(kinds(&s.update(PromptMsg::Connect)), ["Connect"], "{st:?}");
        // Connecting, not seen: unchanged.
        let mut s = in_flight(true);
        assert!(s.on_state(&st).is_empty(), "{st:?}");
        assert!(s.connecting(), "{st:?}");
        // Connecting, seen: closes; a later AuthFailed or Connected of P1 does nothing.
        for after in [exited(P1, ExitReason::AuthFailed), connected(P1)] {
            let mut s = seen(true);
            assert_eq!(kinds(&s.on_state(&st)), ["Close"], "{st:?}");
            assert_eq!(s.profile(), None, "{st:?}");
            assert!(s.on_state(&after).is_empty(), "{st:?} then {after:?}");
        }
    }
}
