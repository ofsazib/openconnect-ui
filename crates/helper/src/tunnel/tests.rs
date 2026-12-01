//! The Tunnel actor against the real `fake-openconnect` (task 006 T20–T35, T57; task 007 T22–T31;
//! task 008 T02, T24–T27, T36, T38). Each test runs on a current-thread runtime, so the actor's and
//! the drains' log events land in `capture_logs()`.
//!
//! Task 007's output tests that print `Configured as` on stdout run a cookie `Connect`: that is the
//! run whose output uses 007's table (`OutputMode::Plain`); a password run uses `--printcookie`,
//! where openconnect writes progress to stderr (task 008).

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ocui_core::credentials::SessionCookie;
use ocui_core::ipc::{
    ExitKind, ExitReason, IpcError, Reply, Secret, Teardown, TunnelCommand, TunnelError,
    TunnelState, UnavailableReason, WirePassword,
};
use ocui_core::openconnect::{AuthInput, TRUST_HINT, args};
use ocui_core::profile::{Fingerprint, Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_test_support::budget;
use ocui_test_support::capture_logs;
use ocui_test_support::fake::FakeDir;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use super::{StreamEvent, Subscription, TeardownTimers, TunnelConfig, TunnelHandle, spawn};
use crate::platform::openconnect::{verify_in_unchecked, verify_in_unhurried};
use crate::platform::process::TUNNEL_PATH;

const PW: &str = "PLANTED-pw-006 x";
const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";

/// The bound of each wait on the fake or the actor in these tests and their `otp_tests` and
/// `suspend` submodules (task 041): `budget::TEST_WAIT` (110 s). A wait that starts with a
/// `Connect` or probe covers its `--version` run (at most `budget::VERSION_RUN`, 60 s) and the
/// fake's start; the bound still ends before nextest's per-test budget. A safety net, not a
/// timing assumption.
const WAIT: Duration = budget::TEST_WAIT;

/// The probe deadline of the tests whose subject is not the deadline (task 041): 40 s, what is
/// left of [`WAIT`] after a `--version` run, less 10 s; `probe_deadline_both_sides` keeps its
/// own short deadline.
const NO_LOAD_PROBE: Duration =
    Duration::from_secs(budget::TEST_WAIT.as_secs() - budget::VERSION_RUN.as_secs() - 10);

const _: () = assert!(
    budget::VERSION_RUN.as_secs() + NO_LOAD_PROBE.as_secs() < WAIT.as_secs(),
    "a --version run plus a probe must end within one wait"
);

const FAST: TeardownTimers = TeardownTimers {
    sighup_wait: Duration::from_millis(300),
    sigint_wait: Duration::from_millis(300),
    sigterm_wait: Duration::from_millis(300),
};

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// The copy's priority file pair (task 031.02), written here and not imported.
const PRIORITY: &str = "GNUTLS_SYSTEM_PRIORITY_FILE=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/gnutls-config";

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
        auth: None,
        routing: ocui_core::profile::RoutingInput::default(),
        dns: ocui_core::profile::DnsInput::default(),
        allow_lan: false,
        kill_switch: false,
    })
    .unwrap();
    Profile::new(ProfileId::parse(ID).unwrap(), fields)
}

fn id() -> ProfileId {
    ProfileId::parse(ID).unwrap()
}

/// A Session cookie `Connect` (task 008): output in 007's table.
fn cookie_cmd(v: &str) -> TunnelCommand {
    TunnelCommand::Connect {
        profile: profile(),
        secret: Secret::Cookie(SessionCookie::from_bytes(v.as_bytes()).unwrap()),
    }
}

const COOKIE: &str = "PLANTED-cookie-008; F5_ST=x";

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

/// The config of a test whose subject is not the copy check: `verify_in_unchecked` (the copy's
/// paths with no copy check, then `--version`), so the copy check's reads, hashing and deadline
/// are not on the test's path (task 041).
fn config_for(fake: &FakeDir, timers: TeardownTimers) -> TunnelConfig {
    let pins = fake.pins();
    TunnelConfig::new(Arc::new(move || verify_in_unchecked(&pins)), timers)
}

