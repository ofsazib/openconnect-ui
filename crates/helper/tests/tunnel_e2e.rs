//! The real Helper with a fake openconnect (debug-build `--test-openconnect-dir`): task 006
//! T41–T51, T54; task 014 `Suspend` / `Kick` (end of the file). Every refusal is checked with "nothing spawned" from the fake's records.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

use common::{
    Helper, PROFILE_ID, WAIT, assert_eof, connect_body, connect_with, cookie_body, frame, my_uid,
    profile_json, read_reply, send, send_raw,
};
use ocui_core::ipc::{
    IpcError, MAX_FRAME_LEN, PROTOCOL_VERSION, Reply, Request, Teardown, TunnelError, TunnelState,
    UnavailableReason, decode_reply, encode,
};
use ocui_core::profile::ProfileId;
use ocui_test_support::fake::FakeDir;
use serde_json::json;

const PW: &str = "PLANTED-e2e-pw-006";

fn id() -> ProfileId {
    ProfileId::parse(PROFILE_ID).unwrap()
}

fn connecting() -> Reply {
    Reply::Connecting { profile_id: id() }
}

fn call(s: &mut std::os::unix::net::UnixStream, body: &str) -> Option<Reply> {
    send_raw(s, &frame(body.as_bytes()));
    read_reply(s)
}

fn status(s: &mut std::os::unix::net::UnixStream) -> TunnelState {
    match call(s, r#"{"type":"Status"}"#) {
        Some(Reply::Status { state, .. }) => state,
        other => panic!("not a status: {other:?}"),
    }
}

fn alive(pid: u32) -> bool {
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
        None,
    )
    .is_ok()
}

/// Ends a test that spawned a child: SIGTERM to the Helper (which tears its Tunnel down), exit 0,
/// and no child this test spawned is still alive, so none outlives it.
fn stop(mut helper: Helper, fake: &FakeDir) {
    helper.signal(nix::sys::signal::Signal::SIGTERM);
    assert_eq!(helper.wait().code(), Some(0));
    for pid in fake.spawned() {
        assert!(!alive(pid), "child {pid} outlived its test");
    }
}

/// The §8b Guard 1 shapes (the same names as `ocui-core`'s T04 list) as raw bodies.
fn refused_shapes() -> Vec<(&'static str, String)> {
    let p = profile_json();
    let pw = json!({"Password": "pw"});
    let with = |key: &str, v: serde_json::Value| {
        let mut p = profile_json();
        p[key] = v;
        connect_with(&p, &json!({"Password": "pw"}))
    };
    let mut long_lf = "a".repeat(2048);
    long_lf.replace_range(1000..1001, "\n");
    vec![
        (
            "extra args",
            format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"args":["-x"]}}"#),
        ),
        (
            "extra binary",
            format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"binary":"/bin/sh"}}"#),
        ),
        (
            "extra script",
            format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"script":"/tmp/x"}}"#),
        ),
        ("profile extra script", with("script", json!("/tmp/x"))),
        ("protocol openvpn", with("protocol", json!("openvpn"))),
        (
            "server url -s /tmp/x",
            with("server_url", json!("-s /tmp/x")),
        ),
        ("username --script=x", with("username", json!("--script=x"))),
        ("username with LF", with("username", json!("a\nb"))),
        (
            "2 KiB password with LF",
            connect_with(&p, &json!({ "Password": long_lf })),
        ),
        (
            "password LF",
            connect_with(&p, &json!({"Password": "a\nb"})),
        ),
        ("secret empty", connect_with(&p, &json!({}))),
        (
            "secret empty password",
            connect_with(&p, &json!({"Password": ""})),
        ),
        // Task 008 accepts `{"Cookie": <value>}`; a value its rule refuses stays refused.
        (
            "secret Cookie refused by the cookie rule",
            connect_with(&p, &json!({"Cookie": " x"})),
        ),
        (
            "missing secret",
            format!(r#"{{"type":"Connect","profile":{p}}}"#),
        ),
        (
            "duplicate username",
            format!(
                r#"{{"type":"Connect","profile":{{"id":"{PROFILE_ID}","name":"W","server_url":"h","protocol":"anyconnect","username":"alice","username":"--script=x"}},"secret":{pw}}}"#
            ),
        ),
        (
            "duplicate secret",
            format!(
                r#"{{"type":"Connect","profile":{p},"secret":{pw},"secret":{{"Password":"a\nb"}}}}"#
            ),
        ),
        (
            "secret with two kinds",
            connect_with(&p, &json!({"Password": "x", "Cookie": "y"})),
        ),
        (
            "duplicate type",
            format!(r#"{{"type":"Connect","profile":{p},"secret":{pw},"type":"Exec"}}"#),
        ),
        (
            "type not first",
            format!(r#"{{"profile":{p},"secret":{pw},"type":"Connect"}}"#),
        ),
        (
            "Disconnect with a path",
            r#"{"type":"Disconnect","path":"/bin/sh"}"#.to_owned(),
        ),
    ]
}

/// T41.
#[test]
fn each_refused_connect_shape_is_malformed_and_spawns_nothing() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    for (name, body) in refused_shapes() {
        let mut s = helper.session();
        assert_eq!(
            call(&mut s, &body),
            Some(Reply::Error {
                code: IpcError::Malformed
            }),
            "{name}"
        );
        assert_eof(&mut s);
    }
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, r#"{"type":"Exec"}"#),
        Some(Reply::Error {
            code: IpcError::UnknownCommand
        })
    );
    assert_eq!(fake.version_runs(), 0);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
    helper.assert_serves();
}

