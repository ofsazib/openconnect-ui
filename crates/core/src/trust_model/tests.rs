//! Task 013 T12–T20: the trust flow's table.

use super::*;
use crate::ipc::ExitKind;
use crate::profile::{ProfileFields, ProfileInput};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const S: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const P: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";
const P_OTHER: &str = "pin-sha256:b3RoZXItcGluLWZvci10aGUtcmFjZS10MDEzLXRzdCE=";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn fp(s: &str) -> Fingerprint {
    Fingerprint::try_from(s).unwrap()
}

fn profile(i: &str, name: &str, pin: Option<&str>) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "https://vpn.example.com:8443/x".into(),
        protocol: None,
        username: "alice".into(),
        auth_group: None,
        reconnect_timeout_secs: None,
        server_fingerprint: pin.map(Into::into),
        auth: None,
        routing: crate::profile::RoutingInput::default(),
        dns: crate::profile::DnsInput::default(),
        allow_lan: false,
        kill_switch: false,
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn server() -> ServerUrl {
    ServerUrl::try_from("https://vpn.example.com:8443/x").unwrap()
}

fn exited(i: &str, reason: ExitReason, at: u64, was_connected: bool) -> TrustInput {
    TrustInput::State(TunnelState::Exited {
        profile_id: id(i),
        reason,
        at,
        was_connected,
    })
}

fn mismatch(i: &str, pin: &str, at: u64) -> TrustInput {
    exited(i, ExitReason::CertMismatch { pin: fp(pin) }, at, false)
}

fn probe_pin(i: &str, pin: &str) -> TrustInput {
    TrustInput::ProbePin {
        id: id(i),
        server: server(),
        pin: fp(pin),
    }
}

/// The Agent built a `Connect` frame of `i` for the list's server.
fn built(i: &str) -> TrustInput {
    TrustInput::ConnectBuilt {
        id: id(i),
        server: server(),
    }
}

/// A model that noted one `Connect` frame of each listed Profile for its server.
fn noted(list: &[Profile]) -> TrustModel {
    let mut m = TrustModel::new();
    for p in list {
        m.step(
            TrustInput::ConnectBuilt {
                id: p.id(),
                server: p.fields().server_url().clone(),
            },
            list,
        );
    }
    m
}

fn pinned_list() -> Vec<Profile> {
    vec![profile(P1, "Work", Some(S)), profile(P2, "Home", None)]
}

fn pinless_list() -> Vec<Profile> {
    vec![profile(P1, "Work", None), profile(P2, "Home", None)]
}

fn alert(i: &str, name: &str) -> TrustEffect {
    TrustEffect::Alert {
        id: id(i),
        name: name.into(),
    }
}

/// A model brought to each state, with the Profile list it was built from.
fn in_state(which: &str) -> (TrustModel, Vec<Profile>) {
    let mut m = TrustModel::new();
    match which {
        "idle" => (m, pinned_list()),
        "asking" => {
            let l = pinless_list();
            m.step(probe_pin(P1, P), &l);
            (m, l)
        }
        "alerting" => {
            let l = pinned_list();
            m.step(built(P1), &l);
            m.step(mismatch(P1, P, 1), &l);
            (m, l)
        }
        "details" | "details-confirmed" => {
            let l = pinned_list();
            m.step(built(P1), &l);
            m.step(mismatch(P1, P, 1), &l);
            m.step(TrustInput::Alert(MismatchChoice::ShowDetails), &l);
            if which == "details-confirmed" {
                m.step(TrustInput::Msg(TrustMsg::SetConfirmed(true)), &l);
            }
            (m, l)
        }
        "storing" => {
            let l = pinless_list();
            m.step(probe_pin(P1, P), &l);
            m.step(TrustInput::Msg(TrustMsg::Trust), &l);
            (m, l)
        }
        other => panic!("no state {other}"),
    }
}

