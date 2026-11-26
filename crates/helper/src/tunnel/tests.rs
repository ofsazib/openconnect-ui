//! The Tunnel actor against the real `fake-openconnect` (task 006 T20–T35, T57; task 007 T22–T31).
//! Each test runs on a current-thread runtime, so the actor's and the drains' log events land in
//! `capture_logs()`.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ocui_core::ipc::{
    ExitKind, ExitReason, IpcError, Reply, Secret, Teardown, TunnelCommand, TunnelError,
    TunnelState, UnavailableReason, WirePassword,
};
use ocui_core::openconnect::{AuthInput, TRUST_HINT, args};
use ocui_core::profile::{Fingerprint, Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_test_support::capture_logs;
use ocui_test_support::fake::{FAKE_WAIT, FakeDir};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use super::{Subscription, TeardownTimers, TunnelConfig, TunnelHandle, spawn};
use crate::platform::openconnect::verify_in_unhurried;
use crate::platform::process::TUNNEL_PATH;

const PW: &str = "PLANTED-pw-006 x";
const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";

const FAST: TeardownTimers = TeardownTimers {
    sigint_wait: Duration::from_millis(300),
    sigterm_wait: Duration::from_millis(300),
};

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn profile() -> Profile {
    profile_for("alice")
}

fn profile_for(username: &str) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "https://vpn.example.com".into(),
        protocol: Some("gp".into()),
        username: username.into(),
        auth_group: Some("Staff".into()),
        reconnect_timeout_secs: Some(60),
        server_fingerprint: None,
    })
    .unwrap();
    Profile::new(ProfileId::parse(ID).unwrap(), fields)
}

fn id() -> ProfileId {
    ProfileId::parse(ID).unwrap()
}

fn connect_cmd(pw: &str) -> TunnelCommand {
    TunnelCommand::Connect {
        profile: profile(),
        secret: Secret::Password(WirePassword::parse(pw.into()).unwrap()),
    }
}

struct H {
    fake: FakeDir,
    tunnel: TunnelHandle,
}

fn config_for(fake: &FakeDir, timers: TeardownTimers) -> TunnelConfig {
    let pins = fake.pins();
    TunnelConfig::new(Arc::new(move || verify_in_unhurried(&pins, me())), timers)
}

fn start(modes: &[&str], timers: TeardownTimers) -> H {
    let fake = FakeDir::new(modes);
    let (tunnel, _actor) = spawn(config_for(&fake, timers));
    H { fake, tunnel }
}

impl H {
    async fn subscribe(&self) -> Subscription {
        self.tunnel.subscribe().await.unwrap().unwrap()
    }

    async fn call(&self, cmd: TunnelCommand) -> Reply {
        self.tunnel.call(cmd).await.unwrap()
    }

    async fn connect(&self) -> Reply {
        self.call(connect_cmd(PW)).await
    }

    async fn status(&self) -> TunnelState {
        match self.call(TunnelCommand::Status).await {
            Reply::Status { state } => state,
            other => panic!("not a status: {other:?}"),
        }
    }

    async fn disconnect(&self) -> Reply {
        self.call(TunnelCommand::Disconnect).await
    }

