//! A menu-bar launch's start (task 037): take `agent.lock`, or hand over to the Agent that holds
//! it, before any start-up work.
//!
//! [`start`] runs `ocui_core::instance::claim` over the real ports (the `agent.lock` flock,
//! [`HandoverClient`] on the control socket of the same directory, the monotonic clock, a
//! thread sleep) and maps its result (closed list):
//!
//! | claim | log | result |
//! | --- | --- | --- |
//! | `Primary(lock)` | `instance_lock_taken` (info) | [`Start::Run`] with the lock |
//! | `Unlocked(problem)` | `instance_lock_unavailable kind=<problem>` (warn) | [`Start::Run`] without a lock |
//! | `HandedOver` | `handed_over what=<menu\|settings>` (info) | [`Start::Exit`]`(0)` |
//! | `NotResponding(n)` | `instance_not_responding last=<n>` (warn), then the alert | [`Start::Exit`]`(1)` |
//!
//! No line carries a path. It runs on the main thread before the event loop; the hand-over
//! exchanges run on [`HandoverClient`]'s worker thread.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ocui_core::control::{ActivateTarget, CONTROL_SOCKET_NAME};
use ocui_core::instance::{
    Claim, ClaimPorts, Deadlines, LockProblem, LockTry, NOT_RESPONDING_TEXT, NoAnswer, claim,
};

use crate::platform::{InstanceLock, NotRespondingAlert};
use crate::runtime::handover::HandoverClient;

/// What the launch does next (closed list).
#[derive(Debug)]
pub enum Start {
    /// Run the menu-bar app; hold the lock (when there is one) until the process ends.
    Run(Option<InstanceLock>),
    /// Exit with this status before any start-up work.
    Exit(u8),
}

struct RealPorts {
    dir: Option<PathBuf>,
    uid: u32,
    started: Instant,
    client: Option<HandoverClient>,
}

impl ClaimPorts for RealPorts {
    type Lock = InstanceLock;

    fn try_lock(&mut self) -> LockTry<InstanceLock> {
        match &self.dir {
            None => LockTry::Unavailable(LockProblem::NoHome),
            Some(dir) => InstanceLock::acquire(dir),
        }
    }

    fn hand_over(&mut self, what: ActivateTarget, budget: Duration) -> Result<(), NoAnswer> {
        let Some(dir) = &self.dir else {
            return Err(NoAnswer::Absent);
        };
        if self.client.is_none() {
            self.client = HandoverClient::new(dir.join(CONTROL_SOCKET_NAME), self.uid).ok();
        }
        match &self.client {
            Some(client) => client.activate(what, budget),
            None => Err(NoAnswer::Io),
        }
    }

    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn pause(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// Takes the lock in `dir` (the Agent's data directory; `None` without a usable home) or hands
/// `what` over to the Agent that holds it within `deadlines` (module table).
pub fn start(
    dir: Option<&Path>,
    what: ActivateTarget,
    deadlines: Deadlines,
    alert: &dyn NotRespondingAlert,
) -> Start {
    let mut ports = RealPorts {
        dir: dir.map(Path::to_path_buf),
        uid: nix::unistd::geteuid().as_raw(),
        started: Instant::now(),
        client: None,
    };
    match claim(&mut ports, what, deadlines) {
        Claim::Primary(lock) => {
            tracing::info!(event = "instance_lock_taken");
            Start::Run(Some(lock))
        }
        Claim::Unlocked(problem) => {
            tracing::warn!(event = "instance_lock_unavailable", kind = problem.kind());
            Start::Run(None)
        }
        Claim::HandedOver => {
            tracing::info!(event = "handed_over", what = what.kind());
            Start::Exit(0)
        }
        Claim::NotResponding(last) => {
            tracing::warn!(event = "instance_not_responding", last = last.kind());
            alert.show(NOT_RESPONDING_TEXT);
            Start::Exit(1)
        }
    }
}