/// T42.
#[test]
fn valid_connect_through_the_socket() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    assert_eq!(call(&mut s, &connect_body(PW)), Some(connecting()));
    let pid = fake.wait_for("ready");
    let r = fake.record(pid);
    assert_eq!(r.stdin, format!("{PW}\n").into_bytes());
    assert_eq!(
        r.env_without_coverage(),
        [
            "GNUTLS_SYSTEM_PRIORITY_FILE=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/gnutls-config",
            "LC_ALL=C",
            "OCUI_DNS_MODE=server",
            "OCUI_ROUTING_MODE=server",
            "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
            "STDBUF1=L"
        ]
    );
    assert_eq!(
        r.argv,
        [
            "--protocol=anyconnect",
            "--user=alice",
            "--authgroup=Staff",
            "--passwd-on-stdin",
            "--printcookie",
            "--no-system-trust",
            "--reconnect-timeout=60",
            "--external-browser=/usr/bin/false",
            "--script=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/vpnc-wrapper",
            "--",
            "https://vpn.example.com",
        ]
    );
    assert!(r.argv.iter().all(|a| !a.to_string_lossy().contains(PW)));
    assert!(matches!(status(&mut s), TunnelState::Connecting { .. }));
    stop(helper, &fake);
}

/// T17 (task 025, AC3, AC4) and T16 (task 026, AC2, §9b 006's child-env test): for each of the
/// 3 × 3 (routing, dns) combinations the child's environment is exactly the four fixed
/// variables plus the Profile's routing and DNS `OCUI_*` (IPv6 expanded), and `--script=` is the
/// wrapper.
#[test]
fn child_env_is_fixed_plus_profile() {
    let routings: [(serde_json::Value, &[&str]); 3] = [
        (
            json!({"mode": "server", "include": [], "extra": []}),
            &["OCUI_ROUTING_MODE=server"],
        ),
        (
            json!({"mode": "server", "include": [], "extra": ["172.16.0.0/12"]}),
            &["OCUI_EXTRA_0=172.16.0.0/12", "OCUI_ROUTING_MODE=server"],
        ),
        (
            json!({"mode": "only", "include": ["10.0.0.0/8", "2001:db8::/32"], "extra": ["192.168.1.0/24"]}),
            &[
                "OCUI_EXTRA_0=192.168.1.0/24",
                "OCUI_INCLUDE_0=10.0.0.0/8",
                "OCUI_INCLUDE_1=2001:0db8:0000:0000:0000:0000:0000:0000/32",
                "OCUI_ROUTING_MODE=only",
            ],
        ),
    ];
    let dnses: [(serde_json::Value, &[&str]); 3] = [
        (
            json!({"mode": "server", "servers": [], "search_domains": []}),
            &["OCUI_DNS_MODE=server"],
        ),
        (
            json!({"mode": "custom", "servers": ["9.9.9.9"], "search_domains": []}),
            &["OCUI_DNS_0=9.9.9.9", "OCUI_DNS_MODE=custom"],
        ),
        (
            json!({"mode": "custom", "servers": ["9.9.9.9", "2620:fe::fe"], "search_domains": ["corp.example", "Eng.Corp.Example"]}),
            &[
                "OCUI_DNS_0=9.9.9.9",
                "OCUI_DNS_1=2620:00fe:0000:0000:0000:0000:0000:00fe",
                "OCUI_DNS_MODE=custom",
                "OCUI_SEARCH_0=corp.example",
                "OCUI_SEARCH_1=eng.corp.example",
            ],
        ),
    ];
    for (routing, r_vars) in &routings {
        for (dns, d_vars) in &dnses {
            let fake = FakeDir::new(&[]);
            let helper = Helper::start_with_pins(&fake.pins(), &[]);
            let mut p = common::profile_json();
            p["routing"] = routing.clone();
            p["dns"] = dns.clone();
            let mut s = helper.session();
            assert_eq!(
                call(&mut s, &connect_with(&p, &json!({ "Password": PW }))),
                Some(connecting()),
                "{routing} {dns}"
            );
            let pid = fake.wait_for("ready");
            let r = fake.record(pid);
            let mut want: Vec<std::ffi::OsString> = [
                "GNUTLS_SYSTEM_PRIORITY_FILE=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/gnutls-config",
                "LC_ALL=C",
                "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
                "STDBUF1=L",
            ]
            .iter()
            .chain(r_vars.iter())
            .chain(d_vars.iter())
            .map(std::ffi::OsString::from)
            .collect();
            want.sort();
            let mut got = r.env_without_coverage();
            got.sort();
            assert_eq!(got, want, "{routing} {dns}");
            let scripts: Vec<_> = r
                .argv
                .iter()
                .filter(|a| a.to_string_lossy().starts_with("--script="))
                .collect();
            assert_eq!(
                scripts,
                [&std::ffi::OsString::from(
                    "--script=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/vpnc-wrapper"
                )],
                "{routing} {dns}"
            );
            stop(helper, &fake);
        }
    }
}

