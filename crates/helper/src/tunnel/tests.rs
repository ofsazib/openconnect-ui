//! The Tunnel actor against the real `fake-openconnect` (task 006 T20–T35, T57). Each test runs
//! on a current-thread runtime, so the actor's log events land in `capture_logs()`.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ocui_core::ipc::{
    ExitKind, Reply, Secret, Teardown, TunnelCommand, TunnelError, TunnelState, UnavailableReason,
    WirePassword,
};
use ocui_core::openconnect::{AuthInput, args};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_test_support::capture_logs;
use ocui_test_support::fake::{FAKE_WAIT, FakeDir};

use super::{TeardownTimers, TunnelConfig, TunnelHandle, spawn};
use crate::platform::openconnect::verify_in;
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
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "https://vpn.example.com".into(),
        protocol: Some("gp".into()),
        username: "alice".into(),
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
    TunnelConfig::new(Arc::new(move || verify_in(&pins, me())), timers)
}

fn start(modes: &[&str], timers: TeardownTimers) -> H {
    let fake = FakeDir::new(modes);
    let (tunnel, _actor) = spawn(config_for(&fake, timers));
    H { fake, tunnel }
}

impl H {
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

/// T20, T57: exactly 005's argv, the verified program, one env var, the password + `\n` on stdin.
#[tokio::test]
async fn valid_connect_spawns_pinned_binary_with_005_argv() {
    let h = start(&[], FAST);
    let t0 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let pid = h.running().await;
    let t1 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let r = h.fake.record(pid);
    assert_eq!(r.argv, args::build(profile().fields(), AuthInput::Password));
    assert_eq!(
        fs::canonicalize(&r.exe).unwrap(),
        fs::canonicalize(h.fake.openconnect()).unwrap()
    );
    assert_eq!(r.env, vec![OsString::from(format!("PATH={TUNNEL_PATH}"))]);
    assert_eq!(r.stdin, format!("{PW}\n").into_bytes());
    assert_eq!(h.fake.spawned(), vec![pid]);
    let TunnelState::Running { profile_id, since } = h.status().await else {
        panic!("not running")
    };
    assert_eq!(profile_id, id());
    assert!((t0..=t1).contains(&since), "{t0} <= {since} <= {t1}");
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
    assert_eq!(
        h.status().await,
        TunnelState::Exited {
            profile_id: id(),
            code_or_signal: ExitKind::Code(2)
        }
    );
    h.finish().await;
}

/// Waits until the machine has seen the child's exit (`Status` would consume `Exited`, so this
/// polls the child instead).
async fn wait_exited(h: &H) {
    let pid = *h.fake.spawned().last().unwrap();
    let end = Instant::now() + FAKE_WAIT;
    while alive(pid) {
        assert!(Instant::now() < end, "child never exited");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The pid is gone once the actor reaped it; give the actor's turn a chance to run.
    tokio::task::yield_now().await;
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
        assert_eq!(
            h.status().await,
            TunnelState::Exited {
                profile_id: id(),
                code_or_signal: kind
            },
            "{mode}"
        );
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
        if !matches!(s, TunnelState::Starting { .. }) {
            break s;
        }
        assert!(Instant::now() < end, "still starting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(
        state,
        TunnelState::Exited {
            profile_id: id(),
            code_or_signal: ExitKind::Code(7)
        }
    );
    h.finish().await;
}

/// T33: a child writing 1 MiB to stdout and stderr before reading stdin is not blocked.
#[tokio::test]
async fn chatty_child_does_not_block() {
    let h = start(&["chatty"], FAST);
    let pid = h.running().await;
    assert_eq!(h.fake.record(pid).stdin, format!("{PW}\n").into_bytes());
    assert!(matches!(h.status().await, TunnelState::Running { .. }));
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
