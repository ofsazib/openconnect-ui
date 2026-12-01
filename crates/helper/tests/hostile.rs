//! Hostile peers (task §8, §8b): each gets exactly its `IpcError` (or the connection cancelled
//! with no reply), and the Helper keeps serving the next connection. Task 030.02: over XPC each
//! message is one whole `data` value; a header announcing more than `MAX_FRAME_LEN` is followed by
//! one body byte, since a 4-byte value is `Malformed` by `split_frame`'s length rule.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use common::{
    Helper, assert_eof, frame, helper_version, my_uid, read_reply, send, send_raw, send_stream,
};
use ocui_core::ipc::{IpcError, MAX_FRAME_LEN, PROTOCOL_VERSION, Reply, Request, encode};

fn hello_frame() -> Vec<u8> {
    encode(&Request::Hello {
        protocol_version: PROTOCOL_VERSION,
    })
    .unwrap()
}

/// A valid `Connect` body (the Helper never gets far enough to run anything here).
fn connect_body() -> Vec<u8> {
    common::connect_body("pw").into_bytes()
}

/// A header announcing `len` bytes, then one body byte.
fn over_header(len: u32) -> Vec<u8> {
    let mut v = len.to_be_bytes().to_vec();
    v.push(b'{');
    v
}

fn hello_v(v: u32) -> Vec<u8> {
    frame(format!(r#"{{"type":"Hello","protocol_version":{v}}}"#).as_bytes())
}

#[test]
fn each_hostile_shape_gets_its_error_and_helper_keeps_serving() {
    let helper = Helper::start(&[]);
    let max_plus_one = over_header(MAX_FRAME_LEN + 1);
    let mut truncated = frame(br#"{"type":"Hello","protocol_version":1}"#);
    truncated.truncate(truncated.len() - 1);
    truncated.splice(
        0..4,
        (u32::try_from(truncated.len() - 4).unwrap()).to_be_bytes(),
    );
    let cases: Vec<(&str, Vec<u8>, IpcError)> = vec![
        ("length 0", 0u32.to_be_bytes().to_vec(), IpcError::Malformed),
        ("length max+1", max_plus_one, IpcError::FrameTooLarge),
        (
            "length u32::MAX",
            over_header(u32::MAX),
            IpcError::FrameTooLarge,
        ),
        (
            "garbage bytes",
            frame(b"\xff\xfe\x00garbage"),
            IpcError::Malformed,
        ),
        ("truncated JSON", truncated, IpcError::Malformed),
        (
            "Hello extra field",
            frame(br#"{"type":"Hello","protocol_version":1,"x":1}"#),
            IpcError::Malformed,
        ),
        (
            "Hello missing field",
            frame(br#"{"type":"Hello"}"#),
            IpcError::Malformed,
        ),
        (
            "Hello duplicate field",
            frame(br#"{"type":"Hello","protocol_version":1,"protocol_version":2}"#),
            IpcError::Malformed,
        ),
        (
            "Connect without fields",
            frame(br#"{"type":"Connect"}"#),
            IpcError::Malformed,
        ),
        (
            "unknown command",
            frame(br#"{"type":"Exec"}"#),
            IpcError::UnknownCommand,
        ),
        (
            "test-defined command",
            frame(br#"{"type":"TestOnlyCommandXyz"}"#),
            IpcError::UnknownCommand,
        ),
        (
            "Ping before Hello",
            frame(br#"{"type":"Ping"}"#),
            IpcError::OutOfOrder,
        ),
        ("Hello v0", hello_v(0), IpcError::UnsupportedVersion),
        ("Hello v1", hello_v(1), IpcError::UnsupportedVersion),
        ("Hello v3", hello_v(3), IpcError::UnsupportedVersion),
        (
            "Connect before Hello",
            frame(&connect_body()),
            IpcError::OutOfOrder,
        ),
        (
            "Disconnect before Hello",
            frame(br#"{"type":"Disconnect"}"#),
            IpcError::OutOfOrder,
        ),
        (
            "Status before Hello",
            frame(br#"{"type":"Status"}"#),
            IpcError::OutOfOrder,
        ),
        (
            "Hello u32::MAX",
            hello_v(u32::MAX),
            IpcError::UnsupportedVersion,
        ),
    ];
    for (name, bytes, want) in cases {
        let mut s = helper.connect();
        send_raw(&mut s, &bytes);
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error { code: want }),
            "{name}"
        );
        assert_eof(&mut s);
        helper.assert_serves();
    }
}

#[test]
fn hostile_shapes_after_a_valid_hello_get_their_error() {
    let helper = Helper::start(&[]);
    let cases: Vec<(&str, Vec<u8>, IpcError)> = vec![
        ("Hello twice", hello_frame(), IpcError::OutOfOrder),
        (
            "Ping extra field",
            frame(br#"{"type":"Ping","x":1}"#),
            IpcError::Malformed,
        ),
        (
            "Ping with Hello's field",
            frame(br#"{"type":"Ping","protocol_version":1}"#),
            IpcError::Malformed,
        ),
        (
            "duplicate type",
            frame(br#"{"type":"Ping","type":"Hello"}"#),
            IpcError::Malformed,
        ),
        (
            "unknown command",
            frame(br#"{"type":"TestOnlyCommandXyz"}"#),
            IpcError::UnknownCommand,
        ),
        (
            "length max+1",
            over_header(MAX_FRAME_LEN + 1),
            IpcError::FrameTooLarge,
        ),
    ];
    for (name, bytes, want) in cases {
        let mut s = helper.connect();
        send_raw(&mut s, &hello_frame());
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Hello {
                protocol_version: PROTOCOL_VERSION
            }),
            "{name}"
        );
        send_raw(&mut s, &bytes);
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error { code: want }),
            "{name}"
        );
        assert_eof(&mut s);
        helper.assert_serves();
    }
}

/// Task 014 AC8 / §8b G1a: `Suspend` and `Kick` with an extra field are `Malformed`; before
/// `Hello` they are `OutOfOrder`; each closes and the Helper keeps serving.
#[test]
fn suspend_and_kick_hostile_shapes() {
    let helper = Helper::start(&[]);
    for name in ["Suspend", "Kick"] {
        for extra in [
            r#""pid":1"#,
            r#""signal":"KILL""#,
            r#""target":"/bin/sh""#,
            r#""x_test_only_014":true"#,
        ] {
            let body = format!(r#"{{"type":"{name}",{extra}}}"#);
            let mut s = helper.connect();
            send_raw(&mut s, &hello_frame());
            assert!(read_reply(&mut s).is_some());
            send_raw(&mut s, &frame(body.as_bytes()));
            assert_eq!(
                read_reply(&mut s),
                Some(Reply::Error {
                    code: IpcError::Malformed
                }),
                "{body}"
            );
            assert_eof(&mut s);
        }
        let mut s = helper.connect();
        send_raw(&mut s, &frame(format!(r#"{{"type":"{name}"}}"#).as_bytes()));
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::OutOfOrder
            }),
            "{name} before Hello"
        );
        assert_eof(&mut s);
        helper.assert_serves();
    }
}

#[test]
fn frame_of_exactly_max_len_is_served() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    send_raw(&mut s, &hello_frame());
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
    let mut body = br#"{"type":"Ping"}"#.to_vec();
    body.resize(usize::try_from(MAX_FRAME_LEN).unwrap(), b' ');
    send_raw(&mut s, &frame(&body));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Pong {
            helper_version: helper_version()
        })
    );
}

/// A peer of another uid gets no reply over XPC: its message is dropped and the connection
/// cancelled (030.01 D14); the refusal is logged with the uid check.
#[test]
fn other_uid_is_dropped_without_a_reply() {
    let other = (my_uid() + 1).to_string();
    let helper = Helper::start_raw(&["--allowed-uid", &other]);
    let mut s = helper.connect();
    send(
        &mut s,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
    );
    send(&mut s, &Request::Ping {});
    assert_eq!(read_reply(&mut s), None);
    assert_eof(&mut s);
    let log = helper.stderr_with("peer_rejected");
    assert!(log.contains("check=\"uid\""), "{log}");
}

/// Task 030.02 (XPC): a peer silent after its `Hello` is cancelled after the read timeout while
/// another client is served; a part of a frame is `Malformed`; an empty `data` value is refused
/// by the envelope gate with no reply.
#[test]
fn silent_and_partial_frames_while_others_are_served() {
    let helper = Helper::start(&["--read-timeout-ms", "300"]);
    let mut silent = helper.session();
    helper.assert_serves();
    assert_eq!(
        read_reply(&mut silent),
        None,
        "silent: closed without a reply"
    );
    let full = hello_frame();
    let cases: Vec<(&str, Vec<u8>, Option<Reply>)> = vec![
        (
            "2 header bytes",
            full[..2].to_vec(),
            Some(Reply::Error {
                code: IpcError::Malformed,
            }),
        ),
        (
            "header + half body",
            full[..4 + (full.len() - 4) / 2].to_vec(),
            Some(Reply::Error {
                code: IpcError::Malformed,
            }),
        ),
        ("empty value", vec![], None),
    ];
    for (name, bytes, want) in cases {
        let mut hostile = helper.connect();
        send_raw(&mut hostile, &bytes);
        helper.assert_serves();
        assert_eq!(read_reply(&mut hostile), want, "{name}");
        assert_eof(&mut hostile);
    }
    helper.stderr_with("envelope_refused");
}

#[test]
fn helper_logs_carry_only_ids_and_codes() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    send_raw(
        &mut s,
        &frame(br#"{"type":"SECRET-MARKER-123","password":"hunter2"}"#),
    );
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::UnknownCommand
        })
    );
    assert_eof(&mut s);
    helper.assert_serves();
    let log = helper.stderr_with("UnknownCommand");
    assert!(
        !log.contains("SECRET-MARKER-123") && !log.contains("hunter2"),
        "{log}"
    );
}

fn subscribed(helper: &Helper) -> common::Conn {
    let mut s = helper.connect();
    send_raw(&mut s, &hello_frame());
    send(&mut s, &Request::Subscribe {});
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
    assert!(matches!(
        read_reply(&mut s),
        Some(Reply::StateChanged { .. })
    ));
    s
}

/// T36 (task 007): `Subscribe`'s hostile shapes, and every frame after it, get their error and a
/// close; the Helper keeps serving and frees the slot.
#[test]
fn subscribe_hostile_shapes() {
    let helper = Helper::start(&[]);
    let err = |code| Some(Reply::Error { code });
    let before: Vec<(&str, Vec<u8>, IpcError)> = vec![
        (
            "Subscribe before Hello",
            frame(br#"{"type":"Subscribe"}"#),
            IpcError::OutOfOrder,
        ),
        (
            "Subscribe with an extra field",
            [hello_frame(), frame(br#"{"type":"Subscribe","x":1}"#)].concat(),
            IpcError::Malformed,
        ),
        (
            "Hello v1 then Subscribe",
            [hello_v(1), frame(br#"{"type":"Subscribe"}"#)].concat(),
            IpcError::UnsupportedVersion,
        ),
    ];
    for (name, bytes, code) in before {
        let mut s = helper.connect();
        send_stream(&mut s, &bytes);
        let mut reply = read_reply(&mut s);
        if matches!(reply, Some(Reply::Hello { .. })) {
            reply = read_reply(&mut s);
        }
        assert_eq!(reply, err(code), "{name}");
        assert_eof(&mut s);
    }
    let max_plus_one = over_header(MAX_FRAME_LEN + 1);
    let after: Vec<(&str, Vec<u8>, IpcError)> = vec![
        (
            "Status",
            frame(br#"{"type":"Status"}"#),
            IpcError::Malformed,
        ),
        ("Ping", frame(br#"{"type":"Ping"}"#), IpcError::Malformed),
        (
            "Subscribe",
            frame(br#"{"type":"Subscribe"}"#),
            IpcError::Malformed,
        ),
        (
            "Disconnect",
            frame(br#"{"type":"Disconnect"}"#),
            IpcError::Malformed,
        ),
        ("Hello", hello_frame(), IpcError::Malformed),
        ("Connect", frame(&connect_body()), IpcError::Malformed),
        (
            "test-defined command",
            frame(br#"{"type":"TestOnlyCommandXyz"}"#),
            IpcError::UnknownCommand,
        ),
        ("garbage", frame(b"not json"), IpcError::Malformed),
        ("oversize header", max_plus_one, IpcError::FrameTooLarge),
        ("zero length", vec![0, 0, 0, 0], IpcError::Malformed),
    ];
    // More rows than slots: each close frees its slot, or the fifth row would be refused.
    for (name, bytes, code) in after {
        let mut s = subscribed(&helper);
        send_raw(&mut s, &bytes);
        assert_eq!(read_reply(&mut s), err(code), "{name}");
        assert_eof(&mut s);
    }
    // A subscriber that leaves (EOF) frees its slot too.
    for _ in 0..6 {
        drop(subscribed(&helper));
    }
    helper.assert_serves();
}

/// T36 (task 030.02: XPC): a peer of another UID gets no reply to its `Subscribe`; the
/// connection is cancelled.
#[test]
fn other_uid_subscribe_is_dropped() {
    let other = (my_uid() + 1).to_string();
    let helper = Helper::start_raw(&["--allowed-uid", &other]);
    let mut s = helper.connect();
    send_stream(
        &mut s,
        &[hello_frame(), frame(br#"{"type":"Subscribe"}"#)].concat(),
    );
    assert_eq!(read_reply(&mut s), None);
    helper.stderr_with("peer_rejected");
}

/// T31, T40 (§13.7, §8b Guard 3): each refused cookie `Connect` shape gets `Malformed` (an oversize
/// frame `FrameTooLarge`, a v1 `Hello` `UnsupportedVersion`), nothing is spawned, and the Helper
/// keeps serving.
#[test]
fn cookie_connect_hostile_shapes() {
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let p = common::profile_json();
    let long = "a".repeat(4097);
    let secrets = [
        serde_json::json!({ "Cookie": "" }),
        serde_json::json!({ "Cookie": long }),
        serde_json::json!({ "Cookie": " v" }),
        serde_json::json!({ "Cookie": "v " }),
        serde_json::json!({ "Cookie": "a'b" }),
        serde_json::json!({ "Cookie": "é" }),
        serde_json::json!({ "Cookie": "a\u{1b}[0m" }),
        serde_json::json!({ "Cookie": 1 }),
        serde_json::json!({ "Cookie": null }),
        serde_json::json!({ "Password": "x", "Cookie": "y" }),
        serde_json::json!({ "Totp": "x" }),
        serde_json::json!({ "TestOnlyKind": "x" }),
    ];
    for secret in secrets {
        let mut s = helper.connect();
        send_raw(&mut s, &hello_frame());
        assert!(matches!(read_reply(&mut s), Some(Reply::Hello { .. })));
        send_raw(&mut s, &frame(common::connect_with(&p, &secret).as_bytes()));
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::Malformed
            }),
            "{secret}"
        );
        assert_eof(&mut s);
    }
    let pad = "a".repeat(usize::try_from(MAX_FRAME_LEN).unwrap());
    let oversize = common::connect_with(&p, &serde_json::json!({ "Cookie": pad }));
    let mut s = helper.connect();
    // The header announces the whole body; the Helper refuses at the header, so only a prefix of
    // the body is sent (one 100-byte message: header and 96 body bytes).
    let over = frame(oversize.as_bytes());
    send_stream(&mut s, &[hello_frame(), over[..100].to_vec()].concat());
    assert!(matches!(read_reply(&mut s), Some(Reply::Hello { .. })));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::FrameTooLarge
        })
    );
    let mut s = helper.connect();
    send_stream(
        &mut s,
        &[hello_v(1), frame(common::cookie_body("v").as_bytes())].concat(),
    );
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::UnsupportedVersion
        })
    );
    helper.assert_serves();
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// T32 (task 030.02: XPC): a cookie `Connect` from another UID gets no reply; nothing is spawned.
#[test]
fn other_uid_cookie_connect_is_dropped() {
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let other = (my_uid() + 1).to_string();
    let pins = fake.pins();
    let helper = Helper::start_raw(&[
        "--allowed-uid",
        &other,
        "--test-openconnect-dir",
        pins.to_str().unwrap(),
    ]);
    let mut s = helper.connect();
    send_stream(
        &mut s,
        &[hello_frame(), frame(common::cookie_body("v").as_bytes())].concat(),
    );
    assert_eq!(read_reply(&mut s), None);
    helper.stderr_with("peer_rejected");
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// Task 013 T33 (§8b Guard 1, invariant _Helper command set_): each refused `ProbeFingerprint`
/// shape gets its error through the real binary (the last malformed key is defined here), nothing
/// is spawned, and the Helper keeps serving.
#[test]
fn probe_hostile_shapes() {
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let p = common::profile_json();
    let with = |key: &str, value: serde_json::Value| {
        let mut q = common::profile_json();
        q[key] = value;
        common::probe_with(&q)
    };
    let malformed = [
        format!(r#"{{"type":"ProbeFingerprint","profile":{p},"secret":{{"Password":"pw"}}}}"#),
        format!(r#"{{"type":"ProbeFingerprint","profile":{p},"args":["-x"]}}"#),
        format!(r#"{{"type":"ProbeFingerprint","profile":{p},"x_test_only_7f":1}}"#),
        r#"{"type":"ProbeFingerprint"}"#.to_owned(),
        with("protocol", serde_json::json!("ssh")),
        with("server_url", serde_json::json!("-s x")),
        with("args", serde_json::json!(["-x"])),
        format!(r#"{{"profile":{p},"type":"ProbeFingerprint"}}"#),
    ];
    for body in malformed {
        let mut s = helper.session();
        send_raw(&mut s, &frame(body.as_bytes()));
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::Malformed
            }),
            "{body}"
        );
        assert_eof(&mut s);
    }
    // Oversize: refused at the header.
    let pad = "a".repeat(usize::try_from(MAX_FRAME_LEN).unwrap());
    let over = frame(with("name", serde_json::json!(pad)).as_bytes());
    let mut s = helper.connect();
    send_stream(&mut s, &[hello_frame(), over[..100].to_vec()].concat());
    assert!(matches!(read_reply(&mut s), Some(Reply::Hello { .. })));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::FrameTooLarge
        })
    );
    // An unknown version, and the command before `Hello`.
    for (opening, want) in [
        (hello_v(1), IpcError::UnsupportedVersion),
        (Vec::new(), IpcError::OutOfOrder),
    ] {
        let mut s = helper.connect();
        send_stream(
            &mut s,
            &[opening, frame(common::probe_with(&p).as_bytes())].concat(),
        );
        assert_eq!(read_reply(&mut s), Some(Reply::Error { code: want }));
        assert_eof(&mut s);
    }
    helper.assert_serves();
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// Task 013 T33 (task 030.02: XPC): a `ProbeFingerprint` from another UID gets no reply; nothing
/// is spawned.
#[test]
fn other_uid_probe_is_dropped() {
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let other = (my_uid() + 1).to_string();
    let pins = fake.pins();
    let helper = Helper::start_raw(&[
        "--allowed-uid",
        &other,
        "--test-openconnect-dir",
        pins.to_str().unwrap(),
    ]);
    let mut s = helper.connect();
    send_stream(
        &mut s,
        &[
            hello_frame(),
            frame(common::probe_with(&common::profile_json()).as_bytes()),
        ]
        .concat(),
    );
    assert_eq!(read_reply(&mut s), None);
    helper.stderr_with("peer_rejected");
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// T18 (task 025, AC2, §8b Guard 1 through the app): a `Connect` (password and cookie) or a
/// `ProbeFingerprint` whose `routing` is refused gets `Malformed` and closes; nothing is spawned
/// and no `--version` runs; the Helper keeps serving.
#[test]
fn connect_with_bad_routing_is_malformed_and_spawns_nothing() {
    use serde_json::json;
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let r = |mode: &str, include: &[&str], extra: &[&str]| json!({"mode": mode, "include": include, "extra": extra});
    let many: Vec<String> = (0..65).map(|i| format!("10.{i}.0.0/16")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut shapes: Vec<(String, Option<serde_json::Value>)> = vec![
        ("routing missing".into(), None),
        ("routing null".into(), Some(serde_json::Value::Null)),
        (
            "routing script key".into(),
            Some(json!({"mode": "server", "include": [], "extra": [], "script": "/tmp/x"})),
        ),
        (
            "routing exclude key".into(),
            Some(json!({"mode": "server", "include": [], "extra": [], "exclude": []})),
        ),
        (
            "mode missing".into(),
            Some(json!({"include": [], "extra": []})),
        ),
        ("mode all".into(), Some(r("all", &[], &[]))),
        ("only without include".into(), Some(r("only", &[], &[]))),
        (
            "server with include".into(),
            Some(r("server", &["10.0.0.0/8"], &[])),
        ),
        ("65 includes".into(), Some(r("only", &many, &[]))),
        ("65 extras".into(), Some(r("server", &[], &many))),
        (
            "duplicate".into(),
            Some(r("only", &["10.0.0.0/8"], &["10.0.0.0/8"])),
        ),
    ];
    for s in [
        "10.0.0.0/8; rm -rf /",
        "$(id)",
        "`id`",
        "10.0.0.1/8",
        "0.0.0.0/0",
        "::/0",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "fe80::/10",
        "224.0.0.0/4",
        "10.0.0.0/\n8",
        "10.0.0.0/33",
        "::ffff:0.0.0.0/96",
    ] {
        shapes.push((format!("include {s:?}"), Some(r("only", &[s], &[]))));
        shapes.push((format!("extra {s:?}"), Some(r("server", &[], &[s]))));
    }
    for (name, routing) in shapes {
        let mut p = common::profile_json();
        match routing {
            Some(v) => p["routing"] = v,
            None => {
                p.as_object_mut().unwrap().remove("routing");
            }
        }
        for body in [
            common::connect_with(&p, &json!({ "Password": "pw" })),
            common::connect_with(&p, &json!({ "Cookie": "abc" })),
            common::probe_with(&p),
        ] {
            let mut s = helper.connect();
            send_raw(&mut s, &hello_frame());
            assert!(matches!(read_reply(&mut s), Some(Reply::Hello { .. })));
            send_raw(&mut s, &frame(body.as_bytes()));
            assert_eq!(
                read_reply(&mut s),
                Some(Reply::Error {
                    code: IpcError::Malformed
                }),
                "{name}: {body}"
            );
            assert_eof(&mut s);
        }
    }
    helper.assert_serves();
    assert_eq!(fake.spawned(), Vec::<u32>::new());
    assert_eq!(fake.version_runs(), 0);
}

/// T17 (task 026, AC2, §8b Guard 1 through the app): a `Connect` (password and cookie) or a
/// `ProbeFingerprint` whose `dns` is missing or refused gets `Malformed` and closes; nothing is
/// spawned and no `--version` runs; the Helper keeps serving. Each §8b shape is tried as a server
/// and as a search domain.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn connect_with_bad_dns_is_malformed_and_spawns_nothing() {
    use serde_json::json;
    let fake = ocui_test_support::fake::FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let d = |mode: &str, servers: &[&str], domains: &[&str]| json!({"mode": mode, "servers": servers, "search_domains": domains});
    let label64 = format!("{}.example", "a".repeat(64));
    let name254 = format!(
        "{}.{}.{}.{}",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(62)
    );
    let nine: Vec<String> = (0..9).map(|i| format!("d{i}.example")).collect();
    let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
    let mut shapes: Vec<(String, Option<serde_json::Value>)> = vec![
        ("dns missing".into(), None),
        ("dns null".into(), Some(serde_json::Value::Null)),
        (
            "dns script key".into(),
            Some(
                json!({"mode": "server", "servers": [], "search_domains": [], "script": "/tmp/x"}),
            ),
        ),
        (
            "mode missing".into(),
            Some(json!({"servers": [], "search_domains": []})),
        ),
        ("mode Custom".into(), Some(d("Custom", &["9.9.9.9"], &[]))),
        (
            "custom without a server".into(),
            Some(d("custom", &[], &[])),
        ),
        (
            "server with a server".into(),
            Some(d("server", &["9.9.9.9"], &[])),
        ),
        (
            "server with a domain".into(),
            Some(d("server", &[], &["corp.example"])),
        ),
        (
            "5 servers".into(),
            Some(d(
                "custom",
                &["9.9.9.9", "1.1.1.1", "8.8.8.8", "8.8.4.4", "9.9.9.10"],
                &[],
            )),
        ),
        ("9 domains".into(), Some(d("custom", &["9.9.9.9"], &nine))),
        (
            "duplicate server".into(),
            Some(d("custom", &["9.9.9.9", "9.9.9.9"], &[])),
        ),
        (
            "64-byte label".into(),
            Some(d("custom", &["9.9.9.9"], &[label64.as_str()])),
        ),
        (
            "254-byte name".into(),
            Some(d("custom", &["9.9.9.9"], &[name254.as_str()])),
        ),
    ];
    for s in [
        "1.1.1.1; id",
        "$(id)",
        "8.8.8.8\n",
        "127.0.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "fe80::1",
        "-x.com",
        "x..com",
        "a.com.",
        "exa mple.com",
        "*.com",
    ] {
        shapes.push((format!("server {s:?}"), Some(d("custom", &[s], &[]))));
        shapes.push((
            format!("domain {s:?}"),
            Some(d("custom", &["9.9.9.9"], &[s])),
        ));
    }
    for (name, dns) in shapes {
        let mut p = common::profile_json();
        match dns {
            Some(v) => p["dns"] = v,
            None => {
                p.as_object_mut().unwrap().remove("dns");
            }
        }
        for body in [
            common::connect_with(&p, &json!({ "Password": "pw" })),
            common::connect_with(&p, &json!({ "Cookie": "abc" })),
            common::probe_with(&p),
        ] {
            let mut s = helper.connect();
            send_raw(&mut s, &hello_frame());
            assert!(matches!(read_reply(&mut s), Some(Reply::Hello { .. })));
            send_raw(&mut s, &frame(body.as_bytes()));
            assert_eq!(
                read_reply(&mut s),
                Some(Reply::Error {
                    code: IpcError::Malformed
                }),
                "{name}: {body}"
            );
            assert_eof(&mut s);
        }
    }
    helper.assert_serves();
    assert_eq!(fake.spawned(), Vec::<u32>::new());
    assert_eq!(fake.version_runs(), 0);
}

/// T27 (task 032, AC5, Helper command set): `KillSwitchOff` with an extra field → `Malformed`;
/// before `Hello` → `OutOfOrder`; a frame of 64 KiB + 1 → `FrameTooLarge`; `Hello` v3 →
/// `UnsupportedVersion`; another uid → no reply (XPC, task 030.02). Each closes, and the fake pfctl ran
/// nothing.
#[test]
fn kill_switch_off_refusals() {
    let pf = ocui_test_support::fake_pf::FakePf::new();
    let dir = pf.dir().to_str().unwrap().to_owned();
    let helper = Helper::start(&["--test-killswitch-dir", &dir]);
    let after_start = pf.log();
    for extra in [
        r#""x":1"#,
        r#""profile_id":"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f""#,
        r#""kill_switch":false"#,
        r#""token":"1""#,
    ] {
        let body = format!(r#"{{"type":"KillSwitchOff",{extra}}}"#);
        let mut s = helper.connect();
        send_raw(&mut s, &hello_frame());
        assert!(read_reply(&mut s).is_some());
        send_raw(&mut s, &frame(body.as_bytes()));
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::Malformed
            }),
            "{body}"
        );
        assert_eof(&mut s);
    }
    let mut s = helper.connect();
    send_raw(&mut s, &frame(br#"{"type":"KillSwitchOff"}"#));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::OutOfOrder
        })
    );
    assert_eof(&mut s);
    let mut s = helper.connect();
    send_raw(&mut s, &hello_frame());
    assert!(read_reply(&mut s).is_some());
    send_raw(&mut s, &over_header(MAX_FRAME_LEN + 1));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::FrameTooLarge
        })
    );
    let mut s = helper.connect();
    send_raw(&mut s, &hello_v(3));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::UnsupportedVersion
        })
    );
    assert_eq!(pf.log(), after_start, "nothing run by a refused frame");
    helper.assert_serves();

    let pf2 = ocui_test_support::fake_pf::FakePf::new();
    let dir2 = pf2.dir().to_str().unwrap().to_owned();
    let other = (my_uid() + 1).to_string();
    let helper = Helper::start_raw(&["--allowed-uid", &other, "--test-killswitch-dir", &dir2]);
    let after_start = pf2.log();
    let mut s = helper.connect();
    send_raw(&mut s, &hello_frame());
    send(&mut s, &Request::KillSwitchOff {});
    assert_eq!(read_reply(&mut s), None);
    helper.stderr_with("peer_rejected");
    assert_eq!(pf2.log(), after_start);
}