/// T8 (task 005.01): a `--version` that takes 7 s (past the 5 s production deadline) still
/// connects through `Helper::start_with_pins`, whose test deadline is 60 s. Red without that
/// deadline: `Refused { OpenconnectUnavailable { VersionTimeout } }`. The reply wait is 90 s, past
/// the 60 s deadline, so this test adds no load-sensitive wait of its own.
#[test]
fn slow_version_within_test_deadline_connects() {
    let fake = FakeDir::new(&["version-slow"]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    s.set_read_timeout(Some(Duration::from_secs(90))).unwrap();
    assert_eq!(call(&mut s, &connect_body(PW)), Some(connecting()));
    s.set_read_timeout(Some(WAIT)).unwrap();
    let _ = fake.wait_for("ready");
    assert_eq!(fake.version_runs(), 1);
    assert_eq!(fake.spawned().len(), 1);
    stop(helper, &fake);
}

/// T43: 10 overlapping `Connect`s: 9 refused while verify is held, then one `Connecting`.
#[test]
fn ten_concurrent_connects_spawn_once() {
    let fake = FakeDir::new(&["version-gate"]);
    let helper = Arc::new(Helper::start_with_pins(&fake.pins(), &[]));
    let barrier = Arc::new(Barrier::new(10));
    let (tx, rx) = mpsc::channel();
    let mut threads = Vec::new();
    for _ in 0..10 {
        let mut s = helper.session();
        let barrier = Arc::clone(&barrier);
        let tx = tx.clone();
        threads.push(std::thread::spawn(move || {
            barrier.wait();
            let reply = call(&mut s, &connect_body(PW));
            tx.send(reply).unwrap();
            s
        }));
    }
    let mut first_nine = Vec::new();
    for _ in 0..9 {
        first_nine.push(rx.recv_timeout(WAIT).unwrap());
    }
    let end = std::time::Instant::now() + WAIT;
    while fake.version_runs() == 0 {
        assert!(std::time::Instant::now() < end, "--version never ran");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The tenth Connect is still held in verify (the gate is closed): the nine overlapped it.
    assert!(
        rx.try_recv().is_err(),
        "the held Connect answered before the gate opened"
    );
    assert_eq!(fake.version_runs(), 1);
    assert!(
        first_nine.iter().all(|r| *r
            == Some(Reply::Refused {
                error: TunnelError::AlreadyConnected
            })),
        "{first_nine:?}"
    );
    fake.open_gate();
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Some(connecting()));
    let _ = fake.wait_for("ready");
    assert_eq!(fake.spawned().len(), 1);
    assert_eq!(fake.version_runs(), 1);
    for t in threads {
        t.join().unwrap();
    }
    stop(Arc::try_unwrap(helper).ok().unwrap(), &fake);
}

/// T44: `Disconnect` from B while A's `Connect` is pending.
#[test]
fn disconnect_while_connect_pending() {
    let fake = FakeDir::new(&["version-gate"]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut a = helper.session();
    let mut b = helper.session();
    send_raw(&mut a, &frame(connect_body(PW).as_bytes()));
    while fake.version_runs() == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    send(&mut b, &Request::Disconnect {});
    assert_eq!(
        status(&mut helper.session()),
        TunnelState::Connecting { profile_id: id() }
    );
    fake.open_gate();
    assert_eq!(read_reply(&mut a), Some(connecting()));
    assert_eq!(
        read_reply(&mut b),
        Some(Reply::Disconnected {
            how: Teardown::Clean
        })
    );
    assert_eq!(status(&mut a), TunnelState::Idle {});
    stop(helper, &fake);
}

/// Reads one reply frame from any reader.
fn read_frame(r: &mut impl Read) -> Reply {
    let mut header = [0u8; 4];
    r.read_exact(&mut header).unwrap();
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).unwrap()];
    r.read_exact(&mut body).unwrap();
    decode_reply(&body).unwrap()
}