const STATES: [&str; 6] = [
    "idle",
    "asking",
    "alerting",
    "details",
    "details-confirmed",
    "storing",
];

fn every_input() -> Vec<TrustInput> {
    vec![
        probe_pin(P1, P),
        probe_pin(P2, P),
        probe_pin(P1, PROBE_PIN),
        mismatch(P1, P, 77),
        mismatch(P2, P, 78),
        exited(P1, ExitReason::CertUntrusted { pin: fp(P) }, 79, true),
        exited(P1, ExitReason::AuthFailed, 80, false),
        TrustInput::State(TunnelState::Idle {}),
        TrustInput::Alert(MismatchChoice::Cancel),
        TrustInput::Alert(MismatchChoice::ShowDetails),
        TrustInput::Msg(TrustMsg::Trust),
        TrustInput::Msg(TrustMsg::TrustNewKey),
        TrustInput::Msg(TrustMsg::SetConfirmed(true)),
        TrustInput::Msg(TrustMsg::SetConfirmed(false)),
        TrustInput::Msg(TrustMsg::Cancel),
        TrustInput::Msg(TrustMsg::CloseRequested),
        TrustInput::PinResult(PinResult::Pinned {
            id: id(P1),
            pin: fp(P),
        }),
        TrustInput::PinResult(PinResult::Pinned {
            id: id(P1),
            pin: fp(P_OTHER),
        }),
        TrustInput::PinResult(PinResult::Refused { id: id(P1) }),
        TrustInput::PinResult(PinResult::Refused { id: id(P2) }),
        TrustInput::Quit,
        built(P1),
        built(P2),
        TrustInput::UserDisconnect(id(P1)),
        TrustInput::ProbePin {
            id: id(P1),
            server: ServerUrl::try_from("other.example.com").unwrap(),
            pin: fp(P),
        },
    ]
}

/// T12: the route is the `PinnedProfile` conversion.
#[test]
fn route_by_stored_pin() {
    let pinless = profile(P1, "Work", None);
    assert_eq!(route(pinless.clone()), Route::Probe(pinless));
    let pinned = profile(P1, "Work", Some(S));
    match route(pinned.clone()) {
        Route::Connect(p) => {
            assert_eq!(p.pin().as_str(), S);
            assert_eq!(p.into_profile(), pinned);
        }
        Route::Probe(_) => panic!("a pinned Profile is probed"),
    }
}

/// T13: the probe's pin opens the first-use view with the name, host and exact pin; the never-
/// matching pin gives the notice; a Profile with a pin now, or gone, opens nothing.
#[test]
fn probe_pin_opens_first_use_view() {
    let (mut m, l) = (TrustModel::new(), pinless_list());
    assert_eq!(m.step(probe_pin(P1, P), &l), vec![]);
    let v = m.view().unwrap();
    assert_eq!(
        v,
        TrustView::FirstUse {
            text: "Work · vpn.example.com:8443".into(),
            pin: P.into(),
        }
    );
    assert_eq!(v.title(), "Trust this server?");
    assert_eq!(v.trust_button(), ("Trust and Connect", true));
    assert_eq!(v.trust_msg(), TrustMsg::Trust);
    assert_eq!(CANCEL_BUTTON, "Cancel");
    assert!(m.busy());

    let mut m = TrustModel::new();
    assert_eq!(
        m.step(probe_pin(P1, PROBE_PIN), &l),
        vec![TrustEffect::Notice(Notice::FingerprintUnavailable)]
    );
    assert_eq!(m.view(), None);
    assert!(!m.busy());
    for (who, list) in [(P1, pinned_list()), (UNKNOWN, pinless_list())] {
        let mut m = TrustModel::new();
        assert_eq!(m.step(probe_pin(who, P), &list), vec![]);
        assert_eq!(m.state(), &TrustState::Idle, "{who}");
    }
}

