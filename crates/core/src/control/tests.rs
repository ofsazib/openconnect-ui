#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::BTreeSet;
use std::path::Path;

use proptest::prelude::*;
use serde::Serialize;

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

/// Every request and reply variant (the `match`es below fail to compile when one is added and not
/// listed here).
fn all_requests() -> Vec<ControlRequest> {
    let v = vec![
        ControlRequest::Hello { version: 1 },
        ControlRequest::List {},
        ControlRequest::Connect {
            profile: Target::Name(name("Work")),
        },
        ControlRequest::Connect {
            profile: Target::Default,
        },
        ControlRequest::Disconnect {},
    ];
    for r in &v {
        match r {
            ControlRequest::Hello { .. }
            | ControlRequest::List {}
            | ControlRequest::Connect { .. }
            | ControlRequest::Disconnect {} => {}
        }
    }
    v
}

fn all_replies() -> Vec<ControlReply> {
    let v = vec![
        ControlReply::Hello { version: 1 },
        ControlReply::Profiles {
            profiles: vec![ListedProfile {
                id: pid(P1),
                name: name("Work"),
                host: HostText::try_from("vpn.example.com".to_owned()).unwrap(),
                default: true,
            }],
            helper: HelperLink::Up,
        },
        ControlReply::Started {
            profile_id: pid(P1),
            name: name("Work"),
        },
        ControlReply::Connected {
            profile_id: pid(P1),
            name: name("Work"),
            ip: "10.0.0.2".parse().unwrap(),
            already: false,
        },
        ControlReply::Failed {
            reason: ReasonText::lossy("Error: authentication failed"),
        },
        ControlReply::Refused {
            refusal: CliRefusal::ConnectedToOther,
            name: Some(name("Home")),
        },
        ControlReply::HelperDown {},
        ControlReply::NotConnected {},
        ControlReply::Stopping {
            what: StopKind::Disconnect,
        },
        ControlReply::Disconnected {
            what: StopKind::ReconnectCancelled,
        },
        ControlReply::Error {
            error: ControlError::Malformed,
        },
    ];
    for r in &v {
        match r {
            ControlReply::Hello { .. }
            | ControlReply::Profiles { .. }
            | ControlReply::Started { .. }
            | ControlReply::Connected { .. }
            | ControlReply::Failed { .. }
            | ControlReply::Refused { .. }
            | ControlReply::HelperDown {}
            | ControlReply::NotConnected {}
            | ControlReply::Stopping { .. }
            | ControlReply::Disconnected { .. }
            | ControlReply::Error { .. } => {}
        }
    }
    v
}

/// The closed set of object keys a control message may hold (T-SC1).
const ALLOWED_KEYS: [&str; 17] = [
    "type",
    "version",
    "profiles",
    "id",
    "name",
    "host",
    "default",
    "helper",
    "profile",
    "Name",
    "profile_id",
    "ip",
    "already",
    "what",
    "reason",
    "refusal",
    "error",
];

fn keys_of(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                out.insert(k.clone());
                keys_of(v, out);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| keys_of(i, out)),
        _ => {}
    }
}

/// The keys of `msg` outside [`ALLOWED_KEYS`].
fn unlisted_keys<T: Serialize>(msg: &T) -> Vec<String> {
    let mut keys = BTreeSet::new();
    keys_of(&serde_json::to_value(msg).unwrap(), &mut keys);
    keys.into_iter()
        .filter(|k| !ALLOWED_KEYS.contains(&k.as_str()))
        .collect()
}

/// T-SC1: no control message carries a key outside the closed set (no password, cookie, code
/// or pin field).
#[test]
fn every_control_message_uses_only_the_listed_keys() {
    for r in all_requests() {
        assert_eq!(unlisted_keys(&r), Vec::<String>::new(), "{r:?}");
    }
    for r in all_replies() {
        assert_eq!(unlisted_keys(&r), Vec::<String>::new(), "{r:?}");
    }
}

/// T-SC2: the key check refuses a message type made here with a secret-looking field.
#[test]
fn key_check_refuses_a_test_made_secret_field() {
    #[derive(Serialize)]
    struct Leaky {
        r#type: &'static str,
        password: &'static str,
        nested: Inner,
    }
    #[derive(Serialize)]
    struct Inner {
        pin: u32,
    }
    let leaky = Leaky {
        r#type: "Connect",
        password: "x",
        nested: Inner { pin: 1 },
    };
    assert_eq!(unlisted_keys(&leaky), ["nested", "password", "pin"]);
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