/// T45 (a): the client closing its socket leaves the Tunnel running; a new client sees it.
#[test]
fn client_close_leaves_tunnel_running() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    assert_eq!(call(&mut s, &connect_body(PW)), Some(connecting()));
    let pid = fake.wait_for("ready");
    drop(s);
    let TunnelState::Connecting { profile_id } = status(&mut helper.session()) else {
        panic!("not running after close")
    };
    assert_eq!(profile_id, id());
    assert!(alive(pid));
    assert_eq!(fake.record(pid).signals, "");
    stop(helper, &fake);
}

/// T45 (b): a client process killed with SIGKILL right after `Connecting` leaves the child running.
#[test]
fn killed_client_after_connecting_leaves_tunnel_running() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut nc = Command::new("/usr/bin/nc")
        .arg("-U")
        .arg(&helper.socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = nc.stdin.take().unwrap();
    let mut output = nc.stdout.take().unwrap();
    input
        .write_all(
            &encode(&Request::Hello {
                protocol_version: PROTOCOL_VERSION,
            })
            .unwrap(),
        )
        .unwrap();
    input
        .write_all(&frame(connect_body(PW).as_bytes()))
        .unwrap();
    input.flush().unwrap();
    assert_eq!(
        read_frame(&mut output),
        Reply::Hello {
            protocol_version: PROTOCOL_VERSION
        }
    );
    assert_eq!(read_frame(&mut output), connecting());
    nc.kill().unwrap();
    let _ = nc.wait();
    let pid = fake.wait_for("ready");
    assert!(alive(pid));
    assert_eq!(fake.record(pid).signals, "");
    let TunnelState::Connecting { profile_id } = status(&mut helper.session()) else {
        panic!("not running after the client was killed")
    };
    assert_eq!(profile_id, id());
    stop(helper, &fake);
}

/// T46, T47: SIGTERM / SIGINT to the Helper tears the Tunnel down before exit 0; the planted
/// password is nowhere in the Helper's output.
#[test]
fn sigterm_tears_down_before_exit_0() {
    for sig in [
        nix::sys::signal::Signal::SIGTERM,
        nix::sys::signal::Signal::SIGINT,
    ] {
        let fake = FakeDir::new(&["slow-int"]);
        let mut helper = Helper::start_with_pins(&fake.pins(), &["--log-level", "trace"]);
        let mut s = helper.session();
        assert_eq!(call(&mut s, &connect_body(PW)), Some(connecting()));
        let pid = fake.wait_for("ready");
        helper.signal(sig);
        let status = helper.wait();
        assert_eq!(status.code(), Some(0), "{sig}");
        assert!(!alive(pid), "{sig}: the fake outlived the Helper");
        assert_eq!(fake.record(pid).signals, "INT\n", "{sig}");
        assert!(!helper.socket.exists(), "{sig}");
        let log = helper.stderr_with("stopped");
        assert!(log.contains("tunnel_started"), "{log}");
        assert!(log.contains("teardown_signal"), "{log}");
        assert!(!log.contains(PW), "{log}");
        assert!(!log.contains("PLANTED"), "{log}");
    }
}

/// T48: a `Connect` frame of exactly 64 KiB is served; one byte more is refused.
#[test]
fn connect_frame_at_64k_is_accepted() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let max = usize::try_from(MAX_FRAME_LEN).unwrap();
    let profile = json!({
        "id": PROFILE_ID,
        "name": "n".repeat(64),
        "server_url": format!("https://h.example/{}", "a".repeat(2048 - 18)),
        "protocol": "anyconnect",
        "username": "u".repeat(256),
        "auth_group": "g".repeat(128),
        "reconnect_timeout_secs": 3600,
        "server_fingerprint": format!("pin-sha256:{}A=", &"abcdefghij".repeat(5)[..42]),
        "routing": {"mode": "server", "include": [], "extra": []},
        "dns": {"mode": "server", "servers": [], "search_domains": []},
        "kill_switch": false,
        "allow_lan": false,
    });
    let mut body = connect_with(&profile, &json!({ "Password": "p".repeat(1024) })).into_bytes();
    assert!(body.len() < max);
    let mut over = body.clone();
    body.resize(max, b' ');
    over.resize(max + 1, b' ');
    let mut s = helper.session();
    // The Helper refuses on the length prefix and closes, so the body write may break.
    let _ = s.write_all(&frame(&over));
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::FrameTooLarge
        })
    );
    assert_eq!(fake.version_runs(), 0);
    let mut s = helper.session();
    send_raw(&mut s, &frame(&body));
    assert_eq!(read_reply(&mut s), Some(connecting()));
    let pid = fake.wait_for("ready");
    assert_eq!(fake.record(pid).stdin.len(), 1025);
    stop(helper, &fake);
}