    /// Waits (without blocking the runtime) for the one spawned run to write `name`.
    async fn wait_for(&self, name: &str) -> u32 {
        let end = Instant::now() + FAKE_WAIT;
        loop {
            if let Some(&pid) = self.fake.spawned().last()
                && self.fake.has(pid, name)
            {
                return pid;
            }
            assert!(Instant::now() < end, "the fake never wrote {name}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Ends the test: shuts the actor down (which tears down a running child through its own
    /// handle) and checks that no child this test spawned is still alive, so none outlives it.
    async fn finish(self) {
        self.tunnel.shutdown().await;
        for pid in self.fake.spawned() {
            assert!(!alive(pid), "child {pid} outlived its test");
        }
    }

    /// Connects and waits until the fake has read stdin (its signal handlers are set by then).
    async fn running(&self) -> u32 {
        assert_eq!(self.connect().await, Reply::Connecting { profile_id: id() });
        self.wait_for("ready").await
    }
}

fn alive(pid: u32) -> bool {
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
        None,
    )
    .is_ok()
}

/// T20, T57: exactly 005's argv, the verified program, one env var (besides the coverage runtime's
/// `LLVM_PROFILE*` / `__LLVM_PROFILE*`), the password + `\n` on stdin.
#[tokio::test]
async fn valid_connect_spawns_pinned_binary_with_005_argv() {
    let h = start(&[], FAST);
    let pid = h.running().await;
    let r = h.fake.record(pid);
    assert_eq!(r.argv, args::build(profile().fields(), AuthInput::Password));
    assert_eq!(
        fs::canonicalize(&r.exe).unwrap(),
        fs::canonicalize(h.fake.openconnect()).unwrap()
    );
    assert_eq!(
        r.env_without_coverage(),
        vec![OsString::from(format!("PATH={TUNNEL_PATH}"))]
    );
    assert_eq!(r.stdin, format!("{PW}\n").into_bytes());
    assert_eq!(h.fake.spawned(), vec![pid]);
    assert_eq!(
        h.status().await,
        TunnelState::Connecting { profile_id: id() }
    );
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Clean
        }
    );
    h.finish().await;
}

/// T21: the planted password reaches only the fake's stdin.
#[tokio::test]
async fn planted_password_reaches_only_stdin() {
    let logs = capture_logs();
    let h = start(&[], FAST);
    let mut replies = vec![h.connect().await];
    let pid = h.wait_for("ready").await;
    replies.push(h.call(connect_cmd(PW)).await);
    replies.push(h.call(TunnelCommand::Status).await);
    replies.push(h.disconnect().await);
    replies.push(h.call(TunnelCommand::Status).await);
    let text = logs.text();
    assert!(text.contains("tunnel_started"), "{text}");
    assert!(text.contains("teardown_signal"), "{text}");
    assert!(text.contains("tunnel_exited"), "{text}");
    assert!(!text.contains(PW), "{text}");
    assert!(!text.contains("PLANTED"), "{text}");
    for reply in &replies {
        let frame = ocui_core::ipc::encode(reply).unwrap();
        assert!(!String::from_utf8_lossy(&frame).contains(PW), "{reply:?}");
    }
    assert_eq!(h.fake.record(pid).stdin, format!("{PW}\n").into_bytes());
    let others = String::from_utf8_lossy(&h.fake.all_recorded_except_stdin()).into_owned();
    assert!(!others.contains("PLANTED"), "{others}");
    h.finish().await;
}

/// T22: a second `Connect` while running is refused; one spawn, one verify.
#[tokio::test]
async fn connect_while_running_is_already_connected() {
    let h = start(&[], FAST);
    h.running().await;
    assert_eq!(
        h.connect().await,
        Reply::Refused {
            error: TunnelError::AlreadyConnected
        }
    );
    assert_eq!(h.fake.spawned().len(), 1);
    assert_eq!(h.fake.version_runs(), 1);
    h.finish().await;
}

/// T23: the default fake dies on SIGINT → `Clean`.
#[tokio::test]
async fn disconnect_clean_on_sigint() {
    let h = start(&[], FAST);
    let pid = h.running().await;
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Clean
        }
    );
    assert!(!alive(pid));
    assert_eq!(h.status().await, TunnelState::Idle {});
    h.finish().await;
}

/// T24: SIGINT ignored → SIGTERM after the SIGINT wait → `Terminated`.
#[tokio::test]
async fn disconnect_terminated_after_sigint_wait() {
    let h = start(&["ignore-int"], FAST);
    let pid = h.running().await;
    let t = Instant::now();
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Terminated
        }
    );
    assert!(t.elapsed() >= FAST.sigint_wait);
    assert_eq!(h.fake.record(pid).signals, "INT\n");
    h.finish().await;
}