/// T14: the first-use answers.
#[test]
fn asking_answers() {
    let (mut m, l) = in_state("asking");
    assert_eq!(
        m.step(TrustInput::Msg(TrustMsg::Trust), &l),
        vec![TrustEffect::StorePin {
            id: id(P1),
            server: server(),
            expected: None,
            pin: fp(P),
        }]
    );
    assert_eq!(
        m.state(),
        &TrustState::Storing {
            id: id(P1),
            pin: fp(P)
        }
    );
    assert_eq!(m.view(), None);
    for msg in [TrustMsg::Cancel, TrustMsg::CloseRequested] {
        let (mut m, l) = in_state("asking");
        assert_eq!(m.step(TrustInput::Msg(msg), &l), vec![]);
        assert_eq!(m.state(), &TrustState::Idle);
    }
}

/// T15 (Guard 2): over every (state × input) pair, `StorePin` comes only from `Asking` +
/// `Trust` and confirmed `Details` + `TrustNewKey`; `Alert` answers act only in `Alerting`.
#[test]
fn store_pin_only_from_two_rows() {
    for state in STATES {
        for (i, input) in every_input().into_iter().enumerate() {
            let (mut m, l) = in_state(state);
            let before = m.state().clone();
            let effects = m.step(input.clone(), &l);
            let stores = effects
                .iter()
                .filter(|e| matches!(e, TrustEffect::StorePin { .. }))
                .count();
            let allowed = matches!(
                (state, &input),
                ("asking", TrustInput::Msg(TrustMsg::Trust))
                    | ("details-confirmed", TrustInput::Msg(TrustMsg::TrustNewKey))
            );
            assert_eq!(stores, usize::from(allowed), "{state} × {i}: {input:?}");
            if matches!(input, TrustInput::Alert(_)) && state != "alerting" {
                assert_eq!(m.state(), &before, "{state} × alert answer");
                assert_eq!(effects, vec![]);
            }
            // `Connect` only from `Storing` on its own result.
            let connects = effects
                .iter()
                .filter(|e| matches!(e, TrustEffect::Connect(_)))
                .count();
            let connect_ok = state == "storing"
                && input
                    == TrustInput::PinResult(PinResult::Pinned {
                        id: id(P1),
                        pin: fp(P),
                    });
            assert_eq!(connects, usize::from(connect_ok), "{state} × {i}");
        }
    }
}

