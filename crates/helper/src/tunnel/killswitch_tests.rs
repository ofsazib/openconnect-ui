//! Task 032 T20–T25: the Tunnel actor with the kill-switch worker over the fake pfctl and the
//! real `fake-openconnect`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ocui_core::ipc::{Reply, Secret, TunnelCommand, TunnelError, TunnelState, WirePassword};
use ocui_core::killswitch::{ANCHOR, KillSwitchStatus};
use ocui_core::profile::{Profile, ProfileFields, ProfileId, ProfileInput};
use ocui_test_support::fake::{FAKE_WAIT, FakeDir};
use ocui_test_support::fake_pf::{FakePf, PF_WAIT};

use super::{StreamEvent, TeardownTimers, TunnelConfig, TunnelHandle, spawn};
use crate::killswitch::{self, KillSwitchConfig};
use crate::platform::openconnect::verify_in_unhurried;

const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";
const FAST: TeardownTimers = TeardownTimers {
    sighup_wait: Duration::from_millis(300),
    sigint_wait: Duration::from_millis(300),
    sigterm_wait: Duration::from_millis(300),
};

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn id() -> ProfileId {
    ProfileId::parse(ID).unwrap()
}

fn profile(url: &str, kill_switch: bool, allow_lan: bool) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: url.into(),
        username: "alice".into(),
        kill_switch,
        allow_lan,
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(), fields)
}

fn connect(p: Profile) -> TunnelCommand {
    TunnelCommand::Connect {
        profile: p,
        secret: Secret::Password(WirePassword::parse("pw".to_owned().into()).unwrap()),
    }
}

struct K {
    fake: FakeDir,
    pf: FakePf,
    tunnel: TunnelHandle,
}

fn start_with(modes: &[&str], cfg: impl FnOnce(TunnelConfig) -> TunnelConfig) -> K {
    let fake = FakeDir::new(modes);
    let pf = FakePf::new();
    let pins = fake.pins();
    let ks = killswitch::spawn(&KillSwitchConfig::Test {
        dir: pf.dir().to_owned(),
        owner: me(),
    });
    let config = TunnelConfig::new(Arc::new(move || verify_in_unhurried(&pins, me())), FAST)
        .with_kill_switch(ks);
    let (tunnel, _actor) = spawn(cfg(config));
    K { fake, pf, tunnel }
}

fn start(modes: &[&str]) -> K {
    start_with(modes, |c| c)
}

impl K {
    async fn call(&self, cmd: TunnelCommand) -> Reply {
        self.tunnel.call(cmd).await.unwrap()
    }

    fn pf_lines(&self) -> Vec<String> {
        self.pf
            .log()
            .into_iter()
            .filter(|l| l.starts_with("pfctl"))
            .collect()
    }

    fn count(&self, line: &str) -> usize {
        self.pf_lines().iter().filter(|l| *l == line).count()
    }

