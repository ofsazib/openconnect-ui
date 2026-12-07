//! The Helper's happy paths over its XPC Mach service (task 030.02: a launchd test job).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use common::{Conn, Helper, helper_version, read_reply, send};
use ocui_core::ipc::{ClientSession, ClientStep, PROTOCOL_VERSION, Reply, Request};

/// Drives `ClientSession` (the protocol logic the Agent's client uses) over one XPC connection.
fn client_exchange(s: &mut Conn) -> ClientStep {
    let [hello, ping] = ClientSession::opening();
    let mut session = ClientSession::new();
    send(s, &hello);
    let mut ping = Some(ping);
    loop {
        match session.on_reply(read_reply(s).unwrap()) {
            ClientStep::AwaitPong => send(s, &ping.take().unwrap()),
            done => return done,
        }
    }
}

#[test]
fn client_session_gets_pong_with_helper_version() {
    let helper = Helper::start(&[]);
    let mut s = helper.connect();
    assert_eq!(client_exchange(&mut s), ClientStep::Done(helper_version()));
    // KF-020 (task 047): the Helper reports its own crate's version (workspace `version`).
    assert_eq!(helper_version().to_string(), env!("CARGO_PKG_VERSION"));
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
    // Both messages are written before any reply is read.
    send(
        &mut s,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
    );
    send(&mut s, &Request::Ping {});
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