/// T25: both ignored → SIGKILL after both waits → `Killed` and a warning.
#[tokio::test]
async fn disconnect_killed_after_both_waits() {
    let logs = capture_logs();
    let h = start(&["ignore-int-term"], FAST);
    let pid = h.running().await;
    let t = Instant::now();
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Killed
        }
    );
    assert!(t.elapsed() >= FAST.sigint_wait + FAST.sigterm_wait);
    assert_eq!(h.fake.record(pid).signals, "INT\nTERM\n");
    let text = logs.text();
    assert!(
        text.lines()
            .any(|l| l.contains("WARN") && l.contains("teardown_killed")),
        "{text}"
    );
    h.finish().await;
}

/// T26: the child exits during the SIGINT wait → `Clean`, no SIGTERM.
#[tokio::test]
async fn child_exiting_during_sigint_wait_is_clean() {
    let slow = TeardownTimers {
        sigint_wait: Duration::from_secs(5),
        sigterm_wait: Duration::from_secs(5),
    };
    let h = start(&["slow-int"], slow);
    let pid = h.running().await;
    let t = Instant::now();
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Clean
        }
    );
    assert!(t.elapsed() < slow.sigint_wait);
    assert_eq!(h.fake.record(pid).signals, "INT\n");
    h.finish().await;
}

/// T27: the child exits during the SIGTERM wait → `Terminated`, no SIGKILL.
#[tokio::test]
async fn child_exiting_during_sigterm_wait_is_terminated() {
    let logs = capture_logs();
    let timers = TeardownTimers {
        sigint_wait: Duration::from_millis(300),
        sigterm_wait: Duration::from_secs(5),
    };
    let h = start(&["slow-term"], timers);
    let pid = h.running().await;
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Terminated
        }
    );
    assert_eq!(h.fake.record(pid).signals, "INT\nTERM\n");
    let text = logs.text();
    assert!(text.contains("code_or_signal=Code(0)"), "{text}");
    assert!(!text.contains("teardown_killed"), "{text}");
    h.finish().await;
}

/// T28: `Disconnect` with nothing running.
#[tokio::test]
async fn disconnect_when_idle_or_exited_is_not_connected() {
    let h = start(&["exit=2"], FAST);
    let not = Reply::Refused {
        error: TunnelError::NotConnected,
    };
    assert_eq!(h.disconnect().await, not);
    h.running().await;
    wait_exited(&h).await;
    assert_eq!(h.disconnect().await, not);
    assert_eq!(h.status().await, exited(ExitKind::Code(2)));
    h.finish().await;
}

/// Waits until the machine has reported the child's exit (`Status` would consume `Exited`, so
/// this watches a subscription instead).
async fn wait_exited(h: &H) -> TunnelState {
    let Subscription { first, mut events } = h.subscribe().await;
    if matches!(first, TunnelState::Exited { .. }) {
        return first;
    }
    loop {
        let state = next(&mut events).await;
        if matches!(state, TunnelState::Exited { .. }) {
            return state;
        }
    }
}

fn exited(k: ExitKind) -> TunnelState {
    exited_with(ExitReason::Exited { code_or_signal: k })
}

fn exited_with(reason: ExitReason) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(),
        reason,
    }
}

/// The next published state (bounded by `FAKE_WAIT`).
async fn next(events: &mut tokio::sync::broadcast::Receiver<TunnelState>) -> TunnelState {
    tokio::time::timeout(FAKE_WAIT, events.recv())
        .await
        .expect("no event within FAKE_WAIT")
        .unwrap()
}

/// T29: an unexpected exit is reported once, then `Idle`; a new `Connect` spawns again.
#[tokio::test]
async fn unexpected_exit_is_reported_once() {
    for (mode, kind) in [
        ("exit=2", ExitKind::Code(2)),
        ("segv", ExitKind::Signal(11)),
    ] {
        let h = start(&[mode], FAST);
        h.running().await;
        wait_exited(&h).await;
        assert_eq!(h.status().await, exited(kind), "{mode}");
        assert_eq!(h.status().await, TunnelState::Idle {}, "{mode}");
        assert_eq!(h.connect().await, Reply::Connecting { profile_id: id() });
        assert_eq!(h.fake.version_runs(), 2, "{mode}");
        h.finish().await;
    }
}

