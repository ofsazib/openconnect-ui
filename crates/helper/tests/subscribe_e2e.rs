//! `Subscribe` through the real Helper and a fake openconnect (task 007 T32–T35, T37, T38; task
//! 008 T28). Task 007's tests that print `Configured as` on stdout run a cookie `Connect`, the run
//! whose output uses 007's table; a password run (`--printcookie`) has progress on stderr. Task
//! 030.02: over XPC (a launchd test job); the socket's per-write deadline tests (T34, T35, T43)
//! are gone with the socket (`Lagged` keeps `server::xpc` T10 and the Tunnel's T25).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::sync::{Arc, Barrier};
use std::time::Instant;

use common::{
    Conn, Helper, PROFILE_ID, WAIT, assert_eof, connect_with, cookie_body, frame, profile_json,
    read_reply, send, send_raw,
};
use ocui_core::ipc::{
    ExitReason, IpcError, MAX_SUBSCRIBERS, Reply, Request, TunnelState, decode_reply,
};
use ocui_core::openconnect::TRUST_HINT;
use ocui_core::profile::ProfileId;
use ocui_test_support::fake::FakeDir;

const PW: &str = "PLANTED-e2e-pw-007";
const COOKIE: &str = "PLANTED-e2e-cookie-008";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn id() -> ProfileId {
    ProfileId::parse(PROFILE_ID).unwrap()
}

fn connecting() -> TunnelState {
    TunnelState::Connecting { profile_id: id() }
}

/// A connection that sent `Hello` and `Subscribe`; its first reply is not read.
fn subscribe_raw(helper: &Helper) -> Conn {
    let mut s = helper.session();
    send(&mut s, &Request::Subscribe {});
    s
}

/// A subscribed connection and its first state.
fn subscribe(helper: &Helper) -> (Conn, TunnelState) {
    let mut s = subscribe_raw(helper);
    let first = event(&mut s);
    (s, first)
}

/// The next `StateChanged` on `s`.
fn event(s: &mut Conn) -> TunnelState {
    match read_reply(s) {
        Some(Reply::StateChanged { state }) => state,
        other => panic!("not an event: {other:?}"),
    }
}

fn status(helper: &Helper) -> TunnelState {
    let mut s = helper.session();
    send(&mut s, &Request::Status {});
    match read_reply(&mut s) {
        Some(Reply::Status { state, .. }) => state,
        other => panic!("not a status: {other:?}"),
    }
}

fn connect(helper: &Helper, body: &str) {
    let mut s = helper.session();
    send_raw(&mut s, &frame(body.as_bytes()));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Connecting { profile_id: id() })
    );
}

fn alive(pid: u32) -> bool {
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
        None,
    )
    .is_ok()
}

fn stop(helper: Helper, fake: &FakeDir) {
    helper.signal(nix::sys::signal::Signal::SIGTERM);
    assert_eq!(helper.wait_code(), Some(0));
    for pid in fake.spawned() {
        assert!(!alive(pid), "child {pid} outlived its test");
    }
    drop(helper);
}

fn ip_of(state: &TunnelState) -> String {
    match state {
        TunnelState::Connected { ip, .. } => ip.to_string(),
        other => panic!("not connected: {other:?}"),
    }
}

/// T32: the current state first, then every change in order; `Status` matches.
#[test]
fn scripted_sequence_over_xpc() {
    let fake = FakeDir::new(&["output-gate", "exit=2"]);
    fake.set_output(
        b"Configured as 10.0.0.1, with SSL connected and DTLS in progress\nConfigured as 10.0.0.2, with SSL connected and DTLS in progress\n",
        b"Cookie was rejected by server; exiting.\n",
    );
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let (mut sub, first) = subscribe(&helper);
    assert_eq!(first, TunnelState::Idle {});
    connect(&helper, &cookie_body(COOKIE));
    assert_eq!(event(&mut sub), connecting());
    let _ = fake.wait_for("ready");
    fake.open_output_gate();
    assert_eq!(ip_of(&event(&mut sub)), "10.0.0.1");
    assert_eq!(ip_of(&event(&mut sub)), "10.0.0.2");
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let got = event(&mut sub);
    let after = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let TunnelState::Exited { at, .. } = got else {
        panic!("not exited: {got:?}")
    };
    // Task 010 T12c: the Helper stamps the reap time; the run had reported its address.
    assert!(
        (before..=after).contains(&at),
        "{before} <= {at} <= {after}"
    );
    let exited = TunnelState::Exited {
        profile_id: id(),
        reason: ExitReason::CookieRejected,
        at,
        was_connected: true,
    };
    assert_eq!(got, exited);
    assert_eq!(status(&helper), exited);
    assert_eq!(event(&mut sub), TunnelState::Idle {});
    stop(helper, &fake);
}

