//! Task 036 T-P3, T-A1, T-A3..T-A12, T-C2, T-C4, T-C9, T-L2, T-R2: the `ocui` binary (debug
//! build: `--test-agent-socket`, `--test-agent-uid`, `--test-mach-service`) against a fake Agent
//! served by this test on a Unix socket, and `SocketAgent`'s F2 rows in process.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use ocui_cli::app_link::{AgentFailure, AgentPort, SocketAgent};
use ocui_core::control::{
    CliRefusal, ControlName, ControlReply, ControlRequest, HelperLink, HostText, ListedProfile,
    ReasonText, decode_request,
};
use ocui_core::ipc::encode;
use ocui_core::profile::ProfileId;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn absent_service() -> String {
    format!(
        "{}.test.absent.{}",
        ocui_core::BUNDLE_ID,
        std::process::id()
    )
}

fn euid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn ocui(socket: &Path, args: &[&str]) -> Output {
    let service = absent_service();
    Command::new(env!("CARGO_BIN_EXE_ocui"))
        .args(["--test-agent-socket", socket.to_str().unwrap()])
        .args(["--test-mach-service", &service])
        .args(args)
        .env_clear()
        .output()
        .unwrap()
}

fn read_frame(s: &mut UnixStream) -> Option<Vec<u8>> {
    let mut h = [0u8; 4];
    s.read_exact(&mut h).ok()?;
    let mut body = vec![0u8; u32::from_be_bytes(h) as usize];
    s.read_exact(&mut body).ok()?;
    Some(body)
}

fn write_reply(s: &mut UnixStream, r: &ControlReply) {
    let _ = s.write_all(&encode(r).unwrap());
}

type Script = Arc<dyn Fn(usize, ControlRequest) -> Vec<ControlReply> + Send + Sync>;

/// A fake Agent: answers `Hello`, then the command with `script(connection index, request)`.
fn fake_agent(dir: &Path, connections: usize, script: Script) -> (PathBuf, thread::JoinHandle<()>) {
    let path = dir.join("agent.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let handle = thread::spawn(move || {
        let mut workers = Vec::new();
        for i in 0..connections {
            let (mut s, _) = listener.accept().unwrap();
            let script = Arc::clone(&script);
            workers.push(thread::spawn(move || {
                let Some(hello) = read_frame(&mut s) else {
                    return;
                };
                assert!(matches!(
                    decode_request(&hello),
                    Ok(ControlRequest::Hello { version: 1 })
                ));
                write_reply(&mut s, &ControlReply::Hello { version: 1 });
                let Some(body) = read_frame(&mut s) else {
                    return;
                };
                for r in script(i, decode_request(&body).unwrap()) {
                    write_reply(&mut s, &r);
                }
            }));
        }
        for w in workers {
            w.join().unwrap();
        }
    });
    (path, handle)
}

fn name(s: &str) -> ControlName {
    ControlName::try_from(s).unwrap()
}

fn work_connected() -> Vec<ControlReply> {
    vec![
        ControlReply::Started {
            profile_id: ProfileId::parse(P1).unwrap(),
            name: name("Work"),
        },
        ControlReply::Connected {
            profile_id: ProfileId::parse(P1).unwrap(),
            name: name("Work"),
            ip: "10.0.0.2".parse().unwrap(),
            already: false,
        },
    ]
}

fn text(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap()
}

/// T-P3: an unknown command exits 2 with usage on stderr and nothing on stdout, before any
/// connection.
#[test]
fn unknown_command_is_usage() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["frob"][..],
        &["connect", "--timeout", "4"],
        &["connect", "a\u{1b}b"],
    ] {
        let out = ocui(&dir.path().join("agent.sock"), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(out.stdout, b"");
        let err = text(&out.stderr);
        assert!(
            err.starts_with("error:") && err.contains("--help"),
            "{args:?}: {err}"
        );
    }
}