/// T49: a peer of another uid is refused for each new command, before anything is read.
#[test]
fn wrong_peer_sends_nothing_for_each_new_command() {
    let fake = FakeDir::new(&[]);
    let pins = fake.pins();
    let other = (my_uid() + 1).to_string();
    let helper = Helper::start_raw(&[
        "--allowed-uid",
        &other,
        "--test-openconnect-dir",
        pins.to_str().unwrap(),
    ]);
    for body in [
        connect_body(PW),
        r#"{"type":"Disconnect"}"#.to_owned(),
        r#"{"type":"Status"}"#.to_owned(),
        r#"{"type":"Suspend"}"#.to_owned(),
        r#"{"type":"Kick"}"#.to_owned(),
    ] {
        let mut s = helper.connect();
        let mut bytes = encode(&Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        })
        .unwrap();
        bytes.extend(frame(body.as_bytes()));
        let _ = s.write_all(&bytes);
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::PeerRejected
            })
        );
        assert_eof(&mut s);
    }
    assert_eq!(fake.version_runs(), 0);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// T50: a length prefix of `MAX + 1` before each new command's body is refused.
#[test]
fn oversize_new_commands_are_refused() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    for body in [
        connect_body(PW),
        r#"{"type":"Disconnect"}"#.to_owned(),
        r#"{"type":"Status"}"#.to_owned(),
        r#"{"type":"Suspend"}"#.to_owned(),
        r#"{"type":"Kick"}"#.to_owned(),
    ] {
        let mut s = helper.session();
        let mut bytes = (MAX_FRAME_LEN + 1).to_be_bytes().to_vec();
        bytes.extend(body.as_bytes());
        send_raw(&mut s, &bytes);
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::FrameTooLarge
            })
        );
        assert_eof(&mut s);
    }
    assert_eq!(fake.version_runs(), 0);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// T51: a version-1 client gets `UnsupportedVersion`; its `Connect` is never read.
#[test]
fn v1_client_cannot_connect() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.connect();
    let mut bytes = frame(br#"{"type":"Hello","protocol_version":1}"#);
    bytes.extend(frame(connect_body(PW).as_bytes()));
    send_raw(&mut s, &bytes);
    assert_eq!(
        read_reply(&mut s),
        Some(Reply::Error {
            code: IpcError::UnsupportedVersion
        })
    );
    assert_eof(&mut s);
    assert_eq!(fake.version_runs(), 0);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// T54: `OpenconnectUnavailable` keeps the connection open.
#[test]
fn unavailable_through_the_socket_keeps_connection() {
    let fake = FakeDir::new(&[]);
    std::fs::set_permissions(fake.openconnect(), std::fs::Permissions::from_mode(0o775)).unwrap();
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, &connect_body(PW)),
        Some(Reply::Refused {
            error: TunnelError::OpenconnectUnavailable {
                reason: UnavailableReason::CopyInvalid
            }
        })
    );
    assert_eq!(status(&mut s), TunnelState::Idle {});
    assert_eq!(fake.version_runs(), 0);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

// ---- Task 013: the fingerprint probe through the binary ----

const SERVER_PIN: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";

fn mismatch_line() -> String {
    format!(
        "None of the 1 fingerprint(s) specified via --servercert match server's certificate: {SERVER_PIN}\n"
    )
}

fn fingerprint() -> Reply {
    Reply::Fingerprint {
        pin: ocui_core::profile::Fingerprint::try_from(SERVER_PIN).unwrap(),
    }
}

/// Task 013 T34 (AC1 end to end): `ProbeFingerprint` over the socket → `Fingerprint`; the
/// Helper's log names the reply but never holds the pin.
#[test]
fn probe_through_the_binary() {
    let fake = FakeDir::new(&["output", "exit=1"]);
    fake.set_output(b"", mismatch_line().as_bytes());
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, &common::probe_with(&profile_json())),
        Some(fingerprint())
    );
    let pid = fake.spawned()[0];
    assert_eq!(fake.record(pid).stdin, b"");
    assert_eq!(status(&mut s), TunnelState::Idle {});
    let text = helper.stderr_with("fingerprint_sent");
    assert!(!text.contains(SERVER_PIN), "{text}");
    assert_eq!(fake.spawned().len(), 1);
}

