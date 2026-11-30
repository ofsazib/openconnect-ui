//! `Subscribe` through the real Helper and a fake openconnect (task 007 T32–T35, T37, T38; task
//! 008 T28). Task 007's tests that print `Configured as` on stdout run a cookie `Connect`, the run
//! whose output uses 007's table; a password run (`--printcookie`) has progress on stderr.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Barrier};
use std::time::Instant;

use common::{
    Helper, PROFILE_ID, WAIT, assert_eof, connect_with, cookie_body, frame, profile_json,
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
fn subscribe_raw(helper: &Helper) -> UnixStream {
    let mut s = helper.session();
    send(&mut s, &Request::Subscribe {});
    s
}

/// A subscribed connection and its first state.
fn subscribe(helper: &Helper) -> (UnixStream, TunnelState) {
    let mut s = subscribe_raw(helper);
    let first = event(&mut s);
    (s, first)
}

/// The next `StateChanged` on `s`.
fn event(s: &mut UnixStream) -> TunnelState {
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

fn stop(mut helper: Helper, fake: &FakeDir) {
    helper.signal(nix::sys::signal::Signal::SIGTERM);
    assert_eq!(helper.wait().code(), Some(0));
    for pid in fake.spawned() {
        assert!(!alive(pid), "child {pid} outlived its test");
    }
}

fn many_lines(n: usize) -> Vec<u8> {
    (1..=n)
        .flat_map(|i| {
            format!("Configured as 10.1.{}.{}, with SSL\n", i / 256, i % 256).into_bytes()
        })
        .collect()
}

/// Every byte up to EOF (a reset after the bytes counts as EOF).
fn read_to_eof(s: &mut UnixStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match s.read(&mut buf) {
            Ok(0) => return bytes,
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => return bytes,
            Err(e) => panic!("read failed: {e}"),
        }
    }
}

/// The whole frames in `bytes`, in order; a cut last frame is dropped.
fn whole_frames(mut bytes: &[u8]) -> Vec<Reply> {
    let mut replies = Vec::new();
    while let Some((header, rest)) = bytes.split_first_chunk::<4>() {
        let len = usize::try_from(u32::from_be_bytes(*header)).unwrap();
        let Some(body) = rest.get(..len) else { break };
        replies.push(decode_reply(body).unwrap());
        bytes = &rest[len..];
    }
    replies
}

fn ip_of(state: &TunnelState) -> String {
    match state {
        TunnelState::Connected { ip, .. } => ip.to_string(),
        other => panic!("not connected: {other:?}"),
    }
}

/// T32: the current state first, then every change in order; `Status` matches.
#[test]
fn scripted_sequence_over_the_socket() {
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

/// T34: a subscriber that stops reading gets a prefix of the events, then `Lagged`; the others get
/// every event and `Status` answers meanwhile.
#[test]
fn slow_subscriber_lags_others_get_everything() {
    const N: usize = 1000;
    let fake = FakeDir::new(&["output-gate", "output-paced"]);
    fake.set_output(&many_lines(N), b"");
    let helper = Helper::start_with_pins(&fake.pins(), &["--read-timeout-ms", "30000"]);
    let (mut slow, first) = subscribe(&helper);
    assert_eq!(first, TunnelState::Idle {});
    let (mut reader, _) = subscribe(&helper);
    connect(&helper, &cookie_body(COOKIE));
    let _ = fake.wait_for("ready");
    fake.open_output_gate();
    assert_eq!(event(&mut reader), connecting());
    let mut all = Vec::new();
    for _ in 0..N {
        all.push(ip_of(&event(&mut reader)));
    }
    let want: Vec<String> = (1..=N)
        .map(|i| format!("10.1.{}.{}", i / 256, i % 256))
        .collect();
    assert_eq!(all, want);
    assert_eq!(ip_of(&status(&helper)), want[N - 1]);
    assert_eq!(event(&mut slow), connecting());
    let mut prefix = Vec::new();
    loop {
        match read_reply(&mut slow) {
            Some(Reply::StateChanged { state }) => prefix.push(ip_of(&state)),
            Some(Reply::Error {
                code: IpcError::Lagged,
            }) => break,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eof(&mut slow);
    assert!(prefix.len() < N, "{}", prefix.len());
    assert_eq!(prefix[..], want[..prefix.len()]);
    stop(helper, &fake);
}

/// T35: subscribers that never read are closed after the write deadline, freeing their slots.
#[test]
fn never_reading_subscribers_are_closed_after_the_deadline() {
    let fake = FakeDir::new(&["output-gate", "output-paced"]);
    fake.set_output(&many_lines(1000), b"");
    let helper = Helper::start_with_pins(&fake.pins(), &["--read-timeout-ms", "500"]);
    // Each stuck stream reads its first event (so its slot is taken), then never reads again.
    let stuck: Vec<UnixStream> = (0..MAX_SUBSCRIBERS).map(|_| subscribe(&helper).0).collect();
    let mut fifth = subscribe_raw(&helper);
    assert_eq!(
        read_reply(&mut fifth),
        Some(Reply::Error {
            code: IpcError::TooManySubscribers
        })
    );
    connect(&helper, &cookie_body(COOKIE));
    let _ = fake.wait_for("ready");
    fake.open_output_gate();
    let end = Instant::now() + WAIT * 3;
    loop {
        let mut s = subscribe_raw(&helper);
        if let Some(Reply::StateChanged { .. }) = read_reply(&mut s) {
            break;
        }
        assert!(Instant::now() < end, "stuck subscribers were never closed");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    helper.stderr_with("subscriber_write_failed");
    drop(stuck);
    stop(helper, &fake);
}

/// T43 (r1 F1): with three subscribers that never read and one that does, the reader gets every
/// event in order, `Status` answers on another connection meanwhile, and the stuck ones are
/// closed (whatever they had buffered, then EOF).
#[test]
fn never_reading_subscribers_leave_the_reader_every_event() {
    const N: usize = 1000;
    let fake = FakeDir::new(&["output-gate", "output-paced"]);
    fake.set_output(&many_lines(N), b"");
    let helper = Helper::start_with_pins(&fake.pins(), &["--read-timeout-ms", "500"]);
    // Each stuck stream reads its first event, then reads nothing until the end of the test.
    let mut stuck: Vec<UnixStream> = (0..MAX_SUBSCRIBERS - 1)
        .map(|_| subscribe(&helper).0)
        .collect();
    let (mut reader, first) = subscribe(&helper);
    assert_eq!(first, TunnelState::Idle {});
    connect(&helper, &cookie_body(COOKIE));
    let _ = fake.wait_for("ready");
    fake.open_output_gate();
    assert_eq!(event(&mut reader), connecting());
    let want: Vec<String> = (1..=N)
        .map(|i| format!("10.1.{}.{}", i / 256, i % 256))
        .collect();
    let mut all = Vec::new();
    for i in 0..N {
        all.push(ip_of(&event(&mut reader)));
        if i == N / 2 {
            let mid = ip_of(&status(&helper));
            assert!(want.contains(&mid), "{mid}");
        }
    }
    assert_eq!(all, want);
    assert_eq!(ip_of(&status(&helper)), want[N - 1]);
    helper.stderr_with("subscriber_write_failed");
    for s in &mut stuck {
        // Read to EOF (a read that never ends fails at `WAIT`): the Helper closed the stream.
        // Its last frame may be cut where the write deadline stopped it.
        let replies = whole_frames(&read_to_eof(s));
        assert_eq!(
            replies.first(),
            Some(&Reply::StateChanged {
                state: connecting()
            })
        );
        let mut prefix = Vec::new();
        for (i, r) in replies.iter().enumerate().skip(1) {
            match r {
                Reply::StateChanged { state } => prefix.push(ip_of(state)),
                Reply::Error {
                    code: IpcError::Lagged,
                } => assert_eq!(i, replies.len() - 1, "a frame after Lagged"),
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(prefix.len() < N, "{}", prefix.len());
        assert_eq!(prefix[..], want[..prefix.len()]);
    }
    stop(helper, &fake);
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
    stop(helper, &fake);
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

/// One raw frame body, or `None` at EOF.
fn raw_frame(s: &mut UnixStream) -> Option<Vec<u8>> {
    let mut header = [0u8; 4];
    s.read_exact(&mut header).ok()?;
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).unwrap()];
    s.read_exact(&mut body).unwrap();
    Some(body)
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