/// The config of a test whose subject is a copy-check refusal: the real copy check with the
/// tests' budget deadline (`verify_in_unhurried`, task 041).
fn config_checked_for(fake: &FakeDir, timers: TeardownTimers) -> TunnelConfig {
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
            Reply::Status { state, .. } => state,
            other => panic!("not a status: {other:?}"),
        }
    }

    async fn disconnect(&self) -> Reply {
        self.call(TunnelCommand::Disconnect).await
    }

    /// Waits (without blocking the runtime) for the one spawned run to write `name`.
    async fn wait_for(&self, name: &str) -> u32 {
        let end = Instant::now() + WAIT;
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

    /// Waits for a run other than those in `seen` to write `name`.
    async fn wait_new(&self, name: &str, seen: &[u32]) -> u32 {
        let end = Instant::now() + WAIT;
        loop {
            if let Some(pid) = self
                .fake
                .spawned()
                .into_iter()
                .find(|p| !seen.contains(p) && self.fake.has(*p, name))
            {
                return pid;
            }
            assert!(Instant::now() < end, "no new run wrote {name}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Connects and waits until the fake has read stdin (its signal handlers are set by then).
    async fn running(&self) -> u32 {
        assert_eq!(self.connect().await, Reply::Connecting { profile_id: id() });
        self.wait_for("ready").await
    }

    /// As [`H::running`], with a Session cookie `Connect`.
    async fn running_cookie(&self) -> u32 {
        assert_eq!(
            self.call(cookie_cmd(COOKIE)).await,
            Reply::Connecting { profile_id: id() }
        );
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

/// T20, T57: exactly 005's argv, the verified program, the four env vars of `apply_tunnel_env`
/// (task 031.02: with the copy's `GNUTLS_SYSTEM_PRIORITY_FILE`)
/// (besides the coverage runtime's `LLVM_PROFILE*` / `__LLVM_PROFILE*`), the password + `\n` on stdin.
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
        vec![
            OsString::from(PRIORITY),
            OsString::from("LC_ALL=C"),
            OsString::from("OCUI_DNS_MODE=server"),
            OsString::from("OCUI_ROUTING_MODE=server"),
            OsString::from(format!("PATH={TUNNEL_PATH}")),
            OsString::from("STDBUF1=L"),
        ]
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
    // Task 008 (review r1 finding 1): every `Secret` kind × every running kind.
    type Row = (&'static str, bool, fn() -> TunnelCommand);
    let rows: [Row; 4] = [
        ("password while password run", false, || connect_cmd(PW)),
        ("cookie while password run", false, || cookie_cmd(COOKIE)),
        ("password while cookie run", true, || connect_cmd(PW)),
        ("cookie while cookie run", true, || cookie_cmd(COOKIE)),
    ];
    for (name, cookie_run, second) in rows {
        let h = start(&[], FAST);
        if cookie_run {
            h.running_cookie().await;
        } else {
            h.running().await;
        }
        assert_eq!(
            h.call(second()).await,
            Reply::Refused {
                error: TunnelError::AlreadyConnected
            },
            "{name}"
        );
        assert_eq!(h.fake.spawned().len(), 1, "{name}");
        assert_eq!(h.fake.version_runs(), 1, "{name}");
        h.finish().await;
    }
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
        sighup_wait: Duration::from_secs(5),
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
        sighup_wait: Duration::from_secs(5),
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
    assert_eq!(norm(h.status().await), exited(ExitKind::Code(2)));
    h.finish().await;
}

/// Waits until the machine has reported the child's exit (`Status` would consume `Exited`, so
/// this watches a subscription instead).
async fn wait_exited(h: &H) -> TunnelState {
    let Subscription {
        first, mut events, ..
    } = h.subscribe().await;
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

/// `Exited` of a run that never reported its address, with `at` zeroed (compare through
/// [`norm`]).
fn exited_with(reason: ExitReason) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(),
        reason,
        at: 0,
        was_connected: false,
    }
}

/// `Exited` of a run that had reported its address, with `at` zeroed.
fn exited_up(reason: ExitReason) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(),
        reason,
        at: 0,
        was_connected: true,
    }
}

/// Task 010 T12c: an `Exited` state's `at` is a current Unix time (after the suite's lower
/// bound, not after now); returns the state with `at` zeroed. Other states pass unchanged.
fn norm(state: TunnelState) -> TunnelState {
    match state {
        TunnelState::Exited {
            profile_id,
            reason,
            at,
            was_connected,
        } => {
            assert!((1_700_000_000..=now()).contains(&at), "at = {at}");
            TunnelState::Exited {
                profile_id,
                reason,
                at: 0,
                was_connected,
            }
        }
        other => other,
    }
}

/// The next published state (bounded by `WAIT`).
async fn next(events: &mut tokio::sync::broadcast::Receiver<StreamEvent>) -> TunnelState {
    match tokio::time::timeout(WAIT, events.recv())
        .await
        .expect("no event within WAIT")
        .unwrap()
    {
        StreamEvent::State(state) => state,
        other @ (StreamEvent::OtpRequested { .. } | StreamEvent::KillSwitch(_)) => {
            panic!("not a state: {other:?}")
        }
    }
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
        assert_eq!(norm(h.status().await), exited(kind), "{mode}");
        assert_eq!(h.status().await, TunnelState::Idle {}, "{mode}");
        assert_eq!(h.connect().await, Reply::Connecting { profile_id: id() });
        assert_eq!(h.fake.version_runs(), 2, "{mode}");
        h.finish().await;
    }
}

/// T30: `verify()` refuses → `OpenconnectUnavailable { Pin }`, nothing ran.
#[tokio::test]
async fn verify_failure_is_unavailable_and_spawns_nothing() {
    let fake = FakeDir::new(&[]);
    let (tunnel, _actor) = spawn(config_checked_for(&fake, FAST));
    let h = H { fake, tunnel };
    fs::set_permissions(h.fake.openconnect(), fs::Permissions::from_mode(0o775)).unwrap();
    assert_eq!(
        h.connect().await,
        Reply::Refused {
            error: TunnelError::OpenconnectUnavailable {
                reason: UnavailableReason::CopyInvalid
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
        let end = Instant::now() + WAIT;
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
    let end = Instant::now() + WAIT;
    let state = loop {
        let s = h.status().await;
        if !matches!(s, TunnelState::Connecting { .. }) {
            break s;
        }
        assert!(Instant::now() < end, "still starting");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(norm(state), exited(ExitKind::Code(7)));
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
        let end = Instant::now() + WAIT;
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
    let Subscription {
        first, mut events, ..
    } = h.subscribe().await;
    assert_eq!(first, TunnelState::Idle {});
    h.running_cookie().await;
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
        norm(next(&mut events).await),
        exited_up(ExitReason::CookieRejected)
    );
    assert_eq!(
        norm(h.status().await),
        exited_up(ExitReason::CookieRejected)
    );
    assert_eq!(next(&mut events).await, TunnelState::Idle {});
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    h.finish().await;
}

/// T23: each failure shape on stderr, then the exit, gives its reason (10 runs each: the drains
/// are read before the exit is fed). One fake copy serves all 70 runs (task 041: a fresh copy
/// per run, each a new executable's first run, took 43-49 s alone, KF-007); each run is a run not
/// seen before, and its `Exited` is consumed through `Status` before the next `Connect`.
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
    let h = start(&[], FAST);
    for (stderr, exit, want) in rows {
        h.fake.set_modes(&["output", exit]);
        h.fake.set_output(b"", stderr.as_bytes());
        for run in 0..10 {
            let seen = h.fake.spawned();
            assert_eq!(h.connect().await, Reply::Connecting { profile_id: id() });
            h.wait_new("ready", &seen).await;
            assert_eq!(norm(wait_exited(&h).await), want, "{stderr:?} run {run}");
            assert_eq!(norm(h.status().await), want, "{stderr:?} run {run}");
            assert_eq!(
                h.status().await,
                TunnelState::Idle {},
                "{stderr:?} run {run}"
            );
        }
    }
    assert_eq!(h.fake.spawned().len(), 70);
    h.finish().await;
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
    assert_eq!(
        norm(wait_exited(&h).await),
        exited_with(ExitReason::AuthFailed)
    );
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
        h.running_cookie().await;
        let mut idle = h.subscribe().await;
        assert_eq!(idle.first, TunnelState::Connecting { profile_id: id() });
        h.fake.open_output_gate();
        let last = format!("10.0.{}.{}", n / 256, n % 256);
        let end = Instant::now() + WAIT;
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
                let StreamEvent::State(TunnelState::Connected { ip, .. }) =
                    idle.events.try_recv().unwrap()
                else {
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
    assert_eq!(norm(wait_exited(&h).await), want);
    let mut b = h.subscribe().await;
    let mut c = h.subscribe().await;
    assert_eq!(norm(b.first), want);
    assert_eq!(norm(c.first), want);
    assert_eq!(norm(h.status().await), want);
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
        secret: Secret::Cookie(SessionCookie::from_bytes(COOKIE.as_bytes()).unwrap()),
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
        norm(states.last().unwrap().clone()),
        exited_up(ExitReason::CertUntrusted { pin: pin(PIN) })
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
        COOKIE,
        "PLANTED",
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
    let Subscription {
        first, mut events, ..
    } = h.subscribe().await;
    assert_eq!(first, TunnelState::Idle {});
    h.running_cookie().await;
    assert_eq!(
        next(&mut events).await,
        TunnelState::Connecting { profile_id: id() }
    );
    assert_eq!(norm(next(&mut events).await), exited(ExitKind::Code(1)));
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
        sighup_wait: Duration::from_secs(5),
        sigint_wait: Duration::from_secs(5),
        sigterm_wait: Duration::from_secs(5),
    };
    let h = start(&["output-gate", "slow-int"], slow);
    h.fake
        .set_output(b"Configured as 1.2.3.4, with SSL connected\n", b"");
    let Subscription {
        first, mut events, ..
    } = h.subscribe().await;
    h.running_cookie().await;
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
    let end = Instant::now() + WAIT;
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

/// Waits (without blocking the runtime) until `cond` holds.
async fn until(what: &str, mut cond: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !cond() {
        assert!(Instant::now() < end, "never: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn next_cookie(sub: &mut Subscription) -> super::CookieIssued {
    tokio::time::timeout(WAIT, sub.cookies.recv())
        .await
        .expect("no cookie in time")
        .expect("cookie queue closed")
}

fn cookie_line(v: &str) -> Vec<u8> {
    format!("{v}\n").into_bytes()
}

/// T2 (task 031.02, AC1, Idle/Connect): a password and a cookie `Connect` of a pinned Profile
/// spawn openconnect with `--servercert=<the pin>` directly followed by `--no-system-trust`, and
/// no `--cafile`.
#[tokio::test]
async fn pinned_connects_carry_the_pin_and_no_system_trust() {
    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
    let mut input = profile().fields().to_input();
    input.server_fingerprint = Some(PIN.into());
    let pinned = Profile::new(
        ProfileId::parse(ID).unwrap(),
        ProfileFields::parse(&input).unwrap(),
    );
    let h = start(&[], FAST);
    let mut seen = Vec::new();
    for secret in [
        Secret::Password(WirePassword::parse(PW.into()).unwrap()),
        Secret::Cookie(SessionCookie::from_bytes(COOKIE.as_bytes()).unwrap()),
    ] {
        let auth = secret.auth();
        assert_eq!(
            h.call(TunnelCommand::Connect {
                profile: pinned.clone(),
                secret,
            })
            .await,
            Reply::Connecting { profile_id: id() }
        );
        let pid = h.wait_new("ready", &seen).await;
        seen.push(pid);
        let r = h.fake.record(pid);
        assert_eq!(r.argv, args::build(pinned.fields(), auth));
        let argv: Vec<String> = r
            .argv
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let at = argv
            .iter()
            .position(|t| *t == format!("--servercert={PIN}"))
            .unwrap();
        assert_eq!(argv[at + 1], "--no-system-trust", "{auth:?}");
        assert_eq!(
            argv.iter()
                .filter(|t| t.starts_with("--servercert"))
                .count(),
            1
        );
        assert!(argv.iter().all(|t| !t.starts_with("--cafile")), "{auth:?}");
        h.disconnect().await;
    }
    h.finish().await;
}

/// T02 (AC1, §13.1): a password run records `--passwd-on-stdin --printcookie` and the password;
/// a cookie run records `--cookie-on-stdin` only and the cookie + `\n` on stdin.
#[tokio::test]
async fn password_and_cookie_connects_record_their_argv() {
    let h = start(&[], FAST);
    let pid = h.running().await;
    let r = h.fake.record(pid);
    assert_eq!(r.argv, args::build(profile().fields(), AuthInput::Password));
    let argv: Vec<String> = r
        .argv
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(
        argv.contains(&"--printcookie".to_owned())
            && argv.contains(&"--passwd-on-stdin".to_owned())
    );
    assert_eq!(r.stdin, format!("{PW}\n").into_bytes());
    h.disconnect().await;
    assert_eq!(
        h.call(cookie_cmd(COOKIE)).await,
        Reply::Connecting { profile_id: id() }
    );
    let pid = h.wait_new("ready", &[pid]).await;
    let r = h.fake.record(pid);
    assert_eq!(r.argv, args::build(profile().fields(), AuthInput::Cookie));
    let argv: Vec<String> = r
        .argv
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(argv.contains(&"--cookie-on-stdin".to_owned()));
    assert!(!argv.contains(&"--printcookie".to_owned()));
    assert!(!argv.contains(&"--passwd-on-stdin".to_owned()));
    assert_eq!(r.stdin, format!("{COOKIE}\n").into_bytes());
    assert_eq!(
        r.env_without_coverage(),
        vec![
            OsString::from(PRIORITY),
            OsString::from("LC_ALL=C"),
            OsString::from("OCUI_DNS_MODE=server"),
            OsString::from("OCUI_ROUTING_MODE=server"),
            OsString::from(format!("PATH={TUNNEL_PATH}")),
            OsString::from("STDBUF1=L"),
        ]
    );
    h.finish().await;
}

/// T24 (AC7): each subscriber gets the cookie; afterwards no copy is left in the Helper. T06's
/// stderr `Configured as` still gives `Connected` in a password run.
#[tokio::test]
async fn cookie_fans_out_then_helper_holds_none() {
    let h = start(&["output-gate"], FAST);
    h.fake.set_output(
        &cookie_line(COOKIE),
        b"Configured as 10.0.0.1, with SSL connected and DTLS in progress\n",
    );
    let mut a = h.subscribe().await;
    let mut b = h.subscribe().await;
    h.running().await;
    h.fake.open_output_gate();
    for sub in [&mut a, &mut b] {
        let got = next_cookie(sub).await;
        assert_eq!(got.profile_id, id());
        assert_eq!(
            ocui_core::redact::ExposeSecret::expose_secret(&got.cookie),
            COOKIE
        );
    }
    assert_eq!(ocui_core::credentials::live_cookies(), 0);
    assert_eq!(h.tunnel.cookies_undelivered(), 0);
    let end = Instant::now() + WAIT;
    loop {
        if let TunnelState::Connected { ip, .. } = h.status().await {
            assert_eq!(ip.to_string(), "10.0.0.1");
            break;
        }
        assert!(Instant::now() < end, "never connected");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    h.finish().await;
}

/// T38 (fan-out timing only: the Rust fake line-buffers stdout with or without `STDBUF1`; F3/F4
/// are T38b's): the cookie reaches a subscriber while the child still runs.
#[tokio::test]
async fn cookie_arrives_before_exit() {
    let h = start(&["output"], FAST);
    h.fake.set_output(&cookie_line(COOKIE), b"");
    let mut sub = h.subscribe().await;
    let pid = h.running().await;
    let got = next_cookie(&mut sub).await;
    assert_eq!(got.profile_id, id());
    assert!(alive(pid), "the child already exited");
    assert!(!matches!(h.status().await, TunnelState::Exited { .. }));
    h.finish().await;
}

/// T25 (§8): no subscriber → counted, nothing logged about it, no copy kept.
#[tokio::test]
async fn cookie_without_subscriber_is_counted_not_logged() {
    let logs = capture_logs();
    let h = start(&["output"], FAST);
    h.fake.set_output(&cookie_line(COOKIE), b"");
    h.running().await;
    until("one undelivered", || h.tunnel.cookies_undelivered() == 1).await;
    assert_eq!(ocui_core::credentials::live_cookies(), 0);
    let text = logs.text();
    assert!(!text.contains("event=\"cookie_"), "{text}");
    assert!(
        !text.contains(COOKIE) && !text.contains("PLANTED"),
        "{text}"
    );
    h.finish().await;
}

/// T26: a subscriber that never reads holds `COOKIE_QUEUE` cookies; the next is dropped, counted.
#[tokio::test]
async fn full_cookie_queue_drops_and_counts() {
    let h = start(&["output"], FAST);
    let sub = h.subscribe().await;
    for run in 1..=super::COOKIE_QUEUE + 1 {
        h.fake.set_output(&cookie_line(&format!("ck-{run}")), b"");
        h.running().await;
        if run <= super::COOKIE_QUEUE {
            until("queued", || sub.cookies.len() == run).await;
        } else {
            until("dropped", || h.tunnel.cookies_undelivered() == 1).await;
        }
        h.disconnect().await;
    }
    assert_eq!(sub.cookies.len(), super::COOKIE_QUEUE);
    drop(sub);
    assert_eq!(ocui_core::credentials::live_cookies(), 0);
    h.finish().await;
}

/// T36 (§8): two password runs → two `CookieIssued`, in order.
#[tokio::test]
async fn two_password_runs_two_events() {
    let h = start(&["output"], FAST);
    let mut sub = h.subscribe().await;
    for v in ["first-ck", "second-ck"] {
        h.fake.set_output(&cookie_line(v), b"");
        h.running().await;
        let got = next_cookie(&mut sub).await;
        assert_eq!(
            ocui_core::redact::ExposeSecret::expose_secret(&got.cookie),
            v
        );
        h.disconnect().await;
    }
    h.finish().await;
}

/// T27 (AC6, §13.6): a planted cookie, issued by a password run and then used by a cookie run, is
/// absent from argv, env, every log line at trace and every reply but `CookieIssued`.
#[tokio::test]
async fn planted_cookie_absent_from_argv_env_logs() {
    let logs = capture_logs();
    let h = start(&["output"], FAST);
    h.fake.set_output(&cookie_line(COOKIE), b"");
    let mut sub = h.subscribe().await;
    let mut replies = vec![h.connect().await];
    let first = h.wait_for("ready").await;
    let got = next_cookie(&mut sub).await;
    replies.push(h.call(TunnelCommand::Status).await);
    replies.push(h.disconnect().await);
    h.fake
        .set_output(b"", b"Cookie was rejected by server; exiting.\n");
    replies.push(h.call(cookie_cmd(COOKIE)).await);
    let pid = h.wait_new("ready", &[first]).await;
    replies.push(h.call(TunnelCommand::Status).await);
    replies.push(h.disconnect().await);
    assert_eq!(h.fake.record(pid).stdin, format!("{COOKIE}\n").into_bytes());
    for run in [first, pid] {
        let r = h.fake.record(run);
        for t in r.argv.iter().chain(&r.env) {
            assert!(!t.to_string_lossy().contains("PLANTED"), "{t:?}");
        }
    }
    let others = String::from_utf8_lossy(&h.fake.all_recorded_except_stdin()).into_owned();
    assert!(!others.contains("PLANTED"), "{others}");
    let text = logs.text();
    assert!(text.contains("signal=\"SessionCookie\""), "{text}");
    assert!(!text.contains("PLANTED"), "{text}");
    for reply in &replies {
        let frame = ocui_core::ipc::encode(reply).unwrap();
        assert!(
            !String::from_utf8_lossy(&frame).contains("PLANTED"),
            "{reply:?}"
        );
        assert!(!format!("{reply:?}").contains("PLANTED"));
    }
    let issued = Reply::CookieIssued {
        profile_id: got.profile_id,
        cookie: got.cookie,
    };
    let frame = ocui_core::ipc::encode(&issued).unwrap();
    assert!(String::from_utf8_lossy(&frame).contains(COOKIE));
    assert!(!format!("{issued:?}").contains("PLANTED"));
    h.finish().await;
}

/// Review r1 finding 2: `CookieIssued`'s and a cookie `TunnelCommand`'s `Debug` hide the cookie.
#[test]
fn cookie_issued_debug_redacts() {
    let c = super::CookieIssued {
        profile_id: id(),
        cookie: SessionCookie::from_bytes(b"PLANTED-dbg-ck; x=1").unwrap(),
    };
    let cmd = cookie_cmd("PLANTED-cmd-ck");
    for text in [
        format!("{c:?}"),
        format!("{c:#?}"),
        format!("{cmd:?}"),
        format!("{cmd:#?}"),
    ] {
        assert!(!text.contains("PLANTED"), "{text}");
        assert!(text.contains("SessionCookie([REDACTED])"), "{text}");
    }
}

// ---- Task 013: the fingerprint probe ----

const PROBE_PIN_STR: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
const SERVER_PIN: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";
const UNTRUSTED_PIN: &str = "pin-sha256:b3RoZXItcGluLWZvci10aGUtcmFjZS10MDEzLXRzdCE=";

fn probe_cmd() -> TunnelCommand {
    TunnelCommand::Probe { profile: profile() }
}

fn mismatch_line(p: &str) -> String {
    format!(
        "None of the 1 fingerprint(s) specified via --servercert match server's certificate: {p}\n"
    )
}

fn fingerprint(p: &str) -> Reply {
    Reply::Fingerprint {
        pin: Fingerprint::try_from(p).unwrap(),
    }
}

fn probe_failed(reason: ocui_core::ipc::ProbeFailure) -> Reply {
    Reply::ProbeFailed { reason }
}

fn start_probe(modes: &[&str], deadline: Duration) -> H {
    let fake = FakeDir::new(modes);
    let (tunnel, _actor) = spawn(config_for(&fake, FAST).with_probe_deadline(deadline));
    H { fake, tunnel }
}

/// T25 (AC1, §13 line 1): the probe runs 005's `AuthInput::None` argv (the dummy pin, no secret
/// flag), an empty stdin, the tunnel environment, and replies with the mismatch line's pin.
#[tokio::test]
async fn probe_spawns_with_dummy_pin_and_empty_stdin() {
    let logs = capture_logs();
    let h = start_probe(&["output", "exit=1"], NO_LOAD_PROBE);
    h.fake.set_output(
        b"POST https://vpn.example.com/\n",
        mismatch_line(SERVER_PIN).as_bytes(),
    );
    assert_eq!(h.call(probe_cmd()).await, fingerprint(SERVER_PIN));
    let [pid] = h.fake.spawned()[..] else {
        panic!("not one spawn: {:?}", h.fake.spawned())
    };
    let r = h.fake.record(pid);
    assert_eq!(r.argv, args::build(profile().fields(), AuthInput::None));
    let argv: Vec<String> = r
        .argv
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(argv.contains(&format!("--servercert={PROBE_PIN_STR}")));
    // T3 (task 031.02, AC1, Idle/Probe): the probe trusts no CA: `--no-system-trust` right after
    // the probe pin, no `--cafile`.
    let at = argv
        .iter()
        .position(|t| *t == format!("--servercert={PROBE_PIN_STR}"))
        .unwrap();
    assert_eq!(argv[at + 1], "--no-system-trust");
    assert_eq!(argv.iter().filter(|t| *t == "--no-system-trust").count(), 1);
    assert!(argv.iter().all(|t| !t.starts_with("--cafile")));
    for flag in ["--passwd-on-stdin", "--cookie-on-stdin", "--printcookie"] {
        assert!(!argv.contains(&flag.to_owned()), "{flag}");
    }
    assert_eq!(r.stdin, b"");
    assert_eq!(
        r.env_without_coverage(),
        vec![
            OsString::from(PRIORITY),
            OsString::from("LC_ALL=C"),
            OsString::from("OCUI_DNS_MODE=server"),
            OsString::from("OCUI_ROUTING_MODE=server"),
            OsString::from(format!("PATH={TUNNEL_PATH}")),
            OsString::from("STDBUF1=L"),
        ]
    );
    assert_eq!(h.status().await, TunnelState::Idle {});
    let text = logs.text();
    assert!(text.contains("probe_ended"), "{text}");
    assert!(!text.contains(SERVER_PIN), "{text}");
    h.finish().await;
}

/// T05 (§8: both lines → the mismatch pin wins) and T27 (the `Network` rows).
#[tokio::test]
async fn probe_mismatch_wins_over_untrusted_and_failure_rows() {
    let untrusted = format!("{TRUST_HINT}\n    --servercert {UNTRUSTED_PIN}\n");
    let rows: Vec<(String, Reply)> = vec![
        (
            format!("{untrusted}{}", mismatch_line(SERVER_PIN)),
            fingerprint(SERVER_PIN),
        ),
        (
            untrusted.clone(),
            probe_failed(ocui_core::ipc::ProbeFailure::Network),
        ),
        (
            String::new(),
            probe_failed(ocui_core::ipc::ProbeFailure::Network),
        ),
        (
            mismatch_line(PROBE_PIN_STR),
            probe_failed(ocui_core::ipc::ProbeFailure::Network),
        ),
    ];
    for (stderr, want) in rows {
        let h = start_probe(&["output", "exit=1"], NO_LOAD_PROBE);
        h.fake.set_output(b"", stderr.as_bytes());
        assert_eq!(h.call(probe_cmd()).await, want, "{stderr:?}");
        h.finish().await;
    }
}

/// T26 (AC6, §13 "20 s, injected"): no mismatch line before the deadline → `Timeout`, the child
/// killed and reaped; the line before the deadline → the pin; the production deadline is 20 s.
#[tokio::test]
async fn probe_deadline_both_sides() {
    assert_eq!(super::PROBE_DEADLINE, Duration::from_secs(20));
    assert_eq!(
        TunnelConfig::new(Arc::new(|| unreachable!()), FAST).probe_deadline,
        Duration::from_secs(20)
    );
    // Silent and never exiting: the deadline ends it.
    let h = start_probe(&[], Duration::from_millis(300));
    assert_eq!(
        h.call(probe_cmd()).await,
        probe_failed(ocui_core::ipc::ProbeFailure::Timeout)
    );
    let [pid] = h.fake.spawned()[..] else {
        panic!("not one spawn")
    };
    assert!(!alive(pid), "the probe child outlived its deadline");
    h.finish().await;
    // Printed at once, never exiting: the pin, well before a long deadline; the child is killed.
    let h = start_probe(&["output"], NO_LOAD_PROBE);
    h.fake.set_output(b"", mismatch_line(SERVER_PIN).as_bytes());
    assert_eq!(h.call(probe_cmd()).await, fingerprint(SERVER_PIN));
    let [pid] = h.fake.spawned()[..] else {
        panic!("not one spawn")
    };
    assert!(!alive(pid));
    h.finish().await;
}

/// T27: `verify()` refused → `OpenconnectUnavailable`, nothing spawned.
#[tokio::test]
async fn probe_verify_refused_spawns_nothing() {
    let fake = FakeDir::new(&[]);
    fs::set_permissions(fake.openconnect(), fs::Permissions::from_mode(0o777)).unwrap();
    let (tunnel, _actor) = spawn(config_checked_for(&fake, FAST));
    let h = H { fake, tunnel };
    assert_eq!(
        h.call(probe_cmd()).await,
        Reply::Refused {
            error: TunnelError::OpenconnectUnavailable {
                reason: UnavailableReason::CopyInvalid
            }
        }
    );
    assert_eq!(h.fake.spawned(), Vec::<u32>::new());
    h.finish().await;
}

/// T28 (AC7, §8b Guard 1): a probe while a Tunnel runs → `AlreadyConnected`, no spawn.
#[tokio::test]
async fn probe_while_running_is_already_connected() {
    let h = start(&[], FAST);
    let pid = h.running().await;
    assert_eq!(
        h.call(probe_cmd()).await,
        Reply::Refused {
            error: TunnelError::AlreadyConnected
        }
    );
    assert_eq!(h.fake.spawned(), vec![pid]);
    h.disconnect().await;
    h.finish().await;
}

/// T29 (§8b Guard 1, checklist Concurrency): with one probe holding the slot, nine overlapping
/// probes are `Busy`; one spawn. Then ten at once from a barrier: exactly one runs.
#[tokio::test]
async fn ten_concurrent_probes_one_runs() {
    let h = start_probe(&["output-gate", "exit=1"], NO_LOAD_PROBE);
    h.fake.set_output(b"", mismatch_line(SERVER_PIN).as_bytes());
    let first = {
        let t = h.tunnel.clone();
        tokio::spawn(async move { t.call(probe_cmd()).await.unwrap() })
    };
    h.wait_for("ready").await;
    let others = (0..9).map(|_| {
        let t = h.tunnel.clone();
        tokio::spawn(async move { t.call(probe_cmd()).await.unwrap() })
    });
    let others: Vec<Reply> = futures_join(others.collect()).await;
    assert_eq!(
        others,
        vec![
            Reply::Refused {
                error: TunnelError::Busy
            };
            9
        ]
    );
    assert_eq!(h.fake.spawned().len(), 1);
    h.fake.open_output_gate();
    assert_eq!(first.await.unwrap(), fingerprint(SERVER_PIN));
    h.finish().await;

    // Ten released together: every call is answered or holds the slot before the gate opens.
    let h = start_probe(&["output-gate", "exit=1"], NO_LOAD_PROBE);
    h.fake.set_output(b"", mismatch_line(SERVER_PIN).as_bytes());
    let barrier = Arc::new(tokio::sync::Barrier::new(10));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    for _ in 0..10 {
        let t = h.tunnel.clone();
        let b = Arc::clone(&barrier);
        let tx = tx.clone();
        tokio::spawn(async move {
            b.wait().await;
            let _ = tx.send(t.call(probe_cmd()).await.unwrap());
        });
    }
    let mut replies = Vec::new();
    for _ in 0..9 {
        replies.push(rx.recv().await.unwrap());
    }
    assert_eq!(
        replies,
        vec![
            Reply::Refused {
                error: TunnelError::Busy
            };
            9
        ]
    );
    h.wait_for("ready").await;
    assert_eq!(h.fake.spawned().len(), 1);
    h.fake.open_output_gate();
    assert_eq!(rx.recv().await.unwrap(), fingerprint(SERVER_PIN));
    assert_eq!(h.fake.spawned().len(), 1);
    h.finish().await;
}

async fn futures_join(handles: Vec<tokio::task::JoinHandle<Reply>>) -> Vec<Reply> {
    let mut out = Vec::new();
    for h in handles {
        out.push(h.await.unwrap());
    }
    out
}

/// T30 (R3): `Connect` → `Busy`, `Disconnect` → `NotConnected`, `Status` → `Idle` during a
/// probe; after it the slot is free.
#[tokio::test]
async fn connect_disconnect_status_during_probe() {
    let h = start_probe(&["output-gate", "exit=1"], NO_LOAD_PROBE);
    h.fake.set_output(b"", mismatch_line(SERVER_PIN).as_bytes());
    let first = {
        let t = h.tunnel.clone();
        tokio::spawn(async move { t.call(probe_cmd()).await.unwrap() })
    };
    h.wait_for("ready").await;
    assert_eq!(
        h.connect().await,
        Reply::Refused {
            error: TunnelError::Busy
        }
    );
    assert_eq!(
        h.disconnect().await,
        Reply::Refused {
            error: TunnelError::NotConnected
        }
    );
    assert_eq!(h.status().await, TunnelState::Idle {});
    assert_eq!(h.fake.spawned().len(), 1);
    h.fake.open_output_gate();
    assert_eq!(first.await.unwrap(), fingerprint(SERVER_PIN));
    let seen = h.fake.spawned();
    assert_eq!(h.connect().await, Reply::Connecting { profile_id: id() });
    h.wait_new("ready", &seen).await;
    h.disconnect().await;
    h.finish().await;
}

/// T31: the Helper stopping during a probe → `ProbeFailed { Shutdown }`, the child reaped.
#[tokio::test]
async fn shutdown_during_probe() {
    let h = start_probe(&[], NO_LOAD_PROBE);
    let first = {
        let t = h.tunnel.clone();
        tokio::spawn(async move { t.call(probe_cmd()).await.unwrap() })
    };
    let pid = h.wait_for("ready").await;
    h.tunnel.shutdown().await;
    assert_eq!(
        first.await.unwrap(),
        probe_failed(ocui_core::ipc::ProbeFailure::Shutdown)
    );
    assert!(!alive(pid));
}

/// T32 (Guard 3 through the Helper): a password run whose stderr carries the TLS-passed line and
/// then a spoofed mismatch line ends `Exited`, not `CertMismatch`; without the TLS line the real
/// mismatch line still sets the reason.
#[tokio::test]
async fn banner_spoof_after_tls_line_is_ignored() {
    let tls = "Connected to HTTPS on vpn.example.com with ciphersuite (TLS1.3)-(AES-256-GCM)\n";
    let rows = [
        (
            format!("{tls}{}", mismatch_line(SERVER_PIN)),
            exited(ExitKind::Code(1)),
        ),
        (
            mismatch_line(SERVER_PIN),
            exited_with(ExitReason::CertMismatch {
                pin: Fingerprint::try_from(SERVER_PIN).unwrap(),
            }),
        ),
    ];
    for (stderr, want) in rows {
        let h = start(&["output", "exit=1"], FAST);
        h.fake.set_output(b"", stderr.as_bytes());
        h.running().await;
        assert_eq!(norm(wait_exited(&h).await), want, "{stderr:?}");
        h.finish().await;
    }
}
/// Task 041: the waits and the probe deadline of these tests come from the shared budget: the
/// wait is `TEST_WAIT` (110 s), the probe deadline 40 s, and a `--version` run plus a probe end
/// within one wait, which ends within nextest's per-test budget.
#[test]
fn waits_come_from_the_budget() {
    assert_eq!(WAIT, budget::TEST_WAIT);
    assert_eq!(WAIT, Duration::from_secs(110));
    assert_eq!(NO_LOAD_PROBE, Duration::from_secs(40));
    assert!(budget::VERSION_RUN + NO_LOAD_PROBE < WAIT);
    assert!(WAIT < budget::PER_TEST);
}

#[path = "otp_tests.rs"]
mod otp_tests;
#[path = "suspend_tests.rs"]
mod suspend;
