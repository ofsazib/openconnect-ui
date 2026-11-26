//! `agent --ping-helper` against test-local servers built on `ocui_core::ipc` frames, and with no
//! server at all.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::ffi::OsStr;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::mpsc;
use std::time::Duration;

use ocui_core::ipc::{
    IpcError, MAX_FRAME_LEN, PROTOCOL_VERSION, Reply, Request, Version, decode_request, encode,
};

/// Runs the agent with `HOME` set to a fresh temp dir, so its log files never go to the real
/// `~/Library/Logs`.
fn agent(args: &[&OsStr]) -> Output {
    let home = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .env("HOME", home.path())
        .args(args)
        .output()
        .unwrap()
}

fn ping(socket: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        OsStr::new("--ping-helper"),
        OsStr::new("--socket"),
        socket.as_os_str(),
    ];
    args.extend(extra.iter().map(OsStr::new));
    agent(&args)
}

fn read_request(s: &mut UnixStream) -> Request {
    let mut header = [0u8; 4];
    s.read_exact(&mut header).unwrap();
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).unwrap()];
    s.read_exact(&mut body).unwrap();
    decode_request(&body).unwrap()
}

fn write_reply(s: &mut UnixStream, reply: &Reply) {
    s.write_all(&encode(reply).unwrap()).unwrap();
}

fn ack() -> Reply {
    Reply::Hello {
        protocol_version: PROTOCOL_VERSION,
    }
}

/// A server on `<tmp>/s.sock` that serves one connection with `script`; it holds the stream until
/// the test drops the returned sender.
fn serve_once(script: fn(&mut UnixStream)) -> (tempfile::TempDir, PathBuf, mpsc::Sender<()>) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        script(&mut stream);
        let _ = done_rx.recv_timeout(Duration::from_secs(30));
    });
    (dir, socket, done_tx)
}

#[test]
fn ping_against_a_conforming_server_prints_version_and_exits_0() {
    let (_dir, socket, _hold) = serve_once(|s| {
        assert_eq!(
            read_request(s),
            Request::Hello {
                protocol_version: PROTOCOL_VERSION
            }
        );
        write_reply(s, &ack());
        assert_eq!(read_request(s), Request::Ping {});
        write_reply(
            s,
            &Reply::Pong {
                helper_version: Version {
                    major: 9,
                    minor: 8,
                    patch: 7,
                },
            },
        );
    });
    let out = ping(&socket, &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "helper 9.8.7\n");
    assert_eq!(String::from_utf8(out.stderr).unwrap(), "");
}

#[test]
fn ping_without_helper_exits_1_naming_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let absent = dir.path().join("absent.sock");
    let dead = dir.path().join("dead.sock");
    drop(UnixListener::bind(&dead).unwrap());
    for socket in [absent, dead] {
        let out = ping(&socket, &[]);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stdout, b"");
        assert_eq!(
            String::from_utf8(out.stderr).unwrap(),
            format!(
                "agent: cannot reach the Helper at {}: the Helper is not running\n",
                socket.display()
            )
        );
    }
}

/// Name, the server's script, extra agent flags, the expected reason.
type Case = (
    &'static str,
    fn(&mut UnixStream),
    &'static [&'static str],
    &'static str,
);

#[test]
#[expect(clippy::too_many_lines, reason = "one table of server scripts")]
fn ping_refuses_bad_replies() {
    let cases: [Case; 8] = [
        (
            "garbage",
            |s| {
                read_request(s);
                s.write_all(&[0, 0, 0, 7]).unwrap();
                s.write_all(b"garbage").unwrap();
            },
            &[],
            "the Helper sent a malformed or unexpected reply",
        ),
        (
            "pong before ack",
            |s| {
                read_request(s);
                write_reply(
                    s,
                    &Reply::Pong {
                        helper_version: Version {
                            major: 1,
                            minor: 0,
                            patch: 0,
                        },
                    },
                );
            },
            &[],
            "the Helper sent a malformed or unexpected reply",
        ),
        (
            "ack for another version",
            |s| {
                read_request(s);
                write_reply(
                    s,
                    &Reply::Hello {
                        protocol_version: PROTOCOL_VERSION - 1,
                    },
                );
            },
            &[],
            "the Helper sent a malformed or unexpected reply",
        ),
        (
            "refused",
            |s| {
                read_request(s);
                write_reply(
                    s,
                    &Reply::Error {
                        code: IpcError::UnsupportedVersion,
                    },
                );
            },
            &[],
            "the Helper refused the request (UnsupportedVersion)",
        ),
        (
            "refused before reading anything",
            |s| {
                write_reply(
                    s,
                    &Reply::Error {
                        code: IpcError::PeerRejected,
                    },
                );
                s.shutdown(std::net::Shutdown::Both).unwrap();
            },
            &[],
            "the Helper refused the request (PeerRejected)",
        ),
        (
            "oversize reply header",
            |s| {
                read_request(s);
                s.write_all(&(MAX_FRAME_LEN + 1).to_be_bytes()).unwrap();
            },
            &[],
            "the Helper sent a malformed or unexpected reply",
        ),
        (
            "closes early",
            |s| {
                read_request(s);
                s.shutdown(std::net::Shutdown::Both).unwrap();
            },
            &[],
            "the Helper closed the connection",
        ),
        (
            "silent",
            |s| {
                read_request(s);
            },
            &["--timeout-ms", "200"],
            "the Helper did not answer in time",
        ),
    ];
    for (name, script, extra, reason) in cases {
        let (_dir, socket, _hold) = serve_once(script);
        let out = ping(&socket, extra);
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{name}: {err}");
        assert_eq!(out.stdout, b"", "{name}");
        assert_eq!(
            err,
            format!(
                "agent: cannot reach the Helper at {}: {reason}\n",
                socket.display()
            ),
            "{name}"
        );
    }
}

#[test]
fn bad_flags_exit_2_without_connecting() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let too_long = format!("/{}", "a".repeat(103));
    let non_utf8 = OsStr::from_bytes(b"/tmp/\xff.sock");
    let s = socket.as_os_str();
    let mut cases: Vec<Vec<&OsStr>> = vec![
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            OsStr::new("a.sock"),
        ],
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            OsStr::new(&too_long),
        ],
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            non_utf8,
        ],
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            s,
            OsStr::new("--timeout-ms"),
            OsStr::new("49"),
        ],
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            s,
            OsStr::new("--timeout-ms"),
            OsStr::new("60001"),
        ],
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            s,
            OsStr::new("--TestOnlyFlagXyz"),
        ],
        vec![
            OsStr::new("--ping-helper"),
            OsStr::new("--socket"),
            s,
            OsStr::new("--self-test-quit"),
        ],
    ];
    // Task 009 Guard 6: a release build refuses `--socket` without `--ping-helper`; a debug build
    // runs the menu-bar app on it (tray_quit.rs), so the row applies to release builds only.
    if !cfg!(debug_assertions) {
        cases.push(vec![OsStr::new("--socket"), s]);
    }
    for args in cases {
        let out = agent(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        ErrorKind::WouldBlock,
        "the agent connected"
    );
}