    /// Waits until `Status` reports `want` as the kill switch (the worker's status reaches the
    /// actor through a channel).
    async fn kill_switch_is(&self, want: KillSwitchStatus) {
        let end = Instant::now() + PF_WAIT;
        loop {
            if let Reply::Status { kill_switch, .. } = self.call(TunnelCommand::Status).await
                && kill_switch == want
            {
                return;
            }
            assert!(Instant::now() < end, "kill switch never {want:?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn spawned_ready(&self) -> u32 {
        let end = Instant::now() + FAKE_WAIT;
        loop {
            if let Some(&pid) = self.fake.spawned().last()
                && self.fake.has(pid, "ready")
            {
                return pid;
            }
            assert!(Instant::now() < end, "no run became ready");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn wait_state(&self, pred: impl Fn(&TunnelState) -> bool) {
        let end = Instant::now() + PF_WAIT;
        loop {
            if let Reply::Status { state, .. } = self.call(TunnelCommand::Status).await
                && pred(&state)
            {
                return;
            }
            assert!(Instant::now() < end, "state never reached");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn finish(self) {
        self.tunnel.shutdown().await;
    }
}

fn load() -> String {
    format!("pfctl -a {ANCHOR} -f -")
}

fn flush() -> String {
    format!("pfctl -a {ANCHOR} -F rules")
}

/// T20 (AC2, §13 ordering): `-E`, the state file and `-f -` come before openconnect is spawned;
/// openconnect's argv holds `--resolve=<host>:<the first passed gateway>`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kill_switch_rules_and_state_before_spawn() {
    let k = start(&[]);
    k.pf.gate("f");
    let tunnel = k.tunnel.clone();
    let call = tokio::spawn(async move {
        tunnel
            .call(connect(profile("https://localhost:8443", true, false)))
            .await
    });
    let pf = &k.pf;
    tokio::task::block_in_place(|| pf.wait_for_line("stalled f"));
    assert_eq!(
        k.fake.spawned(),
        Vec::<u32>::new(),
        "spawned before the load finished"
    );
    assert!(k.pf.state_file().exists(), "state written before the load");
    assert_eq!(k.pf_lines()[0], "pfctl -E");
    tokio::task::block_in_place(|| pf.open_gate("f"));
    assert_eq!(
        call.await.unwrap(),
        Some(Reply::Connecting { profile_id: id() })
    );
    let pid = k.spawned_ready().await;
    let argv: Vec<String> = k
        .fake
        .record(pid)
        .argv
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let resolve = argv
        .iter()
        .find_map(|a| a.strip_prefix("--resolve=localhost:"))
        .unwrap_or_else(|| panic!("{argv:?}"));
    let rules = k.pf.loads().pop().unwrap();
    assert!(
        rules.contains(&format!(" to {resolve} port 8443 ")),
        "{resolve} not passed: {rules}"
    );
    k.kill_switch_is(KillSwitchStatus::Active).await;
    k.finish().await;
}

/// T21 (AC2 failure): each failing arm → `Refused { KillSwitchFailed }`, nothing spawned, state
/// `Idle`; a token taken is released and no state file is left.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn arm_failure_spawns_nothing() {
    for key in ["E", "f"] {
        let k = start(&[]);
        k.pf.fail(key, true);
        let r = k
            .call(connect(profile("https://203.0.113.7", true, false)))
            .await;
        assert_eq!(
            r,
            Reply::Refused {
                error: TunnelError::KillSwitchFailed
            },
            "{key}"
        );
        assert_eq!(k.fake.spawned(), Vec::<u32>::new(), "{key}");
        assert!(!k.pf.state_file().exists(), "{key}");
        if key == "f" {
            assert_eq!(k.count("pfctl -X 101"), 1, "{key}");
        }
        k.wait_state(|s| *s == TunnelState::Idle {}).await;
        k.kill_switch_is(KillSwitchStatus::Inactive).await;
        k.finish().await;
    }
    // A stall past the arm wait: refused, nothing spawned (the arm finishes later, Known
    // limit 16).
    let k = start_with(&[], |c| c.with_arm_wait(Duration::from_millis(300)));
    k.pf.gate("E");
    let r = k
        .call(connect(profile("https://203.0.113.7", true, false)))
        .await;
    assert_eq!(
        r,
        Reply::Refused {
            error: TunnelError::KillSwitchFailed
        }
    );
    assert_eq!(k.fake.spawned(), Vec::<u32>::new());
    let pf = &k.pf;
    tokio::task::block_in_place(|| pf.open_gate("E"));
    k.finish().await;
}

/// T22 (AC3, OS states sleep): the rules stay through `Exited`, a reconnect and `Suspend`; a
/// `Disconnect` flushes, releases, deletes and publishes `Inactive`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rules_kept_through_exit_reconnect_suspend_removed_on_disconnect() {
    let k = start(&["exit=2"]);
    let mut sub = k.tunnel.subscribe().await.unwrap().unwrap();
    let p = || profile("https://203.0.113.7", true, false);
    assert_eq!(
        k.call(connect(p())).await,
        Reply::Connecting { profile_id: id() }
    );
    k.wait_state(|s| matches!(s, TunnelState::Exited { .. } | TunnelState::Idle {}))
        .await;
    assert_eq!(k.count(&flush()), 0, "no flush after Exited");
    assert!(k.pf.state_file().exists());
    // A reconnect: the same Profile reuses the gateways: no new -E, one more load.
    assert_eq!(
        k.call(connect(p())).await,
        Reply::Connecting { profile_id: id() }
    );
    assert_eq!(k.count("pfctl -E"), 1);
    assert_eq!(k.count(&load()), 2);
    k.wait_state(|s| matches!(s, TunnelState::Exited { .. } | TunnelState::Idle {}))
        .await;
    // Suspend refused (NotConnected) or not, the rules stay.
    let _ = k.call(TunnelCommand::Suspend).await;
    assert!(k.pf.state_file().exists());
    let before = k.count(&flush());
    let _ = k.call(TunnelCommand::Disconnect).await;
    k.kill_switch_is(KillSwitchStatus::Inactive).await;
    assert_eq!(k.count(&flush()), before + 1);
    assert_eq!(k.count("pfctl -X 101"), 1);
    assert!(!k.pf.state_file().exists());
    let mut saw = Vec::new();
    while let Ok(e) = sub.events.try_recv() {
        if let StreamEvent::KillSwitch(s) = e {
            saw.push(s);
        }
    }
    assert_eq!(saw, [KillSwitchStatus::Active, KillSwitchStatus::Inactive]);
    k.finish().await;
}

/// T22 (Suspend while running): a `Suspend` of a running Tunnel runs no pfctl.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suspend_keeps_the_rules() {
    let k = start(&[]);
    assert_eq!(
        k.call(connect(profile("https://203.0.113.7", true, false)))
            .await,
        Reply::Connecting { profile_id: id() }
    );
    k.spawned_ready().await;
    let before = k.pf_lines();
    let _ = k.call(TunnelCommand::Suspend).await;
    k.wait_state(|s| matches!(s, TunnelState::Suspended { .. }))
        .await;
    assert_eq!(k.pf_lines(), before);
    assert!(k.pf.state_file().exists());
    k.finish().await;
}

/// T23 (OS states network change): a `Kick` reloads the rules of an `allow_lan` switch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn kick_reloads_lan_nets() {
    let k = start(&["exit=2"]);
    assert_eq!(
        k.call(connect(profile("https://203.0.113.7", true, true)))
            .await,
        Reply::Connecting { profile_id: id() }
    );
    k.kill_switch_is(KillSwitchStatus::Active).await;
    assert_eq!(k.count(&load()), 1);
    let _ = k.call(TunnelCommand::Kick).await;
    let end = Instant::now() + PF_WAIT;
    while k.count(&load()) < 2 {
        assert!(Instant::now() < end, "no reload after the Kick");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let rules = k.pf.loads().pop().unwrap();
    assert!(rules.contains("224.0.0.0/4"), "{rules}");
    // Without allow_lan a Kick loads nothing.
    let k2 = start(&["exit=2"]);
    let _ = k2
        .call(connect(profile("https://203.0.113.7", true, false)))
        .await;
    k2.kill_switch_is(KillSwitchStatus::Active).await;
    let _ = k2.call(TunnelCommand::Kick).await;
    let _ = k2.call(TunnelCommand::Status).await;
    assert_eq!(k2.count(&load()), 1);
    k.finish().await;
    k2.finish().await;
}

/// T24 (D5): a `Connect` without the kill switch clears an active one before openconnect starts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connect_without_kill_switch_clears_active() {
    let k = start(&["exit=2"]);
    let _ = k
        .call(connect(profile("https://203.0.113.7", true, false)))
        .await;
    k.wait_state(|s| matches!(s, TunnelState::Exited { .. } | TunnelState::Idle {}))
        .await;
    let runs = k.fake.spawned().len();
    k.pf.gate("F");
    let tunnel = k.tunnel.clone();
    let call = tokio::spawn(async move {
        tunnel
            .call(connect(profile("https://203.0.113.7", false, false)))
            .await
    });
    let pf = &k.pf;
    tokio::task::block_in_place(|| pf.wait_for_line("stalled F"));
    assert_eq!(k.fake.spawned().len(), runs, "spawned before the clear");
    tokio::task::block_in_place(|| pf.open_gate("F"));
    assert_eq!(
        call.await.unwrap(),
        Some(Reply::Connecting { profile_id: id() })
    );
    assert_eq!(k.count("pfctl -X 101"), 1);
    assert!(!k.pf.state_file().exists());
    k.kill_switch_is(KillSwitchStatus::Inactive).await;
    k.finish().await;
}

/// T25 (D6): a `Disconnect` in each phase clears the switch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnect_in_every_phase_clears() {
    for phase in ["idle", "exited", "suspended", "running"] {
        let modes: &[&str] = if phase == "exited" { &["exit=2"] } else { &[] };
        let k = start(modes);
        let _ = k
            .call(connect(profile("https://203.0.113.7", true, false)))
            .await;
        k.kill_switch_is(KillSwitchStatus::Active).await;
        match phase {
            "idle" | "exited" => {
                if phase == "idle" {
                    k.spawned_ready().await;
                    let _ = k.call(TunnelCommand::Disconnect).await;
                    let _ = k
                        .call(connect(profile("https://203.0.113.7", true, false)))
                        .await;
                    k.kill_switch_is(KillSwitchStatus::Active).await;
                    k.spawned_ready().await;
                    let _ = k.call(TunnelCommand::Disconnect).await;
                    k.kill_switch_is(KillSwitchStatus::Inactive).await;
                    k.finish().await;
                    continue;
                }
                k.wait_state(|s| matches!(s, TunnelState::Exited { .. } | TunnelState::Idle {}))
                    .await;
            }
            "suspended" => {
                k.spawned_ready().await;
                let _ = k.call(TunnelCommand::Suspend).await;
                k.wait_state(|s| matches!(s, TunnelState::Suspended { .. }))
                    .await;
            }
            _ => {
                k.spawned_ready().await;
            }
        }
        let before = k.count(&flush());
        let _ = k.call(TunnelCommand::Disconnect).await;
        k.kill_switch_is(KillSwitchStatus::Inactive).await;
        assert_eq!(k.count(&flush()), before + 1, "{phase}");
        assert!(!k.pf.state_file().exists(), "{phase}");
        k.finish().await;
    }
}

