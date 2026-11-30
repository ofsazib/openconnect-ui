//! T19, T43 (task 032): the worker's job order and the `Unavailable` config.

use ocui_core::killswitch::{ArmHost, ArmRequest, KillSwitchError, KillSwitchStatus};
use ocui_core::profile::ProfileId;
use ocui_test_support::fake_pf::FakePf;

use super::{KillSwitchConfig, TEST_ARM_WAIT, TEST_BUDGET, spawn, spawn_with};

fn me() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn req() -> ArmRequest {
    ArmRequest {
        profile_id: ProfileId::parse("6f1c2d3e-4a5b-4c6d-8e7f-0a1b2c3d4e5f").unwrap(),
        host: ArmHost::parse("203.0.113.7").unwrap(),
        port: 443,
        allow_lan: false,
    }
}

fn pf_lines(fake: &FakePf) -> Vec<String> {
    fake.log()
        .into_iter()
        .filter(|l| l.starts_with("pfctl"))
        .collect()
}

fn config(fake: &FakePf) -> KillSwitchConfig {
    KillSwitchConfig::Test {
        dir: fake.dir().to_owned(),
        owner: me(),
    }
}

/// T19 (D2): jobs run in send order: an arm then a clear sent back-to-back end `Inactive`; a
/// clear then an arm end `Active`.
#[tokio::test]
async fn jobs_run_in_send_order() {
    let fake = FakePf::new();
    let h = spawn(&config(&fake));
    h.restore().await;
    let arm = h.arm(req());
    let clear = h.clear();
    assert!(arm.await.unwrap().is_ok());
    assert!(clear.await.unwrap().is_ok());
    let mut status = h.status_rx();
    assert_eq!(*status.borrow_and_update(), KillSwitchStatus::Inactive);
    let anchor = ocui_core::killswitch::ANCHOR;
    assert_eq!(
        pf_lines(&fake),
        [
            format!("pfctl -a {anchor} -F rules"),
            "pfctl -E".to_owned(),
            format!("pfctl -a {anchor} -f -"),
            format!("pfctl -a {anchor} -F rules"),
            "pfctl -X 101".to_owned(),
        ]
    );
    assert!(!fake.state_file().exists());

    let fake = FakePf::new();
    let h = spawn(&config(&fake));
    let clear = h.clear();
    let arm = h.arm(req());
    assert!(clear.await.unwrap().is_ok());
    assert!(arm.await.unwrap().is_ok());
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Active);
    assert!(fake.state_file().exists());
}

/// D5: a disarm clears only an active switch.
#[tokio::test]
async fn disarm_clears_only_an_active_switch() {
    let fake = FakePf::new();
    let h = spawn(&config(&fake));
    assert!(h.disarm().await.unwrap().is_ok());
    assert_eq!(pf_lines(&fake), Vec::<String>::new());
    h.arm(req()).await.unwrap().unwrap();
    assert!(h.disarm().await.unwrap().is_ok());
    assert!(pf_lines(&fake).contains(&"pfctl -X 101".to_owned()));
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Inactive);
}

/// T43 (D13): `Unavailable` runs no program: arm → `Unavailable`, the rest do nothing.
#[tokio::test]
async fn unavailable_config_runs_no_pfctl() {
    let h = spawn(&KillSwitchConfig::Unavailable);
    h.restore().await;
    assert_eq!(
        h.arm(req()).await.unwrap(),
        Err(KillSwitchError::Unavailable)
    );
    assert_eq!(h.clear().await.unwrap(), Ok(()));
    assert_eq!(h.disarm().await.unwrap(), Ok(()));
    h.reload();
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Inactive);
}