/// T16: the exit-reason table by stored-pin state, the `(p, at)` dedupe and the one-flow rule.
#[test]
fn exit_reason_table() {
    let pinned = pinned_list();
    let pinless = pinless_list();
    for was_connected in [false, true] {
        for reason in [
            ExitReason::CertMismatch { pin: fp(P) },
            ExitReason::CertUntrusted { pin: fp(P) },
        ] {
            // Stored S ≠ P → the alert.
            let mut m = noted(&pinned);
            assert_eq!(
                m.step(exited(P1, reason.clone(), 5, was_connected), &pinned),
                vec![alert(P1, "Work")]
            );
            assert!(matches!(m.state(), TrustState::Alerting { .. }));
            assert!(m.busy());
            assert_eq!(m.view(), None);
            // No stored pin → the first-use dialog with P.
            let mut m = noted(&pinless);
            assert_eq!(
                m.step(exited(P1, reason.clone(), 5, was_connected), &pinless),
                vec![]
            );
            assert_eq!(
                m.view(),
                Some(TrustView::FirstUse {
                    text: "Work · vpn.example.com:8443".into(),
                    pin: P.into()
                })
            );
        }
    }
    // P = S, P = PROBE_PIN, unknown Profile, other reasons: nothing.
    for (input, list) in [
        (mismatch(P1, S, 5), pinned.clone()),
        (mismatch(P1, PROBE_PIN, 5), pinned.clone()),
        (mismatch(P1, PROBE_PIN, 5), pinless.clone()),
        (mismatch(UNKNOWN, P, 5), pinned.clone()),
        (exited(P1, ExitReason::AuthFailed, 5, true), pinned.clone()),
        (
            exited(
                P1,
                ExitReason::Exited {
                    code_or_signal: ExitKind::Code(1),
                },
                5,
                true,
            ),
            pinned.clone(),
        ),
        (TrustInput::State(TunnelState::Idle {}), pinned.clone()),
    ] {
        let mut m = noted(&list);
        assert_eq!(m.step(input.clone(), &list), vec![], "{input:?}");
        assert_eq!(m.state(), &TrustState::Idle, "{input:?}");
    }
    // The same (p, at) twice → one alert.
    let mut m = noted(&pinned);
    assert_eq!(m.step(mismatch(P1, P, 9), &pinned), vec![alert(P1, "Work")]);
    m.step(TrustInput::Alert(MismatchChoice::Cancel), &pinned);
    assert_eq!(m.step(mismatch(P1, P, 9), &pinned), vec![]);
    assert_eq!(m.state(), &TrustState::Idle);
    // A new exit time (of a new `Connect`) alerts again.
    m.step(built(P1), &pinned);
    assert_eq!(
        m.step(mismatch(P1, P, 10), &pinned),
        vec![alert(P1, "Work")]
    );
    // While a flow is open (incl. Alerting), a second request is dropped.
    let both_pinned = vec![profile(P1, "Work", Some(S)), profile(P2, "Home", Some(S))];
    for state in ["alerting", "asking", "details", "storing"] {
        let (mut m, _) = in_state(state);
        let before = m.state().clone();
        m.step(built(P2), &both_pinned);
        assert_eq!(m.step(mismatch(P2, P, 99), &both_pinned), vec![], "{state}");
        assert_eq!(m.step(probe_pin(P2, P), &pinless_list()), vec![], "{state}");
        assert_eq!(m.state(), &before, "{state}");
    }
}

/// T17: the alert's answers act only from `Alerting`.
#[test]
fn alert_answers() {
    let (mut m, l) = in_state("alerting");
    assert_eq!(
        m.step(TrustInput::Alert(MismatchChoice::Cancel), &l),
        vec![]
    );
    assert_eq!(m.state(), &TrustState::Idle);
    let (mut m, l) = in_state("alerting");
    assert_eq!(
        m.step(TrustInput::Alert(MismatchChoice::ShowDetails), &l),
        vec![]
    );
    let v = m.view().unwrap();
    assert_eq!(
        v,
        TrustView::Replace {
            text: "Work · vpn.example.com:8443".into(),
            stored: S.into(),
            presented: P.into(),
            confirm_label: "Replace the pinned key for Work".into(),
            confirmed: false,
        }
    );
    assert_eq!(v.title(), "Server identity changed");
    assert_eq!(v.trust_button(), ("Trust New Key", false));
    let mut idle = TrustModel::new();
    assert_eq!(
        idle.step(
            TrustInput::Alert(MismatchChoice::ShowDetails),
            &pinned_list()
        ),
        vec![]
    );
    assert_eq!(idle.state(), &TrustState::Idle);
}

/// T18: `Trust New Key` needs the checkbox.
#[test]
fn details_need_the_checkbox() {
    let (mut m, l) = in_state("details");
    assert_eq!(m.step(TrustInput::Msg(TrustMsg::TrustNewKey), &l), vec![]);
    assert!(matches!(m.state(), TrustState::Details { .. }));
    assert_eq!(m.step(TrustInput::Msg(TrustMsg::Trust), &l), vec![]);
    m.step(TrustInput::Msg(TrustMsg::SetConfirmed(true)), &l);
    assert_eq!(m.view().unwrap().trust_button(), ("Trust New Key", true));
    m.step(TrustInput::Msg(TrustMsg::SetConfirmed(false)), &l);
    assert_eq!(m.view().unwrap().trust_button(), ("Trust New Key", false));
    assert_eq!(m.step(TrustInput::Msg(TrustMsg::TrustNewKey), &l), vec![]);
    m.step(TrustInput::Msg(TrustMsg::SetConfirmed(true)), &l);
    assert_eq!(
        m.step(TrustInput::Msg(TrustMsg::TrustNewKey), &l),
        vec![TrustEffect::StorePin {
            id: id(P1),
            server: server(),
            expected: Some(fp(S)),
            pin: fp(P),
        }]
    );
    let (mut m, l) = in_state("details-confirmed");
    assert_eq!(m.step(TrustInput::Msg(TrustMsg::Cancel), &l), vec![]);
    assert_eq!(m.state(), &TrustState::Idle);
}

