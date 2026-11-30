//! `ProvideOtp` and `OtpRequested` through the real Helper binary and a fake openconnect (task 018
//! T46e, T47e).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use common::{
    Helper, PROFILE_ID, WAIT, assert_eof, connect_body, frame, my_uid, read_reply, send, send_raw,
};
use ocui_core::ipc::{
    IpcError, MAX_FRAME_LEN, PROTOCOL_VERSION, Reply, Request, TunnelError, TunnelState, encode,
};
use ocui_core::profile::ProfileId;
use ocui_test_support::fake::FakeDir;

const PW: &str = "PLANTED-e2e-pw-018";
const CODE: &str = "PLANTED-e2e-otp-018";

fn id() -> ProfileId {
    ProfileId::parse(PROFILE_ID).unwrap()
}

fn otp_body(code: &str) -> String {
    format!(r#"{{"type":"ProvideOtp","code":"{code}"}}"#)
}

fn call(s: &mut UnixStream, body: &str) -> Option<Reply> {
    send_raw(s, &frame(body.as_bytes()));
    read_reply(s)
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

fn wait_has(fake: &FakeDir, pid: u32, name: &str) {
    let end = Instant::now() + WAIT;
    while !fake.has(pid, name) {
        assert!(Instant::now() < end, "never {name}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// T47e: subscribe, connect, the `OtpRequested` frame, `ProvideOtp` → `Connecting`, the code on
/// the fake's stdin, then `Connected`.
#[test]
fn otp_round_trip() {
    let fake = FakeDir::new(&["prompt", "output"]);
    fake.set_prompts(&[b"Verification code: "]);
    fake.set_output(b"", b"Configured as 10.0.0.5, with SSL connected\n");
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut sub = helper.session();
    send(&mut sub, &Request::Subscribe {});
    assert_eq!(
        read_reply(&mut sub),
        Some(Reply::StateChanged {
            state: TunnelState::Idle {}
        })
    );
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, &connect_body(PW)),
        Some(Reply::Connecting { profile_id: id() })
    );
    let pid = fake.wait_for("ready");
    loop {
        match read_reply(&mut sub) {
            Some(Reply::StateChanged {
                state: TunnelState::Connecting { .. },
            }) => {}
            Some(Reply::OtpRequested { profile_id, label }) => {
                assert_eq!(profile_id, id());
                assert_eq!(label.as_str(), "Verification code: ");
                break;
            }
            other => panic!("before the request: {other:?}"),
        }
    }
    assert_eq!(
        read_reply(&mut sub),
        Some(Reply::StateChanged {
            state: TunnelState::AwaitingOtp { profile_id: id() }
        })
    );
    assert_eq!(
        call(&mut s, &otp_body(CODE)),
        Some(Reply::Connecting { profile_id: id() })
    );
    wait_has(&fake, pid, "stdin-eof");
    assert_eq!(
        fake.record(pid).stdin,
        format!("{PW}\n{CODE}\n").into_bytes()
    );
    assert_eq!(
        read_reply(&mut sub),
        Some(Reply::StateChanged {
            state: TunnelState::Connecting { profile_id: id() }
        })
    );
    assert!(matches!(
        read_reply(&mut sub),
        Some(Reply::StateChanged {
            state: TunnelState::Connected { .. }
        })
    ));
    assert!(!helper.stderr().contains(CODE));
    stop(helper, &fake);
}

/// T46e (G5, _Helper command set_): `ProvideOtp` refused before `Hello`, with an extra field,
/// with each bad code, oversize, under another protocol version and from another UID; outside
/// `AwaitingOtp` it is `NotAwaitingOtp` on an open connection. Nothing reaches the fake.
#[test]
fn provide_otp_hostile_frames() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    // Before Hello.
    let mut s = helper.connect();
    assert_eq!(
        call(&mut s, &otp_body("123456")),
        Some(Reply::Error {
            code: IpcError::OutOfOrder
        })
    );
    assert_eof(&mut s);
    // Malformed shapes.
    let a65 = "a".repeat(65);
    let malformed = [
        r#"{"type":"ProvideOtp","code":"123456","field":"x"}"#.to_owned(),
        r#"{"type":"ProvideOtp","code":"123456","stdin":"x"}"#.to_owned(),
        r#"{"type":"ProvideOtp"}"#.to_owned(),
        otp_body(""),
        otp_body(&a65),
        otp_body("12 34"),
        otp_body("12\\r"),
        otp_body("12\\n"),
        otp_body("12\\u0000"),
        otp_body("12\\u00e9"),
    ];
    for body in malformed {
        let mut s = helper.session();
        assert_eq!(
            call(&mut s, &body),
            Some(Reply::Error {
                code: IpcError::Malformed
            }),
            "{body}"
        );
        assert_eof(&mut s);
    }
    // Oversize.
    let mut s = helper.session();
    send_raw(&mut s, &(MAX_FRAME_LEN + 1).to_be_bytes());
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::FrameTooLarge
        })
    );
    assert_eof(&mut s);
    // Another protocol version.
    let mut s = helper.connect();
    send(
        &mut s,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION + 1,
        },
    );
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::UnsupportedVersion
        })
    );
    assert_eof(&mut s);
    // Outside AwaitingOtp: refused, the connection stays open.
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, &otp_body("123456")),
        Some(Reply::Refused {
            error: TunnelError::NotAwaitingOtp
        })
    );
    assert!(matches!(
        call(&mut s, r#"{"type":"Status"}"#),
        Some(Reply::Status { .. })
    ));
    assert_eq!(fake.spawned(), Vec::<u32>::new());
    stop(helper, &fake);

    // Another UID: refused before anything is read.
    let fake = FakeDir::new(&[]);
    let other = (my_uid() + 1).to_string();
    let pins = fake.pins();
    let helper = Helper::start_raw(&[
        "--allowed-uid",
        &other,
        "--test-openconnect-dir",
        pins.to_str().unwrap(),
    ]);
    let mut s = helper.connect();
    let hello = encode(&Request::Hello {
        protocol_version: PROTOCOL_VERSION,
    })
    .unwrap();
    send_raw(
        &mut s,
        &[hello, frame(otp_body("123456").as_bytes())].concat(),
    );
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::PeerRejected
        })
    );
    assert_eof(&mut s);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}
