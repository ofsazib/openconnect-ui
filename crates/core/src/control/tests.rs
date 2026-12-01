#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::Path;

use proptest::prelude::*;

use super::install::ln_command;
use super::session::{ControlSession, Phase, SessionStep};
use super::watch::{WatchInput, WatchLink, WatchStep, connect_step, disconnect_step};
use super::*;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn pid(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn name(s: &str) -> ControlName {
    ControlName::try_from(s).unwrap()
}

/// Requests: each known shape decodes; `type` is the first key.
#[test]
fn requests_decode_and_encode_type_first() {
    let table: [(&str, ControlRequest); 5] = [
        (
            r#"{"type":"Hello","version":1}"#,
            ControlRequest::Hello { version: 1 },
        ),
        (r#"{"type":"List"}"#, ControlRequest::List {}),
        (
            r#"{"type":"Connect","profile":{"Name":"My VPN"}}"#,
            ControlRequest::Connect {
                profile: Target::Name(name("My VPN")),
            },
        ),
        (
            r#"{"type":"Connect","profile":"Default"}"#,
            ControlRequest::Connect {
                profile: Target::Default,
            },
        ),
        (r#"{"type":"Disconnect"}"#, ControlRequest::Disconnect {}),
    ];
    for (text, want) in table {
        assert_eq!(decode_request(text.as_bytes()), Ok(want.clone()), "{text}");
        assert!(
            serde_json::to_string(&want)
                .unwrap()
                .starts_with(r#"{"type":"#)
        );
    }
}

/// T-S12, T-S13, T-S11, T-S15 at the decoder: each refused shape and its error.
#[test]
fn hostile_request_bodies_are_refused() {
    let long = "a".repeat(10_240);
    let table: Vec<(String, ControlError)> = vec![
        (r#"{"type":"Frob"}"#.into(), ControlError::UnknownMessage),
        (
            r#"{"type":"Frob","x":1}"#.into(),
            ControlError::UnknownMessage,
        ),
        (r#"{"type":"List","x":1}"#.into(), ControlError::Malformed),
        (
            r#"{"type":"Hello","version":1,"x":1}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":"Default","y":1}"#.into(),
            ControlError::Malformed,
        ),
        (r#"{"type":"Hello"}"#.into(), ControlError::Malformed),
        (
            r#"{"type":"Hello","version":-1}"#.into(),
            ControlError::Malformed,
        ),
        (r#"{"type":"Connect"}"#.into(), ControlError::Malformed),
        (
            r#"{"type":"Connect","profile":{"Name":""}}"#.into(),
            ControlError::Malformed,
        ),
        (
            format!(r#"{{"type":"Connect","profile":{{"Name":"{long}"}}}}"#),
            ControlError::Malformed,
        ),
        (
            format!(
                r#"{{"type":"Connect","profile":{{"Name":"{}"}}}}"#,
                "a".repeat(65)
            ),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":{"Name":"a\u0000b"}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":{"Name":"a\u001b[31m"}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":{"Name":"a\nb"}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":{"Name":"\u007f"}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":"Other"}"#.into(),
            ControlError::Malformed,
        ),
        // Review r1 F2 (036's `Target`): only `"Default"` and `{"Name": …}` decode.
        (
            r#"{"type":"Connect","profile":{"Default":null}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":{"Default":{}}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":{"Name":"Work","Default":null}}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"Connect","profile":"Name"}"#.into(),
            ControlError::Malformed,
        ),
        (
            r#"{"type":"List","type":"List"}"#.into(),
            ControlError::Malformed,
        ),
        (r#"{"version":1}"#.into(), ControlError::Malformed),
        (r#"{"type":1}"#.into(), ControlError::Malformed),
        (r"[]".into(), ControlError::Malformed),
        (r"{not json".into(), ControlError::Malformed),
        (String::new(), ControlError::Malformed),
    ];
    for (text, want) in table {
        assert_eq!(decode_request(text.as_bytes()), Err(want), "{text}");
    }
    assert_eq!(decode_request(&[0xff, 0xfe]), Err(ControlError::Malformed));
}

/// The 64-char name boundary: 64 passes, 65 is refused (T-S15).
#[test]
fn name_length_boundary() {
    let ok = format!(
        r#"{{"type":"Connect","profile":{{"Name":"{}"}}}}"#,
        "é".repeat(64)
    );
    assert!(decode_request(ok.as_bytes()).is_ok());
}

/// G2-b: a reply whose text fields break their rule, or with an extra field, is refused.
#[test]
fn hostile_replies_are_refused() {
    let table = [
        r#"{"type":"Profiles","profiles":[{"id":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1","name":"a\u001b]0;x\u0007","host":"h","default":false}],"helper":"Up"}"#,
        r#"{"type":"Profiles","profiles":[{"id":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1","name":"a","host":"h\n","default":false}],"helper":"Up"}"#,
        r#"{"type":"Profiles","profiles":[{"id":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1","name":"a","host":"h","default":false,"x":1}],"helper":"Up"}"#,
        r#"{"type":"Failed","reason":"a\u001b[2Jb"}"#,
        r#"{"type":"Failed","reason":""}"#,
        r#"{"type":"HelperDown","x":1}"#,
        r#"{"type":"Frob"}"#,
        r"{",
    ];
    for text in table {
        assert_eq!(
            decode_reply(text.as_bytes()),
            Err(ControlError::Malformed),
            "{text}"
        );
    }
}

/// T-RT1: `ReasonText` holds 256 chars and refuses 257; `lossy` cuts and replaces.
#[test]
fn reason_text_bounds() {
    assert!(ReasonText::try_from("é".repeat(256)).is_ok());
    assert_eq!(ReasonText::try_from("é".repeat(257)), Err(TextError));
    assert_eq!(
        ReasonText::lossy(&"x".repeat(300)).as_str().chars().count(),
        256
    );
    assert_eq!(ReasonText::lossy("a\nb\u{1b}").as_str(), "a b ");
    assert_eq!(ReasonText::lossy("").as_str(), "failed");
    assert!(HostText::try_from("h".repeat(255)).is_ok());
    assert_eq!(HostText::try_from("h".repeat(256)), Err(TextError));
}

/// `ControlName`'s `Debug` prints no name.
#[test]
fn control_name_debug_is_redacted() {
    assert_eq!(
        format!("{:?}", name("Secret Name")),
        "ControlName(<redacted>)"
    );
}

/// T-SS1: the session's closed table.
#[test]
fn session_order_table() {
    let hello = br#"{"type":"Hello","version":1}"#;
    let list = br#"{"type":"List"}"#;
    let mut s = ControlSession::new();
    assert_eq!(
        s.on_frame(hello),
        SessionStep::Reply(ControlReply::Hello { version: 1 })
    );
    assert_eq!(s.on_frame(list), SessionStep::Command(ControlCommand::List));
    assert_eq!(s.phase(), Phase::Done);
    assert_eq!(
        s.on_frame(list),
        SessionStep::Refuse(ControlError::UnexpectedMessage)
    );
    assert_eq!(s.phase(), Phase::Closed);

    let mut s = ControlSession::new();
    assert_eq!(
        s.on_frame(list),
        SessionStep::Refuse(ControlError::HelloRequired)
    );
    let mut s = ControlSession::new();
    assert_eq!(
        s.on_frame(br#"{"type":"Hello","version":2}"#),
        SessionStep::Refuse(ControlError::UnsupportedVersion)
    );
    let mut s = ControlSession::new();
    let _ = s.on_frame(hello);
    assert_eq!(
        s.on_frame(hello),
        SessionStep::Refuse(ControlError::UnexpectedMessage)
    );
    let mut s = ControlSession::new();
    let _ = s.on_frame(hello);
    assert_eq!(
        s.on_frame(br#"{"type":"Connect","profile":"Default"}"#),
        SessionStep::Command(ControlCommand::Connect(Target::Default))
    );
    let mut s = ControlSession::new();
    let _ = s.on_frame(hello);
    assert_eq!(
        s.on_frame(br#"{"type":"Disconnect"}"#),
        SessionStep::Command(ControlCommand::Disconnect)
    );
    let mut s = ControlSession::new();
    assert_eq!(
        s.on_frame(br#"{"type":"Frob"}"#),
        SessionStep::Refuse(ControlError::UnknownMessage)
    );
    assert_eq!(
        s.on_frame(hello),
        SessionStep::Refuse(ControlError::UnexpectedMessage)
    );
}

/// Task 037 AC6 / G2: `Activate` decodes only as `{"type":"Activate","what":"Menu"|"Settings"}`;
/// every other shape is `Malformed`, and `Activated` sent as a request is `UnknownMessage`.
#[test]
fn activate_shapes() {
    for (body, what) in [
        (r#"{"type":"Activate","what":"Menu"}"#, ActivateTarget::Menu),
        (
            r#"{"type":"Activate","what":"Settings"}"#,
            ActivateTarget::Settings,
        ),
    ] {
        let decoded = decode_request(body.as_bytes()).unwrap();
        assert_eq!(decoded, ControlRequest::Activate { what }, "{body}");
        assert_eq!(serde_json::to_string(&decoded).unwrap(), body);
    }
    for bad in [
        r#"{"type":"Activate","what":"menu"}"#,
        r#"{"type":"Activate","what":"QuitXyz"}"#,
        r#"{"type":"Activate","what":1}"#,
        r#"{"type":"Activate","what":null}"#,
        r#"{"type":"Activate"}"#,
        r#"{"type":"Activate","what":"Menu","zz_test_field":1}"#,
        r#"{"type":"Activate","what":"Menu","what":"Settings"}"#,
        // Review r1 F2 / security F1: serde's map forms of a unit variant.
        r#"{"type":"Activate","what":{"Menu":null}}"#,
        r#"{"type":"Activate","what":{"Settings":null}}"#,
        r#"{"type":"Activate","what":{"Menu":{}}}"#,
        r#"{"type":"Activate","what":{"Settings":{}}}"#,
        r#"{"type":"Activate","what":{"Menu":[]}}"#,
        r#"{"type":"Activate","what":{"Menu":0}}"#,
        r#"{"type":"Activate","what":{"Menu":null,"Settings":null}}"#,
        r#"{"type":"Activate","what":{}}"#,
        r#"{"type":"Activate","what":["Menu"]}"#,
        r#"{"type":"Activate","what":"Menu "}"#,
        r#"{"type":"Activate","what":"Menu "}"#,
    ] {
        assert_eq!(
            decode_request(bad.as_bytes()),
            Err(ControlError::Malformed),
            "{bad}"
        );
    }
    assert_eq!(
        decode_request(br#"{"type":"Activated"}"#),
        Err(ControlError::UnknownMessage)
    );
    let reply = ControlReply::Activated {};
    assert!(reply.is_final());
    assert_eq!(reply.kind(), "activated");
    let text = serde_json::to_string(&reply).unwrap();
    assert_eq!(text, r#"{"type":"Activated"}"#);
    assert_eq!(decode_reply(text.as_bytes()).unwrap(), reply);
    assert_eq!(
        decode_reply(br#"{"type":"Activated","zz_test_field":1}"#),
        Err(ControlError::Malformed)
    );
    assert_eq!(ActivateTarget::Menu.kind(), "menu");
    assert_eq!(ActivateTarget::Settings.kind(), "settings");
}

/// Review r1 F2, G2 default branch with a type made here: `canonical` keeps a body only when
/// the type writes it back as the same JSON. A one-key map of a unit variant, a left-out
/// `Option` field and an integer where serde reads a string all decode with serde's derive and
/// are refused; key order and escapes do not matter.
#[test]
fn canonical_refuses_every_other_encoding() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Made {
        Alpha,
        Beta(u8),
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Holder {
        made: Made,
        note: Option<u8>,
    }
    fn run(text: &str) -> Result<Holder, ControlError> {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        canonical::<Holder>(text.as_bytes(), &value)
    }
    for (text, made) in [
        (r#"{"made":"Alpha","note":null}"#, Made::Alpha),
        (r#"{"note":null,"made":"Alpha"}"#, Made::Alpha),
        (r#"{"made":"\u0041lpha","note":null}"#, Made::Alpha),
        (r#"{"made":{"Beta":7},"note":null}"#, Made::Beta(7)),
    ] {
        assert_eq!(run(text), Ok(Holder { made, note: None }), "{text}");
    }
    for text in [
        r#"{"made":{"Alpha":null},"note":null}"#,
        r#"{"made":{"Alpha":{}},"note":null}"#,
        r#"{"made":"Alpha"}"#,
        r#"{"made":"Beta","note":null}"#,
        r#"{"made":{"Beta":7},"note":null,"x":1}"#,
    ] {
        // The derive alone reads the first two as `Alpha` and the third with `note: None`.
        assert_eq!(run(text), Err(ControlError::Malformed), "{text}");
    }
    assert!(serde_json::from_str::<Holder>(r#"{"made":{"Alpha":null},"note":null}"#).is_ok());
    assert!(serde_json::from_str::<Holder>(r#"{"made":"Alpha"}"#).is_ok());
}

/// Task 037 AC6: the session rows of `Activate`.
#[test]
fn session_activate_rows() {
    let hello = br#"{"type":"Hello","version":1}"#;
    let activate = br#"{"type":"Activate","what":"Menu"}"#;
    let mut s = ControlSession::new();
    assert_eq!(
        s.on_frame(activate),
        SessionStep::Refuse(ControlError::HelloRequired)
    );
    assert_eq!(s.phase(), Phase::Closed);
    let mut s = ControlSession::new();
    let _ = s.on_frame(hello);
    assert_eq!(
        s.on_frame(activate),
        SessionStep::Command(ControlCommand::Activate(ActivateTarget::Menu))
    );
    assert_eq!(s.phase(), Phase::Done);
    assert_eq!(
        s.on_frame(br#"{"type":"Activate","what":"Settings"}"#),
        SessionStep::Refuse(ControlError::UnexpectedMessage)
    );
}

fn input(link: WatchLink) -> WatchInput {
    WatchInput {
        link,
        quitting: false,
        busy: false,
        reconnect_active: false,
        status: "Error: authentication failed".to_owned(),
    }
}

fn connected(p: &str, n: Option<&str>) -> WatchLink {
    WatchLink::Connected {
        profile_id: pid(p),
        name: n.map(|n| crate::profile::ProfileName::try_from(n).unwrap()),
        ip: "10.0.0.2".parse().unwrap(),
    }
}

fn failed(text: &str) -> WatchStep {
    WatchStep::Done(ControlReply::Failed {
        reason: ReasonText::lossy(text),
    })
}

/// T-W1: one row per line of the connect and disconnect watch tables.
#[test]
fn watch_tables() {
    let p = pid(P1);
    let n = name("Work");
    assert_eq!(
        connect_step(&input(WatchLink::Down), p, &n),
        WatchStep::Done(ControlReply::HelperDown {})
    );
    assert_eq!(
        connect_step(&input(connected(P1, Some("Work"))), p, &n),
        WatchStep::Done(ControlReply::Connected {
            profile_id: p,
            name: n.clone(),
            ip: "10.0.0.2".parse().unwrap(),
            already: false,
        })
    );
    assert_eq!(
        connect_step(&input(connected(P2, Some("Home"))), p, &n),
        failed("connected to Home")
    );
    assert_eq!(
        connect_step(&input(connected(P2, None)), p, &n),
        failed("connected to another Profile")
    );
    let mut quitting = input(WatchLink::Active);
    quitting.quitting = true;
    assert_eq!(
        connect_step(&quitting, p, &n),
        failed("the Agent is quitting")
    );
    assert_eq!(
        connect_step(&input(WatchLink::Ended), p, &n),
        failed("Error: authentication failed")
    );
    let mut plain = input(WatchLink::Ended);
    plain.status = "Disconnected".to_owned();
    assert_eq!(connect_step(&plain, p, &n), failed("cancelled"));
    for pending in [
        input(WatchLink::Active),
        input(WatchLink::Starting),
        WatchInput {
            busy: true,
            ..input(WatchLink::Ended)
        },
        WatchInput {
            reconnect_active: true,
            ..input(WatchLink::Ended)
        },
    ] {
        assert_eq!(
            connect_step(&pending, p, &n),
            WatchStep::Pending,
            "{pending:?}"
        );
        assert_eq!(
            disconnect_step(&pending, StopKind::Disconnect),
            WatchStep::Pending,
            "{pending:?}"
        );
    }
    assert_eq!(
        disconnect_step(&input(WatchLink::Down), StopKind::Disconnect),
        WatchStep::Done(ControlReply::HelperDown {})
    );
    assert_eq!(
        disconnect_step(&input(WatchLink::Ended), StopKind::ConnectCancelled),
        WatchStep::Done(ControlReply::Disconnected {
            what: StopKind::ConnectCancelled
        })
    );
    assert_eq!(
        disconnect_step(&input(connected(P1, None)), StopKind::Disconnect),
        WatchStep::Pending
    );
}

/// T-V1: the Settings row's command (closed allow-list of path characters).
#[test]
fn ln_command_table() {
    assert_eq!(
        ln_command(Path::new(
            "/Applications/OpenConnect UI.app/Contents/MacOS/agent"
        ))
        .as_deref(),
        Some(r#"ln -s "/Applications/OpenConnect UI.app/Contents/MacOS/ocui" ~/.local/bin/ocui"#)
    );
    assert_eq!(
        ln_command(Path::new(
            "/Users/x/Apps/My-App_2 (old),v+1.app/Contents/MacOS/agent"
        ))
        .as_deref(),
        Some(
            r#"ln -s "/Users/x/Apps/My-App_2 (old),v+1.app/Contents/MacOS/ocui" ~/.local/bin/ocui"#
        )
    );
    for bad in [
        "\"", "$", "`", "\\", "!", "'", "é", "\t", "\n", "\u{1}", "~", "*",
    ] {
        let p = format!("/Applications/O{bad}C.app/Contents/MacOS/agent");
        assert_eq!(ln_command(Path::new(&p)), None, "{bad:?}");
    }
    for bad in [
        "target/debug/agent",
        "/Users/x/target/debug/agent",
        "rel.app/Contents/MacOS/agent",
        "/A.app/Contents/Other/agent",
        "/A.app/Other/MacOS/agent",
        "/A.notapp/Contents/MacOS/agent",
        "/x/../A.app/Contents/MacOS/agent",
        "/agent",
    ] {
        assert_eq!(ln_command(Path::new(bad)), None, "{bad}");
    }
}

fn arb_name() -> impl Strategy<Value = ControlName> {
    "[A-Za-z0-9 ._-]{1,64}".prop_filter_map("a valid name", |s| ControlName::try_from(s).ok())
}

proptest! {
    /// T-PT1: encode → decode round trip of requests and replies.
    #[test]
    fn round_trip(n in arb_name(), reason in "[ -~]{1,256}", default: bool, version: u32) {
        let requests = [
            ControlRequest::Hello { version },
            ControlRequest::Connect { profile: Target::Name(n.clone()) },
        ];
        for r in requests {
            let bytes = serde_json::to_vec(&r).unwrap();
            prop_assert_eq!(decode_request(&bytes), Ok(r));
        }
        let replies = [
            ControlReply::Failed { reason: ReasonText::lossy(&reason) },
            ControlReply::Profiles {
                profiles: vec![ListedProfile {
                    id: pid(P1),
                    name: n.clone(),
                    host: HostText::try_from("h".to_owned()).unwrap(),
                    default,
                }],
                helper: HelperLink::Down,
            },
            ControlReply::Started { profile_id: pid(P2), name: n },
        ];
        for r in replies {
            let bytes = serde_json::to_vec(&r).unwrap();
            prop_assert_eq!(decode_reply(&bytes), Ok(r));
        }
    }
}