/// Sec note (round 2): a worker thread that fails to start reports `Degraded` while a state
/// file (an armed record or a tampered one) is there and `Inactive` without one; every job
/// then fails (no program runs) and `restore` returns.
#[tokio::test]
async fn failed_worker_start_reports_the_state_file() {
    let refuse = |_run: Box<dyn FnOnce() + Send>| Err(std::io::Error::other("no thread"));

    // an armed record left by an earlier worker
    let fake = FakePf::new();
    {
        let h = spawn(&config(&fake));
        h.arm(req()).await.unwrap().unwrap();
    }
    assert!(fake.state_file().exists());
    let before = pf_lines(&fake);
    let h = spawn_with(&config(&fake), refuse);
    h.restore().await;
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Degraded);
    assert!(h.arm(req()).await.is_err());
    assert!(h.clear().await.is_err());
    assert!(h.disarm().await.is_err());
    h.reload();
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Degraded);
    assert_eq!(pf_lines(&fake), before);

    // a tampered file
    std::fs::write(fake.state_file(), "x = 1\n").unwrap();
    let h = spawn_with(&config(&fake), refuse);
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Degraded);

    // no file
    let fake = FakePf::new();
    let h = spawn_with(&config(&fake), refuse);
    h.restore().await;
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Inactive);
    assert!(h.arm(req()).await.is_err());
    assert_eq!(pf_lines(&fake), Vec::<String>::new());

    // the `Unavailable` config never starts a thread, so `start` is not called
    let h = spawn_with(&KillSwitchConfig::Unavailable, |_| {
        panic!("Unavailable started a thread")
    });
    assert_eq!(*h.status_rx().borrow(), KillSwitchStatus::Inactive);
}

/// Round 3 (review r2 F1): every config's arm wait covers two of its operation budgets (one
/// queued ahead plus the arm), production values unchanged; the handle carries it whether the
/// worker starts, fails to start or is not needed.
#[test]
fn arm_wait_covers_two_budgets_per_config() {
    use std::time::Duration;
    let fake = FakePf::new();
    let rows = [
        (
            KillSwitchConfig::Production,
            Duration::from_secs(12),
            Duration::from_secs(5),
        ),
        (
            KillSwitchConfig::Unavailable,
            Duration::from_secs(12),
            Duration::from_secs(5),
        ),
        (config(&fake), Duration::from_secs(42), TEST_BUDGET),
    ];
    for (c, wait, budget) in rows {
        assert_eq!(c.arm_wait(), wait, "{c:?}");
        assert_eq!(c.budget(), budget, "{c:?}");
        assert!(c.arm_wait() >= c.budget() * 2, "{c:?}");
    }
    assert_eq!(ocui_core::killswitch::ARM_WAIT, Duration::from_secs(12));
    assert_eq!(TEST_ARM_WAIT, Duration::from_secs(42));
    assert_eq!(TEST_BUDGET, Duration::from_secs(20));
    assert_eq!(spawn(&config(&fake)).arm_wait(), TEST_ARM_WAIT);
    assert_eq!(
        spawn(&KillSwitchConfig::Unavailable).arm_wait(),
        ocui_core::killswitch::ARM_WAIT
    );
    let failed = spawn_with(&config(&fake), |_| Err(std::io::Error::other("no thread")));
    assert_eq!(failed.arm_wait(), TEST_ARM_WAIT);
}

/// Round 4 (review r3 F1): the test-support bounds every kill-switch test wait is derived from
/// mirror this crate's values: the `Test` operation budget, the `Test` arm wait and the tests'
/// `--version` deadline; the wait bound outlasts an arm plus a `--version` run and ends within
/// the test's nextest budget.
#[test]
fn budget_matches_the_test_support_bounds() {
    use ocui_test_support::budget;
    assert_eq!(TEST_BUDGET, budget::PF_OPERATION);
    assert_eq!(TEST_ARM_WAIT, budget::ARM_WAIT);
    assert_eq!(
        crate::platform::openconnect::NO_LOAD_DEADLINE,
        budget::VERSION_RUN
    );
    assert!(TEST_ARM_WAIT + budget::VERSION_RUN < budget::TEST_WAIT);
    assert!(budget::TEST_WAIT < budget::PER_TEST);
}