/// T-C2, T-C9, T-C4: `connect` through the binary: Started then Connected → 0; a refusal → 1.
#[test]
fn connect_through_the_binary() {
    let dir = tempfile::tempdir().unwrap();
    let (path, agent) = fake_agent(
        dir.path(),
        3,
        Arc::new(|_, req| match req {
            ControlRequest::Connect {
                profile: ocui_core::control::Target::Name(n),
            } if n.as_str() == "work" => work_connected(),
            ControlRequest::Connect {
                profile: ocui_core::control::Target::Name(_),
            } => vec![ControlReply::Refused {
                refusal: CliRefusal::NoSuchProfile,
                name: None,
            }],
            _ => vec![ControlReply::Failed {
                reason: ReasonText::lossy("Error: authentication failed"),
            }],
        }),
    );
    let out = ocui(&path, &["connect", "work"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "Connected to Work (10.0.0.2)\n");
    let out = ocui(&path, &["connect", "nope"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), "ocui: no Profile named \"nope\"\n");
    let out = ocui(&path, &["connect", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["error"], "failed");
    assert_eq!(v["message"], "Error: authentication failed");
    agent.join().unwrap();
}

/// T-L2: `list` through the binary.
#[test]
fn list_through_the_binary() {
    let dir = tempfile::tempdir().unwrap();
    let (path, agent) = fake_agent(
        dir.path(),
        1,
        Arc::new(|_, _| {
            vec![ControlReply::Profiles {
                profiles: vec![ListedProfile {
                    id: ProfileId::parse(P1).unwrap(),
                    name: name("Work"),
                    host: HostText::try_from("vpn.example.com".to_owned()).unwrap(),
                    default: true,
                }],
                helper: HelperLink::Up,
            }]
        }),
    );
    let out = ocui(&path, &["list"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "★ Work  vpn.example.com\n");
    agent.join().unwrap();
}

/// T-A1: no socket file, or a socket nobody accepts on → `connect` and `list` exit 3;
/// `disconnect` falls back to the Helper (absent here → exit 4).
#[test]
fn agent_not_running() {
    let dir = tempfile::tempdir().unwrap();
    let absent = dir.path().join("agent.sock");
    let stale = dir.path().join("stale.sock");
    drop(UnixListener::bind(&stale).unwrap());
    for path in [&absent, &stale] {
        for args in [&["connect", "work"][..], &["list"]] {
            let out = ocui(path, args);
            assert_eq!(out.status.code(), Some(3), "{path:?} {args:?}");
            assert_eq!(
                text(&out.stderr),
                "ocui: the OpenConnect UI app is not running\n"
            );
        }
        let out = ocui(path, &["disconnect"]);
        assert_eq!(out.status.code(), Some(4), "{path:?}");
        assert_eq!(text(&out.stderr), "ocui: the Helper is not running\n");
    }
}

/// T-A3: the Agent closes after `Started` → exit 1 `the app closed the connection`.
#[test]
fn agent_closes_mid_connect() {
    let dir = tempfile::tempdir().unwrap();
    let (path, agent) = fake_agent(
        dir.path(),
        1,
        Arc::new(|_, _| vec![work_connected().remove(0)]),
    );
    let out = ocui(&path, &["connect", "work"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), "ocui: the app closed the connection\n");
    agent.join().unwrap();
}

/// T-A5, T-A6: a reply with an extra field, or a name with an escape, → exit 1 `bad_reply`,
/// nothing on stdout.
#[test]
fn hostile_replies_are_bad_reply() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let bodies = [
        r#"{"type":"Profiles","profiles":[],"helper":"Up","x":1}"#.to_owned(),
        format!(
            r#"{{"type":"Profiles","profiles":[{{"id":"{P1}","name":"a\u001b]0;pwn\u0007","host":"h","default":false}}],"helper":"Up"}}"#
        ),
    ];
    let server = thread::spawn(move || {
        for body in bodies {
            let (mut s, _) = listener.accept().unwrap();
            let _ = read_frame(&mut s);
            write_reply(&mut s, &ControlReply::Hello { version: 1 });
            let _ = read_frame(&mut s);
            let mut f = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
            f.extend(body.as_bytes());
            s.write_all(&f).unwrap();
        }
    });
    for _ in 0..2 {
        let out = ocui(&path, &["list"]);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stdout, b"");
        assert_eq!(text(&out.stderr), "ocui: the app sent a malformed reply\n");
    }
    server.join().unwrap();
}

/// T-A7: a socket of another uid (`--test-agent-uid`, debug only) → exit 1 `agent_peer_rejected`.
#[test]
fn agent_of_another_uid_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent.sock");
    let _listener = UnixListener::bind(&path).unwrap();
    let other = (euid() + 1).to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_ocui"))
        .args([
            "--test-agent-socket",
            path.to_str().unwrap(),
            "--test-agent-uid",
            &other,
        ])
        .args(["--json", "list"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["error"], "agent_peer_rejected");
}

/// T-A8, T-A9: `$HOME` unset or relative → exit 1 `home_unusable`; `disconnect` makes no Helper
/// call (it would exit 4).
#[test]
fn home_unusable() {
    for home in [None, Some("relative/home")] {
        for args in [&["--json", "list"][..], &["--json", "disconnect"]] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_ocui"));
            cmd.env_clear()
                .args(["--test-mach-service", &absent_service()])
                .args(args);
            if let Some(h) = home {
                cmd.env("HOME", h);
            }
            let out = cmd.output().unwrap();
            assert_eq!(out.status.code(), Some(1), "{home:?} {args:?}");
            let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(v["error"], "home_unusable");
        }
    }
    let long = format!("/{}", "h".repeat(80));
    let out = Command::new(env!("CARGO_BIN_EXE_ocui"))
        .env_clear()
        .env("HOME", &long)
        .args([
            "--test-mach-service",
            &absent_service(),
            "--json",
            "disconnect",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["error"], "socket_path_too_long");
}

fn agent_at(path: PathBuf, deadline: Duration) -> SocketAgent {
    SocketAgent::new(Ok(path), euid(), deadline)
}

fn request(agent: &SocketAgent) -> Result<ControlReply, AgentFailure> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(agent.request(ControlRequest::List {}))
}

