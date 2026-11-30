//! The kill-switch worker (task 032): one OS thread, `ocui-killswitch`, owns the
//! `ocui_core::killswitch::Controller` and runs every blocking kill-switch call (pfctl, sysctl,
//! `getaddrinfo`, `getifaddrs`, the state file) in the order the jobs were sent.
//!
//! Jobs (closed list): `Restore` (Helper start), `Arm` (a kill-switch `Connect`), `Disarm` (a
//! `Connect` without it: clears only an active switch), `Clear` (`Disconnect`, `KillSwitchOff`)
//! and `Reload` (`Kick`). The Tunnel actor sends them from its one task, so their order is the
//! order the actor took the commands. After each job the worker publishes the status on a
//! `watch` channel.
//!
//! Configs (closed list): `Production` (`/sbin/pfctl`, `/usr/sbin/sysctl`, the state directory
//! under `/Library/Application Support/<bundle id>/`, owner root), `Test` (debug builds:
//! `<dir>/pfctl`, `<dir>/sysctl`, `<dir>/state`, owner the Helper's euid, a 20 s operation
//! budget) and `Unavailable` (a
//! Helper not running as root without the test flag): there `Arm` fails with
//! `KillSwitchError::Unavailable`, the other jobs do nothing, no program is run and no worker
//! thread is started (the handle answers each job itself). A worker thread that fails to start
//! leaves a handle whose jobs all fail and whose status is `Degraded` when a state file (or a
//! refused state directory) is there, else `Inactive` (`spawn_with`).

use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::thread;

use ocui_core::killswitch::{
    ArmOutcome, ArmRequest, Controller, KillSwitchError, KillSwitchStatus, PFCTL, PfOps, SYSCTL,
    StateRead,
};
use tokio::sync::{oneshot, watch};

use crate::platform::pf::PlatformOps;
use crate::platform::state_file::StateDir;

/// Where the kill switch runs its programs and keeps its state file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KillSwitchConfig {
    /// The production programs and state directory (the Helper runs as root).
    Production,
    /// A test directory: `<dir>/pfctl`, `<dir>/sysctl`, `<dir>/state`, owner `owner`.
    Test {
        /// The directory.
        dir: PathBuf,
        /// The required owner of the state directory and file.
        owner: u32,
    },
    /// No kill switch.
    Unavailable,
}

/// The operation budget of the `Test` config: a loaded test host can take seconds to start each
/// fake program; the deadline's own behaviour is tested on the core controller and the runners.
/// It equals `ocui_test_support::budget::PF_OPERATION`, from which the tests' waits are derived
/// (`budget_matches_the_test_support_bounds`).
pub const TEST_BUDGET: std::time::Duration = std::time::Duration::from_secs(20);

/// How long a `Connect`'s start task waits for its arm reply under the `Test` config: like
/// `ARM_WAIT` (one queued operation ahead plus its own, with margin), over [`TEST_BUDGET`]:
/// 2 × 20 s + 2 s.
pub const TEST_ARM_WAIT: std::time::Duration =
    std::time::Duration::from_secs(TEST_BUDGET.as_secs() * 2 + 2);

impl KillSwitchConfig {
    /// The start task's arm wait: [`TEST_ARM_WAIT`] for `Test`, else `ARM_WAIT` (12 s). Each
    /// is at least two operation budgets ([`KillSwitchConfig::budget`]).
    #[must_use]
    pub const fn arm_wait(&self) -> std::time::Duration {
        match self {
            Self::Test { .. } => TEST_ARM_WAIT,
            Self::Production | Self::Unavailable => ocui_core::killswitch::ARM_WAIT,
        }
    }

    /// `KILLSWITCH_DEADLINE` (5 s), or [`TEST_BUDGET`] for `Test`.
    const fn budget(&self) -> std::time::Duration {
        match self {
            Self::Test { .. } => TEST_BUDGET,
            Self::Production | Self::Unavailable => ocui_core::killswitch::KILLSWITCH_DEADLINE,
        }
    }

    fn ops(&self) -> Option<PlatformOps> {
        match self {
            Self::Production => Some(PlatformOps::new(
                PathBuf::from(PFCTL),
                PathBuf::from(SYSCTL),
                StateDir::new(
                    PathBuf::from("/Library/Application Support").join(ocui_core::BUNDLE_ID),
                    0,
                ),
            )),
            Self::Test { dir, owner } => Some(PlatformOps::new(
                dir.join("pfctl"),
                dir.join("sysctl"),
                StateDir::new(dir.join("state"), *owner),
            )),
            Self::Unavailable => None,
        }
    }
}

type ArmReply = oneshot::Sender<Result<ArmOutcome, KillSwitchError>>;
type DoneReply = oneshot::Sender<Result<(), KillSwitchError>>;

enum Job {
    Restore(oneshot::Sender<()>),
    Arm(ArmRequest, ArmReply),
    Disarm(DoneReply),
    Clear(DoneReply),
    Reload,
}

/// The way to the worker; cheap to clone. The worker stops when every handle is dropped.
#[derive(Debug, Clone)]
pub struct KillSwitchHandle {
    /// `None`: the `Unavailable` config, answered here with no worker thread.
    tx: Option<std_mpsc::Sender<Job>>,
    status: watch::Receiver<KillSwitchStatus>,
    /// The config's [`KillSwitchConfig::arm_wait`].
    arm_wait: std::time::Duration,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Restore(_) => "Restore",
            Self::Arm(..) => "Arm",
            Self::Disarm(_) => "Disarm",
            Self::Clear(_) => "Clear",
            Self::Reload => "Reload",
        })
    }
}