/// Task 013 T29, socket level (plan review note N1): ten probes on ten real connections, released
/// by one barrier while the first probe holds the slot → nine `Busy`, then one `Fingerprint`, one
/// spawn.
#[test]
fn ten_probes_on_ten_connections() {
    let fake = FakeDir::new(&["output-gate", "exit=1"]);
    fake.set_output(b"", mismatch_line().as_bytes());
    let helper = Arc::new(Helper::start_with_pins(&fake.pins(), &[]));
    let barrier = Arc::new(Barrier::new(10));
    let (tx, rx) = mpsc::channel();
    let mut threads = Vec::new();
    for _ in 0..10 {
        let mut s = helper.session();
        let barrier = Arc::clone(&barrier);
        let tx = tx.clone();
        threads.push(std::thread::spawn(move || {
            barrier.wait();
            let reply = call(&mut s, &common::probe_with(&profile_json()));
            tx.send(reply).unwrap();
            s
        }));
    }
    let mut first_nine = Vec::new();
    for _ in 0..9 {
        first_nine.push(rx.recv_timeout(WAIT).unwrap());
    }
    assert_eq!(
        first_nine,
        vec![
            Some(Reply::Refused {
                error: TunnelError::Busy
            });
            9
        ]
    );
    let _ = fake.wait_for("ready");
    assert_eq!(fake.spawned().len(), 1);
    fake.open_output_gate();
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), Some(fingerprint()));
    for t in threads {
        drop(t.join().unwrap());
    }
    assert_eq!(fake.spawned().len(), 1);
}

// ---- Task 014: `Suspend` and `Kick` through the socket (`014-log-plan.md`) ----

const UP: &[u8] = b"Configured as 10.0.0.1, with SSL connected and DTLS in progress\n";

/// A Helper whose fake (with `modes`) runs a cookie Tunnel that reported its address.
fn connected_helper(modes: &[&str]) -> (FakeDir, Helper, u32) {
    let mut all = vec!["output"];
    all.extend_from_slice(modes);
    let fake = FakeDir::new(&all);
    fake.set_output(UP, b"");
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, &cookie_body("PLANTED-014-cookie")),
        Some(connecting())
    );
    let pid = fake.wait_for("printed");
    let end = std::time::Instant::now() + WAIT;
    while !matches!(status(&mut s), TunnelState::Connected { .. }) {
        assert!(std::time::Instant::now() < end, "never connected");
        std::thread::sleep(Duration::from_millis(10));
    }
    (fake, helper, pid)
}

/// AC1 through the socket: SIGHUP, `Suspended { Hangup }`, `Status` keeps `Suspended`.
#[test]
fn suspend_through_the_socket_hangs_up() {
    let (fake, helper, pid) = connected_helper(&["hup"]);
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, r#"{"type":"Suspend"}"#),
        Some(Reply::Suspended {
            how: ocui_core::ipc::SuspendHow::Hangup
        })
    );
    assert_eq!(fake.record(pid).signals, "HUP\n");
    for _ in 0..2 {
        assert!(matches!(status(&mut s), TunnelState::Suspended { .. }));
    }
    stop(helper, &fake);
}