/// T33: five overlapping `Subscribe`s: exactly four streams, one `TooManySubscribers`; after one
/// stream closes a new `Subscribe` succeeds.
#[test]
fn five_concurrent_subscribers() {
    let helper = Arc::new(Helper::start(&[]));
    let barrier = Arc::new(Barrier::new(MAX_SUBSCRIBERS + 1));
    let threads: Vec<_> = (0..=MAX_SUBSCRIBERS)
        .map(|_| {
            let helper = Arc::clone(&helper);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                let mut s = helper.session();
                barrier.wait();
                send(&mut s, &Request::Subscribe {});
                let reply = read_reply(&mut s);
                (s, reply)
            })
        })
        .collect();
    let mut streams = Vec::new();
    let mut refused = 0;
    for t in threads {
        let (mut s, reply) = t.join().unwrap();
        match reply {
            Some(Reply::StateChanged { state }) => {
                assert_eq!(state, TunnelState::Idle {});
                streams.push(s);
            }
            Some(Reply::Error {
                code: IpcError::TooManySubscribers,
            }) => {
                assert_eof(&mut s);
                refused += 1;
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!((streams.len(), refused), (MAX_SUBSCRIBERS, 1));
    drop(streams.pop());
    let end = Instant::now() + WAIT;
    loop {
        let mut s = subscribe_raw(&helper);
        match read_reply(&mut s) {
            Some(Reply::StateChanged { .. }) => break,
            Some(Reply::Error {
                code: IpcError::TooManySubscribers,
            }) => assert_eof(&mut s),
            other => panic!("unexpected {other:?}"),
        }
        assert!(Instant::now() < end, "the slot was never freed");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    helper.stderr_with("too_many_subscribers");
}

/// T37: a new subscriber (an Agent restart) gets the current state first; a Helper restart closes
/// the stream and the new Helper's first event is `Idle`.
#[test]
fn resubscribe_after_agent_or_helper_restart() {
    let fake = FakeDir::new(&["output"]);
    fake.set_output(b"Configured as 10.0.0.7, with SSL\n", b"");
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let (mut a, _) = subscribe(&helper);
    connect(&helper, &cookie_body(COOKIE));
    let connected = loop {
        let s = event(&mut a);
        if matches!(s, TunnelState::Connected { .. }) {
            break s;
        }
    };
    drop(a);
    let (mut b, first) = subscribe(&helper);
    assert_eq!(first, connected);
    helper.signal(nix::sys::signal::Signal::SIGTERM);
    while let Some(reply) = read_reply(&mut b) {
        assert!(matches!(reply, Reply::StateChanged { .. }), "{reply:?}");
    }
    assert_eq!(helper.wait_code(), Some(0));
    for pid in fake.spawned() {
        assert!(!alive(pid), "child {pid} outlived its test");
    }
    drop(helper);
    let again = Helper::start_with_pins(&fake.pins(), &[]);
    assert_eq!(subscribe(&again).1, TunnelState::Idle {});
}

/// T38: the Helper's own stderr at trace holds no line text, username, IP or pin.
#[test]
fn helper_stderr_has_no_line_ip_or_pin() {
    const USER: &str = "planted-user-007";
    let fake = FakeDir::new(&["output", "exit=1"]);
    fake.set_output(
        b"Configured as 10.66.77.88, with SSL connected and DTLS in progress\nConnected to HTTPS on vpn-planted.example with ciphersuite x\n",
        format!("Login failed for {USER}\n{TRUST_HINT}\n    --servercert {PIN}\n").as_bytes(),
    );
    let helper = Helper::start_with_pins(&fake.pins(), &["--log-level", "trace"]);
    let (mut sub, _) = subscribe(&helper);
    let mut profile = profile_json();
    profile["username"] = serde_json::json!(USER);
    connect(
        &helper,
        &connect_with(&profile, &serde_json::json!({ "Cookie": COOKIE })),
    );
    loop {
        if matches!(event(&mut sub), TunnelState::Exited { .. }) {
            break;
        }
    }
    let text = helper.stderr_with("output_closed");
    for planted in [
        USER,
        "10.66.77.88",
        PIN,
        &PIN[11..40],
        "vpn-planted",
        "Connected to HTTPS",
        "Login failed",
        PW,
        COOKIE,
        "PLANTED",
    ] {
        assert!(!text.contains(planted), "{planted}: {text}");
    }
    assert!(text.contains("state_changed"), "{text}");
    stop(helper, &fake);
}

/// One raw frame body (the `data` value without its 4-byte length), or `None` when the
/// connection ended.
fn raw_frame(s: &mut Conn) -> Option<Vec<u8>> {
    let frame = s.read_frame()?;
    Some(frame[4..].to_vec())
}

/// T28 (AC6, §13.6): a byte dump of every frame on a subscribed and a command connection through
/// a password run that prints a planted cookie and a cookie run that uses it. The cookie is in
/// exactly one frame, a `CookieIssued` for the Profile; the Helper's stderr at trace lacks it.
#[test]
fn cookie_frame_dump() {
    const PLANTED: &str = "PLANTED-e2e-ck; F5_ST=dump";
    let fake = FakeDir::new(&["output"]);
    fake.set_output(
        format!("{PLANTED}\n").as_bytes(),
        b"Configured as 10.0.0.3, with SSL connected and DTLS in progress\n",
    );
    let helper = Helper::start_with_pins(&fake.pins(), &["--log-level", "trace"]);
    let mut sub = subscribe_raw(&helper);
    let mut bodies = vec![raw_frame(&mut sub).unwrap()];
    let mut cmd = helper.session();
    send_raw(&mut cmd, &frame(common::connect_body(PW).as_bytes()));
    bodies.push(raw_frame(&mut cmd).unwrap());
    let (mut cookie_seen, mut connected_seen) = (false, false);
    while !(cookie_seen && connected_seen) {
        let body = raw_frame(&mut sub).unwrap();
        match decode_reply(&body).unwrap() {
            Reply::CookieIssued { .. } => cookie_seen = true,
            Reply::StateChanged {
                state: TunnelState::Connected { .. },
            } => connected_seen = true,
            _ => {}
        }
        bodies.push(body);
    }
    send(&mut cmd, &Request::Disconnect {});
    bodies.push(raw_frame(&mut cmd).unwrap());
    fake.set_output(b"", b"");
    send_raw(&mut cmd, &frame(cookie_body(PLANTED).as_bytes()));
    bodies.push(raw_frame(&mut cmd).unwrap());
    let end = Instant::now() + WAIT;
    while !(fake.spawned().len() == 2 && fake.spawned().iter().all(|p| fake.has(*p, "ready"))) {
        assert!(Instant::now() < end, "the cookie run never started");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    send(&mut cmd, &Request::Status {});
    bodies.push(raw_frame(&mut cmd).unwrap());
    send(&mut cmd, &Request::Disconnect {});
    bodies.push(raw_frame(&mut cmd).unwrap());
    let text = helper.stderr_with("cookie_sent");
    stop(helper, &fake);
    while let Some(body) = raw_frame(&mut sub) {
        bodies.push(body);
    }
    let with: Vec<Reply> = bodies
        .iter()
        .filter(|b| String::from_utf8_lossy(b).contains(PLANTED))
        .map(|b| decode_reply(b).unwrap())
        .collect();
    assert_eq!(with.len(), 1, "{with:?}");
    let Reply::CookieIssued { profile_id, cookie } = &with[0] else {
        panic!("not CookieIssued: {:?}", with[0]);
    };
    assert_eq!(*profile_id, id());
    assert_eq!(secrecy_expose(cookie), PLANTED);
    assert!(bodies.len() >= 9, "{}", bodies.len());
    assert!(text.contains("event=\"cookie_sent\""), "{text}");
    assert!(
        !text.contains("PLANTED") && !text.contains("F5_ST"),
        "{text}"
    );
    let runs = fake.spawned();
    assert_eq!(runs.len(), 2);
    let cookie_run = runs
        .iter()
        .copied()
        .find(|p| fake.record(*p).stdin == format!("{PLANTED}\n").into_bytes())
        .expect("the cookie run");
    for p in runs {
        let r = fake.record(p);
        for t in r.argv.iter().chain(&r.env) {
            assert!(!t.to_string_lossy().contains("PLANTED"), "{t:?}");
        }
    }
    assert!(
        fake.record(cookie_run)
            .argv
            .iter()
            .any(|a| a == "--cookie-on-stdin")
    );
}

fn secrecy_expose(c: &ocui_core::credentials::SessionCookie) -> &str {
    ocui_core::redact::ExposeSecret::expose_secret(c)
}