/// T30: `verify()` refuses → `OpenconnectUnavailable { Pin }`, nothing ran.
#[tokio::test]
async fn verify_failure_is_unavailable_and_spawns_nothing() {
    let h = start(&[], FAST);
    fs::set_permissions(h.fake.openconnect(), fs::Permissions::from_mode(0o775)).unwrap();
    assert_eq!(
        h.connect().await,
        Reply::Refused {
            error: TunnelError::OpenconnectUnavailable {
                reason: UnavailableReason::Pin
            }
        }
    );
    assert_eq!(h.fake.version_runs(), 0);
    assert_eq!(h.fake.spawned(), Vec::<u32>::new());
    assert_eq!(h.status().await, TunnelState::Idle {});
    h.finish().await;
}

/// T32: the child exits before the stdin write → `SpawnFailed`, then `Exited { Code(7) }`.
#[tokio::test]
async fn stdin_write_failure_is_spawn_failed_then_exited() {
    let fake = FakeDir::new(&["exit-early"]);
    let mut cfg = config_for(&fake, FAST);
    cfg.before_stdin = Some(Arc::new(|pid: u32| {
        let end = Instant::now() + FAKE_WAIT;
        loop {
            let out = std::process::Command::new("/bin/ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .unwrap();
            if String::from_utf8_lossy(&out.stdout)
                .trim_start()
                .starts_with('Z')
            {
                return;
            }
            assert!(Instant::now() < end, "child never became a zombie");
            std::thread::sleep(Duration::from_millis(10));
        }
    }));
    let (tunnel, _actor) = spawn(cfg);
    let h = H { fake, tunnel };
    assert_eq!(
        h.connect().await,
        Reply::Refused {
            error: TunnelError::SpawnFailed
        }
    );
    let end = Instant::now() + FAKE_WAIT;
    let state = loop {
        let s = h.status().await;
        if !matches!(s, TunnelState::Connecting { .. }) {
            break s;
        }
        assert!(Instant::now() < end, "still starting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(state, exited(ExitKind::Code(7)));
    h.finish().await;
}

/// T33: a child writing 1 MiB to stdout and stderr before reading stdin is not blocked.
#[tokio::test]
async fn chatty_child_does_not_block() {
    let h = start(&["chatty"], FAST);
    let pid = h.running().await;
    assert_eq!(h.fake.record(pid).stdin, format!("{PW}\n").into_bytes());
    assert!(matches!(h.status().await, TunnelState::Connecting { .. }));
    h.finish().await;
}

/// T34: shutdown tears the Tunnel down first; with nothing running it returns at once.
#[tokio::test]
async fn shutdown_tears_down_then_finishes() {
    let h = start(&["slow-int"], FAST);
    let pid = h.running().await;
    h.tunnel.shutdown().await;
    assert!(!alive(pid));
    assert_eq!(h.fake.record(pid).signals, "INT\n");
    assert_eq!(h.tunnel.call(TunnelCommand::Status).await, None);
    let idle = start(&[], FAST);
    tokio::time::timeout(Duration::from_secs(1), idle.tunnel.shutdown())
        .await
        .unwrap();
    idle.finish().await;
    h.finish().await;
}

/// T35: the spawn fails after verify passed → `SpawnFailed`, `Idle`, no run recorded.
#[tokio::test]
async fn spawn_failure_is_spawn_failed_and_idle() {
    let h = start(&["version-gate"], FAST);
    let connect = h.tunnel.call(connect_cmd(PW));
    let remove = async {
        let end = Instant::now() + FAKE_WAIT;
        while h.fake.version_runs() == 0 {
            assert!(Instant::now() < end, "--version never ran");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        fs::remove_file(h.fake.openconnect()).unwrap();
        h.fake.open_gate();
    };
    let (reply, ()) = tokio::join!(connect, remove);
    assert_eq!(
        reply,
        Some(Reply::Refused {
            error: TunnelError::SpawnFailed
        })
    );
    assert_eq!(h.fake.spawned(), Vec::<u32>::new());
    assert_eq!(h.status().await, TunnelState::Idle {});
    h.finish().await;
}

// ---- task 007 ----

const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const PIN_Q: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

fn pin(p: &str) -> Fingerprint {
    Fingerprint::try_from(p).unwrap()
}

fn linked(ip: &str, since: u64) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(),
        ip: ip.parse().unwrap(),
        since,
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn mismatch(p: &str) -> String {
    format!(
        "None of the 1 fingerprint(s) specified via --servercert match server's certificate: {p}\n"
    )
}

fn cert_block(p: &str) -> String {
    format!(
        "\nCertificate from VPN server \"vpn.example.com\" failed verification.\nReason: signer not found\n{TRUST_HINT}\n    --servercert {p}\n"
    )
}

/// T22: a subscriber sees the current state first, then every change in order; `Status` matches.
#[tokio::test]
async fn subscriber_sees_scripted_sequence() {
    let h = start(&["output-gate", "exit=2"], FAST);
    h.fake.set_output(
        b"Configured as 10.0.0.1, with SSL connected and DTLS in progress\nConfigured as 10.0.0.2, with SSL connected and DTLS in progress\n",
        b"Cookie was rejected by server; exiting.\n",
    );
    let Subscription { first, mut events } = h.subscribe().await;
    assert_eq!(first, TunnelState::Idle {});
    h.running().await;
    assert_eq!(
        next(&mut events).await,
        TunnelState::Connecting { profile_id: id() }
    );
    let t0 = now();
    h.fake.open_output_gate();
    let TunnelState::Connected { ip, since, .. } = next(&mut events).await else {
        panic!("not connected")
    };
    assert_eq!(ip.to_string(), "10.0.0.1");
    let second = next(&mut events).await;
    let t1 = now();
    assert!((t0..=t1).contains(&since), "{t0} <= {since} <= {t1}");
    let TunnelState::Connected { since: since2, .. } = second else {
        panic!("not connected: {second:?}")
    };
    assert_eq!(second, linked("10.0.0.2", since2));
    assert_eq!(
        next(&mut events).await,
        exited_with(ExitReason::CookieRejected)
    );
    assert_eq!(h.status().await, exited_with(ExitReason::CookieRejected));
    assert_eq!(next(&mut events).await, TunnelState::Idle {});
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    h.finish().await;
}

/// T23: each failure shape on stderr, then the exit, gives its reason (10 runs each: the drains
/// are read before the exit is fed).
#[tokio::test]
async fn each_failure_line_sets_the_exit_reason() {
    let short = format!("{}=", &PIN[..PIN.len() - 2]);
    let rows: Vec<(String, &str, TunnelState)> = vec![
        (
            "Failed to complete authentication\n".into(),
            "exit=1",
            exited_with(ExitReason::AuthFailed),
        ),
        (
            "Login failed.\nFailed to complete authentication\n".into(),
            "exit=1",
            exited_with(ExitReason::AuthFailed),
        ),
        (
            cert_block(PIN),
            "exit=1",
            exited_with(ExitReason::CertUntrusted { pin: pin(PIN) }),
        ),
        (
            mismatch(PIN),
            "exit=1",
            exited_with(ExitReason::CertMismatch { pin: pin(PIN) }),
        ),
        (
            "Cookie was rejected by server; exiting.\n".into(),
            "exit=2",
            exited_with(ExitReason::CookieRejected),
        ),
        (cert_block(&short), "exit=1", exited(ExitKind::Code(1))),
        (
            mismatch("pin-sha256:$(touch /tmp/x)"),
            "exit=1",
            exited(ExitKind::Code(1)),
        ),
    ];
    for (stderr, exit, want) in rows {
        for run in 0..10 {
            let h = start(&["output", exit], FAST);
            h.fake.set_output(b"", stderr.as_bytes());
            h.running().await;
            assert_eq!(wait_exited(&h).await, want, "{stderr:?} run {run}");
            h.finish().await;
        }
    }
}

/// T24: a process holding the child's pipes open delays the exit report by the drain grace only.
#[tokio::test]
async fn orphan_holding_pipes_ends_after_grace() {
    let logs = capture_logs();
    let fake = FakeDir::new(&["output", "orphan", "exit=3"]);
    fake.set_output(b"", b"Failed to complete authentication\n");
    let mut cfg = config_for(&fake, FAST);
    cfg.drain_grace = Duration::from_millis(200);
    let (tunnel, _actor) = spawn(cfg);
    let h = H { fake, tunnel };
    let pid = h.running().await;
    assert_eq!(wait_exited(&h).await, exited_with(ExitReason::AuthFailed));
    let orphan = h.fake.orphan_pid(pid).unwrap();
    let orphan = nix::unistd::Pid::from_raw(i32::try_from(orphan).unwrap());
    assert!(
        nix::sys::signal::kill(orphan, None).is_ok(),
        "the orphan still holds the pipes"
    );
    assert!(
        logs.text().contains("drain_grace_expired"),
        "{}",
        logs.text()
    );
    nix::sys::signal::kill(orphan, nix::sys::signal::Signal::SIGKILL).unwrap();
    h.finish().await;
}

fn many_lines(n: usize) -> Vec<u8> {
    (1..=n)
        .flat_map(|i| {
            format!("Configured as 10.0.{}.{}, with SSL\n", i / 256, i % 256).into_bytes()
        })
        .collect()
}

/// T25: a receiver 64 events behind still gets every event; 65 behind gets `Lagged(1)`.
#[tokio::test]
async fn lagging_receiver_boundary() {
    for n in [64usize, 65] {
        let h = start(&["output-gate"], FAST);
        h.fake.set_output(&many_lines(n), b"");
        h.running().await;
        let mut idle = h.subscribe().await;
        assert_eq!(idle.first, TunnelState::Connecting { profile_id: id() });
        h.fake.open_output_gate();
        let last = format!("10.0.{}.{}", n / 256, n % 256);
        let end = Instant::now() + FAKE_WAIT;
        loop {
            if let TunnelState::Connected { ip, .. } = h.status().await
                && ip.to_string() == last
            {
                break;
            }
            assert!(Instant::now() < end, "never reached {last}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        if n == 64 {
            for i in 1..=n {
                let TunnelState::Connected { ip, .. } = idle.events.try_recv().unwrap() else {
                    panic!("not connected")
                };
                assert_eq!(ip.to_string(), format!("10.0.{}.{}", i / 256, i % 256));
            }
            assert!(matches!(idle.events.try_recv(), Err(TryRecvError::Empty)));
        } else {
            assert!(matches!(
                idle.events.recv().await,
                Err(RecvError::Lagged(1))
            ));
        }
        h.finish().await;
    }
}

/// T26: four subscriptions at once; the fifth is refused until one is dropped.
#[tokio::test]
async fn fifth_subscription_is_refused_until_one_drops() {
    let h = start(&[], FAST);
    let mut subs = Vec::new();
    for _ in 0..4 {
        subs.push(h.subscribe().await);
    }
    assert_eq!(
        h.tunnel.subscribe().await.unwrap().unwrap_err(),
        IpcError::TooManySubscribers
    );
    subs.pop();
    assert!(h.tunnel.subscribe().await.unwrap().is_ok());
    drop(subs);
    h.finish().await;
}

/// T27: subscribing while `Exited` gets `Exited` first and does not consume it.
#[tokio::test]
async fn subscribe_while_exited_gets_exited_first() {
    let h = start(&["exit=2"], FAST);
    h.running().await;
    let want = exited(ExitKind::Code(2));
    assert_eq!(wait_exited(&h).await, want);
    let mut b = h.subscribe().await;
    let mut c = h.subscribe().await;
    assert_eq!(b.first, want);
    assert_eq!(c.first, want);
    assert_eq!(h.status().await, want);
    assert_eq!(next(&mut b.events).await, TunnelState::Idle {});
    assert_eq!(next(&mut c.events).await, TunnelState::Idle {});
    h.finish().await;
}

/// T28: no line text, username, IP or pin in any log line at trace; the positive controls are
/// there.
#[tokio::test]
async fn no_line_ip_or_pin_in_logs() {
    const USER: &str = "planted-user-007";
    let logs = capture_logs();
    let h = start(&["output", "exit=1"], FAST);
    h.fake.set_output(
        b"Configured as 10.66.77.88, with SSL connected and DTLS in progress\nConnected to HTTPS on vpn-planted.example with ciphersuite x\n",
        format!("Login failed for {USER}\n{}{}", cert_block(PIN), mismatch(PIN_Q)).as_bytes(),
    );
    let Subscription { mut events, .. } = h.subscribe().await;
    let cmd = TunnelCommand::Connect {
        profile: profile_for(USER),
        secret: Secret::Password(WirePassword::parse(PW.into()).unwrap()),
    };
    assert_eq!(h.call(cmd).await, Reply::Connecting { profile_id: id() });
    let mut states = Vec::new();
    loop {
        let s = next(&mut events).await;
        let done = matches!(s, TunnelState::Exited { .. });
        states.push(s);
        if done {
            break;
        }
    }
    assert!(
        states
            .iter()
            .any(|s| matches!(s, TunnelState::Connected { .. })),
        "{states:?}"
    );
    assert_eq!(
        states.last().unwrap(),
        &exited_with(ExitReason::CertUntrusted { pin: pin(PIN) })
    );
    let text = logs.text();
    for planted in [
        USER,
        "10.66.77.88",
        PIN,
        &PIN[11..40],
        PIN_Q,
        &PIN_Q[11..40],
        "vpn-planted",
        "Connected to HTTPS",
        "Login failed",
        "servercert",
        PW,
    ] {
        assert!(!text.contains(planted), "{planted}: {text}");
    }
    assert!(
        text.contains("event=\"state_changed\"") && text.contains("state=\"Connected\""),
        "{text}"
    );
    assert!(
        text.contains("event=\"output_closed\"") && text.contains("unrecognized_lines="),
        "{text}"
    );
    assert!(text.contains("signal=\"CertUntrusted\""), "{text}");
    h.finish().await;
}

/// The `unrecognized_lines` value logged for `stream`.
fn unrecognized(text: &str, stream: &str) -> u64 {
    text.lines()
        .filter(|l| l.contains("output_closed") && l.contains(&format!("stream=\"{stream}\"")))
        .find_map(|l| {
            l.split("unrecognized_lines=")
                .nth(1)
                .and_then(|v| v.split_whitespace().next())
                .and_then(|v| v.parse().ok())
        })
        .unwrap()
}

/// T29: hostile output (1 MiB line, 100 000 lines, refused IPs and pins, control bytes,
/// `Configured as` on stderr) changes nothing: `Connecting`, then `Exited { Code(1) }`.
#[tokio::test]
async fn hostile_output_keeps_connecting() {
    let logs = capture_logs();
    let h = start(&["output", "exit=1"], FAST);
    let mut out = vec![b'x'; 1024 * 1024];
    out.push(b'\n');
    out.extend(b"x\n".repeat(100_000));
    for ip in [
        "999.1.1.1",
        "fe80::1%en0",
        "1.2.3.4/24",
        "01.2.3.4",
        "2001:db8::5/129",
        "1.2.3.4\0",
        "1.2.3.4\x1b[0m",
    ] {
        out.extend(format!("Configured as {ip}, with SSL connected\n").as_bytes());
    }
    out.extend(b"\x1b[32mConfigured as 1.2.3.4\n\xffConfigured as 1.2.3.4\n");
    let mut err = vec![b'y'; 1024 * 1024];
    err.push(b'\n');
    let body = &PIN["pin-sha256:".len()..];
    for bad in [
        format!("pin-sha256:{}=", &body[..42]),
        format!("pin-sha256:{}A=", &body[..43]),
        "pin-sha256:$(touch /tmp/x)".to_owned(),
        format!("{PIN} x"),
    ] {
        err.extend(cert_block(&bad).as_bytes());
        err.extend(mismatch(&bad).as_bytes());
    }
    err.extend(
        format!(
            "{TRUST_HINT}\n    --servercert {}\n{}\n",
            &PIN[..30],
            &PIN[30..]
        )
        .as_bytes(),
    );
    err.extend(b"Configured as 10.0.0.9, with SSL connected and DTLS in progress\nConnected as 10.0.0.9, using SSL\nLogin\0failed\n");
    h.fake.set_output(&out, &err);
    let Subscription { first, mut events } = h.subscribe().await;
    assert_eq!(first, TunnelState::Idle {});
    h.running().await;
    assert_eq!(
        next(&mut events).await,
        TunnelState::Connecting { profile_id: id() }
    );
    assert_eq!(next(&mut events).await, exited(ExitKind::Code(1)));
    let text = logs.text();
    assert!(unrecognized(&text, "stdout") >= 100_000, "{text}");
    assert!(unrecognized(&text, "stderr") >= 10, "{text}");
    h.finish().await;
}

/// T31: `Configured as` arriving while `Disconnecting` is ignored.
#[tokio::test]
async fn connected_line_during_teardown_is_ignored() {
    let logs = capture_logs();
    let slow = TeardownTimers {
        sigint_wait: Duration::from_secs(5),
        sigterm_wait: Duration::from_secs(5),
    };
    let h = start(&["output-gate", "slow-int"], slow);
    h.fake
        .set_output(b"Configured as 1.2.3.4, with SSL connected\n", b"");
    let Subscription { first, mut events } = h.subscribe().await;
    h.running().await;
    let mut seen = vec![first, next(&mut events).await];
    let disconnect = h.disconnect();
    let watch = async {
        let s = next(&mut events).await;
        h.fake.open_output_gate();
        s
    };
    let (reply, disconnecting) = tokio::join!(disconnect, watch);
    seen.push(disconnecting);
    assert_eq!(
        reply,
        Reply::Disconnected {
            how: Teardown::Clean
        }
    );
    seen.push(next(&mut events).await);
    assert_eq!(
        seen,
        vec![
            TunnelState::Idle {},
            TunnelState::Connecting { profile_id: id() },
            TunnelState::Disconnecting {},
            TunnelState::Idle {},
        ]
    );
    assert!(logs.text().contains("signal_ignored"), "{}", logs.text());
    h.finish().await;
}

/// R10 sibling: a `Disconnect` after the child was reaped but before its exit is reported (pipes
/// still held) arms no teardown timer, so the reply is `Clean`, not a later stage.
#[tokio::test]
async fn disconnect_during_drain_grace_is_clean() {
    let logs = capture_logs();
    let fake = FakeDir::new(&["output", "orphan", "exit=3"]);
    fake.set_output(b"", b"");
    let mut cfg = config_for(&fake, FAST);
    cfg.drain_grace = Duration::from_millis(1500);
    let (tunnel, _actor) = spawn(cfg);
    let h = H { fake, tunnel };
    let pid = h.running().await;
    let end = Instant::now() + FAKE_WAIT;
    while !logs.text().contains("tunnel_exited") {
        assert!(Instant::now() < end, "never reaped");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        h.disconnect().await,
        Reply::Disconnected {
            how: Teardown::Clean
        }
    );
    assert!(!logs.text().contains("teardown_killed"), "{}", logs.text());
    let orphan = h.fake.orphan_pid(pid).unwrap();
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(orphan).unwrap()),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();
    h.finish().await;
}