/// Round 3 (review r2 F1): a config given a kill-switch worker takes that worker's arm wait, so
/// the start task never gives up before the worker's budgets: `Test` → `TEST_ARM_WAIT` (62 s),
/// `Unavailable` → `ARM_WAIT` (12 s); a later `with_arm_wait` still wins.
#[test]
fn with_kill_switch_takes_the_workers_arm_wait() {
    let pf = FakePf::new();
    let test = KillSwitchConfig::Test {
        dir: pf.dir().to_owned(),
        owner: me(),
    };
    let verify = || Arc::new(|| verify_in_unhurried(std::path::Path::new("/nonexistent"), me()));
    let c = TunnelConfig::new(verify(), FAST).with_kill_switch(killswitch::spawn(&test));
    assert_eq!(c.arm_wait, killswitch::TEST_ARM_WAIT);
    assert_eq!(c.arm_wait, Duration::from_secs(62));
    let c = TunnelConfig::new(verify(), FAST)
        .with_kill_switch(killswitch::spawn(&KillSwitchConfig::Unavailable));
    assert_eq!(c.arm_wait, ocui_core::killswitch::ARM_WAIT);
    let c = TunnelConfig::new(verify(), FAST)
        .with_kill_switch(killswitch::spawn(&test))
        .with_arm_wait(Duration::from_millis(300));
    assert_eq!(c.arm_wait, Duration::from_millis(300));
}