/// AC4 through the socket: `Kick` → `Kicked` and the fake's SIGUSR2.
#[test]
fn kick_through_the_socket_signals_the_child() {
    let (fake, helper, pid) = connected_helper(&["usr2"]);
    let mut s = helper.session();
    assert_eq!(call(&mut s, r#"{"type":"Kick"}"#), Some(Reply::Kicked {}));
    let end = std::time::Instant::now() + WAIT;
    while fake.record(pid).signals != "USR2\n" {
        assert!(std::time::Instant::now() < end, "no USR2");
        std::thread::sleep(Duration::from_millis(10));
    }
    stop(helper, &fake);
}

/// AC8: with no Tunnel both are refused `NotConnected`, the connection stays open, nothing runs.
#[test]
fn suspend_and_kick_while_idle_are_refused() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    let mut s = helper.session();
    for body in [r#"{"type":"Suspend"}"#, r#"{"type":"Kick"}"#] {
        assert_eq!(
            call(&mut s, body),
            Some(Reply::Refused {
                error: TunnelError::NotConnected
            })
        );
    }
    assert_eq!(status(&mut s), TunnelState::Idle {});
    assert_eq!(fake.version_runs(), 0);
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// §8b G1: 100 `Kick`s over 4 connections, released together: every SIGUSR2 the fake saw has
/// its `Kicked`, the rest are `Busy`, and at least one of each.
#[test]
fn kick_flood_over_four_connections() {
    let (fake, helper, pid) = connected_helper(&["usr2"]);
    let helper = Arc::new(helper);
    let barrier = Arc::new(Barrier::new(4));
    let (tx, rx) = mpsc::channel();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (helper, barrier, tx) = (Arc::clone(&helper), Arc::clone(&barrier), tx.clone());
            std::thread::spawn(move || {
                let mut s = helper.session();
                barrier.wait();
                for _ in 0..25 {
                    tx.send(call(&mut s, r#"{"type":"Kick"}"#)).unwrap();
                }
            })
        })
        .collect();
    drop(tx);
    for t in threads {
        t.join().unwrap();
    }
    let replies: Vec<_> = rx.into_iter().collect();
    assert_eq!(replies.len(), 100);
    let kicked = replies
        .iter()
        .filter(|r| **r == Some(Reply::Kicked {}))
        .count();
    let busy = replies
        .iter()
        .filter(|r| {
            **r == Some(Reply::Refused {
                error: TunnelError::Busy,
            })
        })
        .count();
    assert_eq!(kicked + busy, 100);
    assert!(kicked >= 1 && busy >= 1, "{kicked} {busy}");
    let end = std::time::Instant::now() + WAIT;
    while fake.record(pid).signals.matches("USR2").count() != kicked {
        assert!(
            std::time::Instant::now() < end,
            "{:?}",
            fake.record(pid).signals
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let helper = Arc::try_unwrap(helper).ok().unwrap();
    stop(helper, &fake);
}

/// §8 user Disconnect during sleep handling, two real overlapping connections released
/// together: whichever the Helper takes first, the Disconnect wins (`Disconnected`), the Suspend
/// is refused `NotConnected`, and the state ends `Idle`.
#[test]
fn concurrent_suspend_and_disconnect_end_idle() {
    let (fake, helper, _) = connected_helper(&["ignore-hup"]);
    let helper = Arc::new(helper);
    let barrier = Arc::new(Barrier::new(2));
    let run = |body: &'static str| {
        let (helper, barrier) = (Arc::clone(&helper), Arc::clone(&barrier));
        std::thread::spawn(move || {
            let mut s = helper.session();
            barrier.wait();
            call(&mut s, body)
        })
    };
    let suspend = run(r#"{"type":"Suspend"}"#);
    let disconnect = run(r#"{"type":"Disconnect"}"#);
    assert_eq!(
        suspend.join().unwrap(),
        Some(Reply::Refused {
            error: TunnelError::NotConnected
        })
    );
    assert_eq!(
        disconnect.join().unwrap(),
        Some(Reply::Disconnected {
            how: Teardown::Clean
        })
    );
    let mut s = helper.session();
    assert_eq!(status(&mut s), TunnelState::Idle {});
    let helper = Arc::try_unwrap(helper).ok().unwrap();
    stop(helper, &fake);
}

/// Unknown version: a v1 `Hello`, then `Suspend` / `Kick`: `UnsupportedVersion`, closed,
/// nothing runs.
#[test]
fn unknown_version_then_new_commands_start_nothing() {
    let fake = FakeDir::new(&[]);
    let helper = Helper::start_with_pins(&fake.pins(), &[]);
    for body in [r#"{"type":"Suspend"}"#, r#"{"type":"Kick"}"#] {
        let mut s = helper.connect();
        let mut bytes = frame(br#"{"type":"Hello","protocol_version":1}"#);
        bytes.extend(frame(body.as_bytes()));
        send_raw(&mut s, &bytes);
        assert_eq!(
            read_reply(&mut s),
            Some(Reply::Error {
                code: IpcError::UnsupportedVersion
            })
        );
        assert_eof(&mut s);
    }
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

/// T31 (task 031, AC4 / §8b through the full app): a copy with a flipped byte, an extra dylib, a
/// file replaced by a symlink (to identical bytes) or a listed file missing gets
/// `Refused{OpenconnectUnavailable{CopyInvalid}}`; nothing is spawned and `--version` never runs.
#[test]
fn hostile_copy_shapes_are_refused_through_the_socket() {
    type Plant = fn(&FakeDir);
    let rows: [(&str, Plant); 5] = [
        ("flipped byte in bin/openconnect", |f| {
            f.flip_byte("bin/openconnect");
        }),
        ("flipped byte in etc/vpnc-wrapper", |f| {
            f.flip_byte("etc/vpnc-wrapper");
        }),
        ("extra dylib", |f| {
            f.plant("lib/extra.dylib", b"planted", 0o644);
        }),
        ("symlink to identical bytes", |f| {
            let script = f.pins().join("etc/vpnc-script");
            let same = f.root().join("same-script");
            std::fs::copy(&script, &same).unwrap();
            std::fs::remove_file(&script).unwrap();
            std::os::unix::fs::symlink(&same, &script).unwrap();
        }),
        ("listed file missing", |f| {
            std::fs::remove_file(f.pins().join("etc/vpnc-wrapper")).unwrap();
        }),
    ];
    for (name, plant) in rows {
        let fake = FakeDir::new(&[]);
        plant(&fake);
        let helper = Helper::start_with_pins(&fake.pins(), &[]);
        let mut s = helper.session();
        assert_eq!(
            call(&mut s, &connect_body(PW)),
            Some(Reply::Refused {
                error: TunnelError::OpenconnectUnavailable {
                    reason: UnavailableReason::CopyInvalid
                }
            }),
            "{name}"
        );
        assert_eq!(status(&mut s), TunnelState::Idle {}, "{name}");
        assert_eq!(fake.version_runs(), 0, "{name}");
        assert_eq!(fake.spawned(), Vec::<u32>::new(), "{name}");
    }
}

/// T32 (task 031, §8b `DYLD_*`): a Helper started with `DYLD_INSERT_LIBRARIES`,
/// `DYLD_LIBRARY_PATH` and `DYLD_FALLBACK_LIBRARY_PATH` in its environment passes none of them to
/// openconnect (the Connect run's recorded environment).
/// The TLS variables T5 (task 031.02) sets in the Helper's own environment: gnutls' and
/// OpenSSL-style names, and two names defined here.
const TLS_ENV: [(&str, &str); 8] = [
    ("GNUTLS_SYSTEM_PRIORITY_FILE", "/tmp/ocui-evil.conf"),
    ("GNUTLS_SYSTEM_PRIORITY_FAIL_ON_INVALID", "1"),
    ("GNUTLS_DEBUG_LEVEL", "9"),
    ("SSL_CERT_FILE", "/tmp/ocui-ca.pem"),
    ("SSL_CERT_DIR", "/tmp"),
    ("SSLKEYLOGFILE", "/tmp/ocui-keys"),
    ("GNUTLS_OCUI_T5", "1"),
    ("SSL_OCUI_T5", "1"),
];

/// A Helper on its own socket whose environment holds [`TLS_ENV`].
fn helper_with_tls_env(fake: &FakeDir) -> Helper {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let uid = common::my_uid().to_string();
    let mut cmd = Command::new(common::helper_bin());
    cmd.arg("--socket")
        .arg(&socket)
        .args(["--allowed-uid", &uid])
        .arg("--test-openconnect-dir")
        .arg(fake.pins())
        .args([
            "--test-version-deadline-secs",
            common::NO_LOAD_DEADLINE_SECS,
        ])
        .envs(TLS_ENV)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Helper::from_command(dir, socket, cmd)
}

/// The child's one `GNUTLS_*` entry is the copy's priority file and it has no `SSL*` entry.
fn assert_tls_env(env: &[std::ffi::OsString], what: &str) {
    let env: Vec<String> = env
        .iter()
        .map(|e| e.to_string_lossy().into_owned())
        .collect();
    let gnutls: Vec<&String> = env.iter().filter(|e| e.starts_with("GNUTLS_")).collect();
    assert_eq!(
        gnutls,
        [
            "GNUTLS_SYSTEM_PRIORITY_FILE=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/gnutls-config"
        ],
        "{what}"
    );
    assert!(env.iter().all(|e| !e.starts_with("SSL")), "{what}: {env:?}");
}

/// T5 (task 031.02, AC2, §8b shape 3, full app): the TLS variables of the Helper's own
/// environment reach neither a `Connect`'s nor a `ProbeFingerprint`'s openconnect.
#[test]
fn tls_env_not_passed() {
    let fake = FakeDir::new(&[]);
    let helper = helper_with_tls_env(&fake);
    let mut s = helper.session();
    assert_eq!(call(&mut s, &connect_body(PW)), Some(connecting()));
    let pid = fake.wait_for("ready");
    assert_tls_env(&fake.record(pid).env, "connect");
    stop(helper, &fake);

    let fake = FakeDir::new(&["output", "exit=1"]);
    fake.set_output(b"", mismatch_line().as_bytes());
    let helper = helper_with_tls_env(&fake);
    let mut s = helper.session();
    assert_eq!(
        call(&mut s, &common::probe_with(&profile_json())),
        Some(fingerprint())
    );
    let pid = fake.spawned()[0];
    assert_tls_env(&fake.record(pid).env, "probe");
    stop(helper, &fake);
}

#[test]
fn dyld_env_not_passed() {
    let fake = FakeDir::new(&[]);
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let uid = common::my_uid().to_string();
    let mut cmd = Command::new(common::helper_bin());
    cmd.arg("--socket")
        .arg(&socket)
        .args(["--allowed-uid", &uid])
        .arg("--test-openconnect-dir")
        .arg(fake.pins())
        .args([
            "--test-version-deadline-secs",
            common::NO_LOAD_DEADLINE_SECS,
        ])
        .env("DYLD_INSERT_LIBRARIES", "/usr/lib/libz.1.dylib")
        .env("DYLD_LIBRARY_PATH", "/nonexistent-ocui-test")
        .env("DYLD_FALLBACK_LIBRARY_PATH", "/nonexistent-ocui-test")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let helper = Helper::from_command(dir, socket, cmd);
    let mut s = helper.session();
    assert_eq!(call(&mut s, &connect_body(PW)), Some(connecting()));
    let pid = fake.wait_for("ready");
    let r = fake.record(pid);
    assert!(
        r.env
            .iter()
            .any(|e| e.to_string_lossy().starts_with("PATH="))
    );
    for e in &r.env {
        assert!(!e.to_string_lossy().starts_with("DYLD_"), "{e:?}");
    }
    stop(helper, &fake);
}