/// T19: the `Pin` job's result.
#[test]
fn pin_result() {
    let (mut m, l) = in_state("storing");
    assert_eq!(
        m.step(
            TrustInput::PinResult(PinResult::Pinned {
                id: id(P1),
                pin: fp(P)
            }),
            &l
        ),
        vec![TrustEffect::Connect(id(P1))]
    );
    assert_eq!(m.state(), &TrustState::Idle);
    let (mut m, l) = in_state("storing");
    assert_eq!(
        m.step(TrustInput::PinResult(PinResult::Refused { id: id(P1) }), &l),
        vec![TrustEffect::Notice(Notice::PinNotSaved)]
    );
    assert_eq!(m.state(), &TrustState::Idle);
    for other in [
        PinResult::Pinned {
            id: id(P2),
            pin: fp(P),
        },
        PinResult::Pinned {
            id: id(P1),
            pin: fp(P_OTHER),
        },
        PinResult::Refused { id: id(P2) },
    ] {
        let (mut m, l) = in_state("storing");
        assert_eq!(
            m.step(TrustInput::PinResult(other.clone()), &l),
            vec![],
            "{other:?}"
        );
        assert!(matches!(m.state(), TrustState::Storing { .. }));
    }
}

/// T20: `Quit` ends every flow with no effect.
#[test]
fn quit_drops_the_flow() {
    for state in STATES {
        let (mut m, l) = in_state(state);
        assert_eq!(m.step(TrustInput::Quit, &l), vec![], "{state}");
        assert_eq!(m.state(), &TrustState::Idle, "{state}");
        assert!(!m.busy());
        assert_eq!(m.view(), None);
    }
}

const A: &str = "https://vpn.example.com:8443/x";
const B: &str = "https://other.example.com";

fn url(s: &str) -> ServerUrl {
    ServerUrl::try_from(s).unwrap()
}

fn at_server(i: &str, server_url: &str, pin: Option<&str>) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: server_url.into(),
        username: "alice".into(),
        server_fingerprint: pin.map(Into::into),
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn built_for(i: &str, server_url: &str) -> TrustInput {
    TrustInput::ConnectBuilt {
        id: id(i),
        server: url(server_url),
    }
}

/// A row's inputs, each with the Profile list it sees.
type Steps = Vec<(TrustInput, Vec<Profile>)>;

/// What a row ends in (closed list for the table).
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// The first-use view for this host; `Trust` stores for this server.
    Ask(&'static str, &'static str),
    /// The alert, then (Show Details, ticked, Trust New Key) a store for this server.
    Alert(&'static str),
    /// Idle with these effects (no view, nothing stored).
    Nothing(Vec<TrustEffect>),
}