/// T-A10, T-A11, T-A12 (F2 rows 4, 6, 8) in process.
#[test]
fn socket_agent_rows() {
    let dir = tempfile::tempdir().unwrap();
    // Row 4: a symlink, a regular file, a directory.
    let target = dir.path().join("real.sock");
    let _real = UnixListener::bind(&target).unwrap();
    let link = dir.path().join("link.sock");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let file = dir.path().join("file.sock");
    std::fs::write(&file, b"x").unwrap();
    let sub = dir.path().join("dir.sock");
    std::fs::create_dir(&sub).unwrap();
    for p in [link, file, sub] {
        assert_eq!(
            request(&agent_at(p.clone(), Duration::from_secs(5))),
            Err(AgentFailure::SocketInvalid),
            "{p:?}"
        );
    }
    // Row 6: a socket with no permission to connect.
    let closed = dir.path().join("closed.sock");
    let _l = UnixListener::bind(&closed).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let r = request(&agent_at(closed, Duration::from_secs(5)));
    // root may connect anyway; any other user is refused.
    if euid() != 0 {
        assert_eq!(r, Err(AgentFailure::Unreachable));
    }
    // Row 8: an `Error` reply, end of file, or silence past the deadline before `Hello`.
    for (i, behaviour) in ["error", "eof", "silent"].into_iter().enumerate() {
        let path = dir.path().join(format!("row8-{i}.sock"));
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = read_frame(&mut s);
            match behaviour {
                "error" => write_reply(
                    &mut s,
                    &ControlReply::Error {
                        error: ocui_core::control::ControlError::TooManyClients,
                    },
                ),
                "eof" => {}
                _ => thread::sleep(Duration::from_millis(500)),
            }
        });
        assert_eq!(
            request(&agent_at(path, Duration::from_millis(100))),
            Err(AgentFailure::Unreachable),
            "{behaviour}"
        );
        server.join().unwrap();
    }
}

/// T-R2: two `ocui connect work` processes at once against a fake Agent that holds the first
/// until the second has sent its command: one exits 0, the other 1 `already connecting`.
#[test]
fn two_connects_one_wins() {
    let dir = tempfile::tempdir().unwrap();
    let both = Arc::new(Barrier::new(2));
    let gate = Arc::clone(&both);
    let first = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (path, agent) = fake_agent(
        dir.path(),
        2,
        Arc::new(move |_, _| {
            // Both commands have arrived before either is answered.
            gate.wait();
            if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                work_connected()
            } else {
                vec![ControlReply::Refused {
                    refusal: CliRefusal::AlreadyConnecting,
                    name: None,
                }]
            }
        }),
    );
    let p2 = path.clone();
    let a = thread::spawn(move || ocui(&p2, &["connect", "work"]));
    let b = ocui(&path, &["connect", "work"]);
    let a = a.join().unwrap();
    let mut codes = [a.status.code(), b.status.code()];
    codes.sort_unstable();
    assert_eq!(codes, [Some(0), Some(1)]);
    let loser = if a.status.code() == Some(1) { &a } else { &b };
    assert_eq!(text(&loser.stderr), "ocui: already connecting\n");
    agent.join().unwrap();
}