impl KillSwitchHandle {
    /// Queues an arm; the receiver gets its result (a dropped worker drops the sender).
    #[must_use]
    pub fn arm(&self, req: ArmRequest) -> oneshot::Receiver<Result<ArmOutcome, KillSwitchError>> {
        let (tx, rx) = oneshot::channel();
        match &self.tx {
            Some(jobs) => {
                let _ = jobs.send(Job::Arm(req, tx));
            }
            None => {
                let _ = tx.send(Err(KillSwitchError::Unavailable));
            }
        }
        rx
    }

    fn done(&self, job: fn(DoneReply) -> Job) -> oneshot::Receiver<Result<(), KillSwitchError>> {
        let (tx, rx) = oneshot::channel();
        match &self.tx {
            Some(jobs) => {
                let _ = jobs.send(job(tx));
            }
            None => {
                let _ = tx.send(Ok(()));
            }
        }
        rx
    }

    /// Queues a disarm (clears an active switch only).
    #[must_use]
    pub fn disarm(&self) -> oneshot::Receiver<Result<(), KillSwitchError>> {
        self.done(Job::Disarm)
    }

    /// Queues a clear.
    #[must_use]
    pub fn clear(&self) -> oneshot::Receiver<Result<(), KillSwitchError>> {
        self.done(Job::Clear)
    }

    /// Queues a reload (`Kick`).
    pub fn reload(&self) {
        if let Some(jobs) = &self.tx {
            let _ = jobs.send(Job::Reload);
        }
    }

    /// Runs the restore and waits for it.
    pub async fn restore(&self) {
        let (tx, rx) = oneshot::channel();
        if let Some(jobs) = &self.tx
            && jobs.send(Job::Restore(tx)).is_ok()
        {
            let _ = rx.await;
        }
    }

    /// How long a start task waits for this worker's arm reply (the config's
    /// [`KillSwitchConfig::arm_wait`]).
    #[must_use]
    pub const fn arm_wait(&self) -> std::time::Duration {
        self.arm_wait
    }

    /// The status channel.
    #[must_use]
    pub fn status_rx(&self) -> watch::Receiver<KillSwitchStatus> {
        self.status.clone()
    }
}

/// Starts the worker thread for `config`.
#[must_use]
pub fn spawn(config: &KillSwitchConfig) -> KillSwitchHandle {
    spawn_with(config, |run| {
        thread::Builder::new()
            .name("ocui-killswitch".into())
            .spawn(run)
            .map(drop)
    })
}

/// [`spawn`] with the thread start as a parameter. When `start` fails no job ever runs (each
/// reply sender is dropped, so `arm`, `clear` and `disarm` receivers get an error and `restore`
/// returns at once), and the status is fixed at what the state file says: `Inactive` when there
/// is no file, `Degraded` for every other read (a record, a tampered file or a refused
/// directory: rules may be up, or meant to be, and nothing can restore or clear them).
fn spawn_with(
    config: &KillSwitchConfig,
    start: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> KillSwitchHandle {
    let (status_tx, status) = watch::channel(KillSwitchStatus::Inactive);
    let arm_wait = config.arm_wait();
    let Some(ops) = config.ops() else {
        // `Unavailable`: no worker; the handle answers every job itself and the status stays
        // `Inactive` (the sender is kept by the handle's receiver's channel only).
        drop(status_tx);
        return KillSwitchHandle {
            tx: None,
            status,
            arm_wait,
        };
    };
    let (tx, rx) = std_mpsc::channel::<Job>();
    let budget = config.budget();
    let spawned = start(Box::new(move || {
        worker(
            Some(Controller::new(ops).with_budget(budget)),
            &rx,
            &status_tx,
        );
    }));
    if let Err(e) = spawned {
        tracing::error!(event = "killswitch_thread_failed", kind = ?e.kind());
        let on_file = match config.ops().map(|mut o| o.read_state()) {
            Some(StateRead::Absent) | None => KillSwitchStatus::Inactive,
            Some(StateRead::Valid(_) | StateRead::Tampered | StateRead::DirRefused) => {
                KillSwitchStatus::Degraded
            }
        };
        let status = watch::channel(on_file).1;
        return KillSwitchHandle {
            tx: Some(tx),
            status,
            arm_wait,
        };
    }
    KillSwitchHandle {
        tx: Some(tx),
        status,
        arm_wait,
    }
}

fn worker(
    mut controller: Option<Controller<PlatformOps>>,
    rx: &std_mpsc::Receiver<Job>,
    status: &watch::Sender<KillSwitchStatus>,
) {
    while let Ok(job) = rx.recv() {
        match (job, controller.as_mut()) {
            (Job::Restore(done), Some(c)) => {
                c.restore();
                let _ = done.send(());
            }
            (Job::Arm(req, reply), Some(c)) => {
                let _ = reply.send(c.arm(&req));
            }
            (Job::Disarm(reply), Some(c)) => {
                let r = if c.status() == KillSwitchStatus::Inactive {
                    Ok(())
                } else {
                    c.clear()
                };
                let _ = reply.send(r);
            }
            (Job::Clear(reply), Some(c)) => {
                let _ = reply.send(c.clear());
            }
            (Job::Reload, Some(c)) => {
                let _ = c.reload();
            }
            (Job::Arm(_, reply), None) => {
                let _ = reply.send(Err(KillSwitchError::Unavailable));
            }
            (Job::Disarm(reply) | Job::Clear(reply), None) => {
                let _ = reply.send(Ok(()));
            }
            (Job::Restore(done), None) => {
                let _ = done.send(());
            }
            (Job::Reload, None) => {}
        }
        let now = controller
            .as_ref()
            .map_or(KillSwitchStatus::Inactive, Controller::status);
        status.send_if_modified(|s| {
            let changed = *s != now;
            *s = now;
            changed
        });
    }
}

#[cfg(test)]
#[path = "killswitch_tests.rs"]
mod tests;