/// Runs `steps` (each with the list it sees) on a new model, then checks `end`; a store is
/// checked by driving the view to its `StorePin`.
fn run_row(name: &str, steps: Steps, end: &End) {
    let mut m = TrustModel::new();
    let mut fx_seen = Vec::new();
    let mut seen = Vec::new();
    for (input, l) in steps {
        fx_seen = m.step(input, &l);
        seen = l;
    }
    let list = seen;
    match end {
        End::Ask(text, server) => {
            assert_eq!(fx_seen, vec![], "{name}");
            match m.view() {
                Some(TrustView::FirstUse { text: t, .. }) => assert_eq!(t, *text, "{name}"),
                other => panic!("{name}: {other:?}"),
            }
            let fx = m.step(TrustInput::Msg(TrustMsg::Trust), &list);
            assert!(
                matches!(&fx[..], [TrustEffect::StorePin { server: s, .. }] if *s == url(server)),
                "{name}: {fx:?}"
            );
        }
        End::Alert(server) => {
            assert!(
                matches!(&fx_seen[..], [TrustEffect::Alert { .. }]),
                "{name}: {fx_seen:?}"
            );
            m.step(TrustInput::Alert(MismatchChoice::ShowDetails), &list);
            m.step(TrustInput::Msg(TrustMsg::SetConfirmed(true)), &list);
            let fx = m.step(TrustInput::Msg(TrustMsg::TrustNewKey), &list);
            assert!(
                matches!(&fx[..], [TrustEffect::StorePin { server: s, .. }] if *s == url(server)),
                "{name}: {fx:?}"
            );
        }
        End::Nothing(effects) => {
            assert_eq!(&fx_seen, effects, "{name}");
            assert_eq!(m.state(), &TrustState::Idle, "{name}");
            assert_eq!(m.view(), None, "{name}");
            for msg in [TrustMsg::Trust, TrustMsg::TrustNewKey] {
                assert_eq!(m.step(TrustInput::Msg(msg), &list), vec![], "{name}");
            }
        }
    }
}

