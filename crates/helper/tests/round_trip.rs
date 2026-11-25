//! The Helper's happy paths over its real socket.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use common::{Helper, helper_version, read_reply, send};
use ocui_core::ipc::{
    ClientSession, ClientStep, FrameLen, PROTOCOL_VERSION, Reply, Request, decode_reply, encode,
};

/// Drives `ClientSession` (the protocol logic the Agent's client uses) over a blocking stream.
fn client_exchange(s: &mut UnixStream) -> ClientStep {
    let [hello, ping] = ClientSession::opening();
    let mut session = ClientSession::new();
    s.write_all(&encode(&hello).unwrap()).unwrap();
    let mut ping = Some(ping);
    loop {
        let mut header = [0u8; 4];
        s.read_exact(&mut header).unwrap();
        let mut body = FrameLen::from_header(header).unwrap().buffer();
        s.read_exact(&mut body).unwrap();
        match session.on_reply(decode_reply(&body).unwrap()) {
            ClientStep::AwaitPong => s
                .write_all(&encode(&ping.take().unwrap()).unwrap())
                .unwrap(),
            done => return done,
        }
    }
}

#[test]
fn client_session_gets_pong_with_helper_version() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    assert_eq!(client_exchange(&mut s), ClientStep::Done(helper_version()));
    assert_eq!(helper_version().to_string(), "0.1.0");
}

#[test]
fn ready_session_answers_repeated_pings() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    send(
        &mut s,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
    );
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
    for _ in 0..3 {
        send(&mut s, &Request::Ping {});
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Pong {
                helper_version: helper_version()
            })
        );
    }
}

#[test]
fn pipelined_hello_and_ping_are_served_in_order() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    let mut both = encode(&Request::Hello {
        protocol_version: PROTOCOL_VERSION,
    })
    .unwrap();
    both.extend(encode(&Request::Ping {}).unwrap());
    s.write_all(&both).unwrap();
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Pong {
            helper_version: helper_version()
        })
    );
}

#[test]
fn two_overlapping_sessions_are_both_served() {
    let helper = Helper::start(&[]);
    // A's session is live (its Hello was acknowledged) before B starts, and stays open throughout.
    let mut a = helper.connect();
    send(
        &mut a,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
    );
    assert_eq!(
        read_reply(&mut a),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
    let mut b = helper.connect();
    send(
        &mut b,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
    );
    assert_eq!(
        read_reply(&mut b),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
    send(&mut b, &Request::Ping {});
    assert_eq!(
        read_reply(&mut b),
        Some(Reply::Pong {
            helper_version: helper_version()
        })
    );
    send(&mut a, &Request::Ping {});
    assert_eq!(
        read_reply(&mut a),
        Some(Reply::Pong {
            helper_version: helper_version()
        })
    );
}

#[test]
fn header_split_across_writes_is_read() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    let frame = encode(&Request::Hello {
        protocol_version: PROTOCOL_VERSION,
    })
    .unwrap();
    s.write_all(&frame[..2]).unwrap();
    s.flush().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    s.write_all(&frame[2..]).unwrap();
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        })
    );
}