/// T13b (round 2, F1, Guard 2): a pin is paired only with the server that presented it. Each row
/// is one shape of the class "a trust decision bound to the Profile id instead of the server":
/// the probe path (the server edited before the pin arrives, edited back, the Profile gone or
/// pinned meanwhile) and the `Exited` path (edited while connected, no `Connect` this run, two
/// servers, the user's Disconnect, a non-certificate exit in between, a repeated frame, a frame
/// of an unlisted Profile, a re-sent `Exited`).
#[test]
#[allow(clippy::too_many_lines, reason = "one table of rows")]
fn pin_is_paired_with_its_presenter() {
    let pinless_a = vec![at_server(P1, A, None)];
    let pinless_b = vec![at_server(P1, B, None)];
    let pinned_a = vec![at_server(P1, A, Some(S))];
    let pinned_b = vec![at_server(P1, B, Some(S))];
    let probe_a = || TrustInput::ProbePin {
        id: id(P1),
        server: url(A),
        pin: fp(P),
    };
    let cert = |at| mismatch(P1, P, at);
    let untrusted = |at| exited(P1, ExitReason::CertUntrusted { pin: fp(P) }, at, true);
    let rows: Vec<(&str, Steps, End)> = vec![
        (
            "probe: server unchanged",
            vec![(probe_a(), pinless_a.clone())],
            End::Ask("Work · vpn.example.com:8443", A),
        ),
        (
            "probe: server edited before the pin arrived",
            vec![(probe_a(), pinless_b.clone())],
            End::Nothing(vec![TrustEffect::Notice(Notice::PinNotSaved)]),
        ),
        (
            "probe: server edited, then back",
            vec![(probe_a(), pinless_a.clone())],
            End::Ask("Work · vpn.example.com:8443", A),
        ),
        (
            "probe: Profile deleted meanwhile",
            vec![(probe_a(), vec![])],
            End::Nothing(vec![]),
        ),
        (
            "probe: pinned meanwhile (another server)",
            vec![(probe_a(), pinned_b.clone())],
            End::Nothing(vec![]),
        ),
        (
            "exit: mismatch, frame for the current server",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (cert(1), pinned_a.clone()),
            ],
            End::Alert(A),
        ),
        (
            "exit: mismatch, server edited while connected",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (cert(1), pinned_b.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: untrusted, pinless, server edited while connected",
            vec![
                (built_for(P1, A), pinless_a.clone()),
                (untrusted(1), pinless_b.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: untrusted, pinless, frame for the current server",
            vec![
                (built_for(P1, A), pinless_a.clone()),
                (untrusted(1), pinless_a.clone()),
            ],
            End::Ask("Work · vpn.example.com:8443", A),
        ),
        (
            "exit: no Connect this run (an Agent restart)",
            vec![(cert(1), pinned_a.clone())],
            End::Nothing(vec![]),
        ),
        (
            "exit: frames for two servers",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (built_for(P1, B), pinned_a.clone()),
                (cert(1), pinned_a.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: three servers stay ambiguous",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (built_for(P1, B), pinned_a.clone()),
                (built_for(P1, "https://third.example.com"), pinned_a.clone()),
                (cert(1), pinned_a.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: the same server twice is one presenter",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (built_for(P1, A), pinned_a.clone()),
                (cert(1), pinned_a.clone()),
            ],
            End::Alert(A),
        ),
        (
            "exit: after the user's Disconnect",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (TrustInput::UserDisconnect(id(P1)), pinned_a.clone()),
                (cert(1), pinned_a.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: a non-certificate exit took the frame",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (
                    exited(P1, ExitReason::AuthFailed, 1, true),
                    pinned_a.clone(),
                ),
                (cert(2), pinned_a.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: a frame of a Profile not listed",
            vec![(built_for(P1, A), vec![]), (cert(1), pinned_a.clone())],
            End::Nothing(vec![]),
        ),
        (
            "exit: suspended for sleep, server edited, the wake's frame (task 014)",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (
                    TrustInput::State(TunnelState::Suspended {
                        profile_id: id(P1),
                        at: 1,
                    }),
                    pinned_a.clone(),
                ),
                (built_for(P1, B), pinned_b.clone()),
                (cert(2), pinned_b.clone()),
            ],
            End::Alert(B),
        ),
        (
            "exit: suspended for sleep, no frame since (task 014)",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (
                    TrustInput::State(TunnelState::Suspended {
                        profile_id: id(P1),
                        at: 1,
                    }),
                    pinned_a.clone(),
                ),
                (cert(2), pinned_a.clone()),
            ],
            End::Nothing(vec![]),
        ),
        (
            "exit: a Disconnect of another Profile keeps the frame",
            vec![
                (built_for(P1, A), pinned_a.clone()),
                (TrustInput::UserDisconnect(id(P2)), pinned_a.clone()),
                (cert(1), pinned_a.clone()),
            ],
            End::Alert(A),
        ),
    ];
    for (name, steps, end) in rows {
        run_row(name, steps, &end);
    }
}

/// T13b (round 2, F1): a re-sent `Exited` (same `(p, at)`) takes no frame, so the next `Exited`
/// of a new `Connect` still has its presenter; `ConnectBuilt` and `UserDisconnect` change no
/// flow state in any state.
#[test]
fn resent_exit_keeps_the_next_frame() {
    let l = vec![at_server(P1, A, Some(S))];
    let mut m = TrustModel::new();
    m.step(built_for(P1, A), &l);
    assert!(matches!(
        &m.step(mismatch(P1, P, 5), &l)[..],
        [TrustEffect::Alert { .. }]
    ));
    m.step(TrustInput::Alert(MismatchChoice::Cancel), &l);
    m.step(built_for(P1, A), &l);
    assert_eq!(m.step(mismatch(P1, P, 5), &l), vec![]);
    assert!(matches!(
        &m.step(mismatch(P1, P, 6), &l)[..],
        [TrustEffect::Alert { .. }]
    ));
    for state in STATES {
        let (mut m, l) = in_state(state);
        let before = m.state().clone();
        for input in [built(P1), built(P2), TrustInput::UserDisconnect(id(P1))] {
            assert_eq!(m.step(input, &l), vec![], "{state}");
            assert_eq!(m.state(), &before, "{state}");
        }
    }
}
