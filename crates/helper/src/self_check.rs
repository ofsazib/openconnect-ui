//! The Helper's self-check and self-removal (task 029.01, G1).
//!
//! The only trigger of a removal is the Helper's own timer: [`run_checks`] runs one check
//! [`START_GRACE`] after `ready` (none under the debug-only test root) and then every
//! [`CHECK_EVERY`], each on the blocking pool under [`CHECK_DEADLINE`] (a later result is
//! dropped, `self_check_timeout`; while that call has not returned, later ticks are skipped,
//! `self_check_skipped`). A check ([`SelfCheck::check_once`]) re-reads `installed-by.toml`
//! (`platform::installed_by::read`; a refusal disables the check, logged
//! `self_check_disabled reason=<kind>` once per reason, and writes nothing), finds whether a copy
//! of the app exists (`copy_found`: a directory at the recorded `app_path` by `lstat`, or a peer
//! seen: a `Hello` accepted since the previous check or a connection still open, [`PeerSeen`])
//! and applies `ocui_core::self_removal::decide`, writing `missing_since` for its `Start` and
//! `Reset`. A `Reset` whose write fails deletes the record (the check is then disabled), and the
//! process keeps the found copy's time so an older `missing_since` never counts (round 2, F1). Only a `Remove` decision sends on the removal channel; the channel's sender exists
//! only in `server::serve` and here, and no XPC command, flag or environment variable reaches
//! it.
//!
//! [`remove_self`] then runs, after the serve loop has stopped the listener, closed the
//! connections and torn the Tunnel down: the kill switch's `Clear` first (within the given
//! wait, raced with SIGINT / SIGTERM; any result but `Ok` defers the removal with every file
//! left), then the fixed file steps (`platform::removal`, each step skipped once the stop flag
//! is set), then the `launchctl bootout` of its own job, not awaited. It logs
//! `helper_self_removed` with the count left in place and whether the bootout was spawned; a
//! file-step task that ends without its report logs `self_removal_incomplete` instead, runs no
//! bootout and ends the Helper with exit 1.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub use ocui_core::self_removal::{CHECK_DEADLINE, CHECK_EVERY, START_GRACE};
use ocui_core::self_removal::{
    Decision, InstalledBy, Refusal, RemovalPaths, Timer, WallSecs, copy_found, decide,
};
use tokio::sync::oneshot;

use crate::killswitch::KillSwitchHandle;
use crate::platform::{installed_by, removal};

/// The production bootout program.
pub const LAUNCHCTL: &str = "/bin/launchctl";

/// The check period under the `Test` config (debug builds): end-to-end tests see several checks.
pub const TEST_CHECK_EVERY: Duration = Duration::from_millis(500);

/// Where the self-check looks and as whom (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfCheckConfig {
    /// `/`, owner root, `/bin/launchctl` (after its pin check), the 120 s start grace.
    Production,
    /// Debug builds (`--test-self-check-root`): every path under `root`, `owner` as the
    /// required owner, `<root>/launchctl`, no start grace, a check every
    /// [`TEST_CHECK_EVERY`].
    Test {
        /// The root standing in for `/`.
        root: PathBuf,
        /// The required owner.
        owner: u32,
    },
    /// No self-check (the Helper does not run as root and has no test root).
    Disabled(Refusal),
}

impl SelfCheckConfig {
    /// The time from `ready` to the first check.
    #[must_use]
    pub const fn grace(&self) -> Duration {
        match self {
            Self::Test { .. } => Duration::ZERO,
            Self::Production | Self::Disabled(_) => START_GRACE,
        }
    }

    /// The time between two checks: [`TEST_CHECK_EVERY`] under `Test`, else [`CHECK_EVERY`].
    #[must_use]
    pub const fn every(&self) -> Duration {
        match self {
            Self::Test { .. } => TEST_CHECK_EVERY,
            Self::Production | Self::Disabled(_) => CHECK_EVERY,
        }
    }

    /// The root and the required owner; `None` when disabled.
    fn root_owner(&self) -> Option<(PathBuf, u32)> {
        match self {
            Self::Production => Some((PathBuf::from("/"), 0)),
            Self::Test { root, owner } => Some((root.clone(), *owner)),
            Self::Disabled(_) => None,
        }
    }

    /// The bootout program: `<root>/launchctl` under `Test`; `/bin/launchctl` when it passes
    /// the pin check (root-owned, not group or world writable, no ACL); else `None`.
    #[must_use]
    pub fn launchctl(&self) -> Option<PathBuf> {
        match self {
            Self::Test { root, .. } => Some(root.join("launchctl")),
            Self::Production => {
                let p = Path::new(LAUNCHCTL);
                ocui_core::openconnect::check_pinned_path(
                    p,
                    0,
                    &crate::platform::copy_check::has_acl,
                )
                .ok()
                .map(|()| p.to_path_buf())
            }
            Self::Disabled(_) => None,
        }
    }

    /// The deletion targets; `None` when disabled.
    #[must_use]
    pub fn removal_paths(&self) -> Option<RemovalPaths> {
        self.root_owner()
            .map(|(root, _)| RemovalPaths::under(&root))
    }
}

/// The peer-seen signal (D14): the count of accepted `Hello`s and of connections open since
/// their `Hello`. Bumped only by `server::xpc::serve_connection`, after the peer checks.
#[derive(Debug, Default)]
pub struct PeerSeen {
    hellos: AtomicU64,
    open: AtomicUsize,
}

/// One connection counted open; dropping it (the connection's task ends) uncounts it.
#[derive(Debug)]
pub struct OpenPeer(Arc<PeerSeen>);

impl PeerSeen {
    /// A `Hello` was accepted: counts it, and the connection as open until the guard drops.
    #[must_use]
    pub fn hello_accepted(self: &Arc<Self>) -> OpenPeer {
        self.hellos.fetch_add(1, Ordering::SeqCst);
        self.open.fetch_add(1, Ordering::SeqCst);
        OpenPeer(Arc::clone(self))
    }

    /// Accepted `Hello`s so far.
    #[must_use]
    pub fn hellos(&self) -> u64 {
        self.hellos.load(Ordering::SeqCst)
    }

    /// Connections open since their `Hello`.
    #[must_use]
    pub fn open(&self) -> usize {
        self.open.load(Ordering::SeqCst)
    }
}

impl Drop for OpenPeer {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What one check did (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The check is disabled for this reason; nothing written.
    Disabled(Refusal),
    /// Nothing to write.
    Kept,
    /// A copy was found again: `missing_since` cleared.
    Reset,
    /// No copy: `missing_since` written.
    Started,
    /// No copy for less than 24 h.
    Waiting,
    /// No copy for 24 h: remove.
    Remove,
    /// The check did not finish within [`CHECK_DEADLINE`].
    TimedOut,
    /// The `missing_since` write failed (and, for a `Reset`, dropping the record failed too).
    WriteFailed,
    /// A `Reset` write failed and the record was deleted: the self-check is disabled until the
    /// next install from the app (round 2, F1).
    RecordDropped,
}

/// The self-check's state across checks.
pub struct SelfCheck {
    config: SelfCheckConfig,
    timer: Timer,
    peers: Arc<PeerSeen>,
    last_hellos: u64,
    last_refusal: Option<Refusal>,
    is_dir: Box<dyn Fn(&Path) -> bool + Send>,
}

impl std::fmt::Debug for SelfCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelfCheck")
            .field("config", &self.config)
            .field("timer", &self.timer)
            .finish_non_exhaustive()
    }
}

/// `lstat` finds a directory at `path` (a symlink is not one).
fn lstat_is_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

impl SelfCheck {
    /// A check of `config` over `peers`, `lstat`ing the recorded path.
    #[must_use]
    pub fn new(config: SelfCheckConfig, peers: Arc<PeerSeen>) -> Self {
        Self::with_lookup(config, peers, Box::new(lstat_is_dir))
    }

    /// [`SelfCheck::new`] with the recorded-path lookup passed in (tests stall or count it).
    #[must_use]
    pub fn with_lookup(
        config: SelfCheckConfig,
        peers: Arc<PeerSeen>,
        is_dir: Box<dyn Fn(&Path) -> bool + Send>,
    ) -> Self {
        let last_hellos = peers.hellos();
        Self {
            config,
            timer: Timer::default(),
            peers,
            last_hellos,
            last_refusal: None,
            is_dir,
        }
    }

    fn disabled(&mut self, r: Refusal) -> Outcome {
        if self.last_refusal != Some(r) {
            tracing::warn!(event = "self_check_disabled", reason = r.kind());
            self.last_refusal = Some(r);
        }
        Outcome::Disabled(r)
    }

    /// One check at `now_wall` / `now_mono` (module docs).
    pub fn check_once(&mut self, now_wall: WallSecs, now_mono: Duration) -> Outcome {
        let Some((root, owner)) = self.config.root_owner() else {
            let r = match self.config {
                SelfCheckConfig::Disabled(r) => r,
                SelfCheckConfig::Production | SelfCheckConfig::Test { .. } => Refusal::NotRoot,
            };
            return self.disabled(r);
        };
        let dir = RemovalPaths::under(&root).data_dir();
        let record = match installed_by::read(&dir, owner) {
            Ok(r) => r,
            Err(r) => return self.disabled(r),
        };
        self.last_refusal = None;
        let hellos = self.peers.hellos();
        let peer_seen = hellos != self.last_hellos || self.peers.open() > 0;
        self.last_hellos = hellos;
        let found = copy_found(&record.app_path, &*self.is_dir, peer_seen);
        let decision = decide(
            &mut self.timer,
            record.missing_since,
            now_wall,
            now_mono,
            found,
        );
        let write = |since: Option<WallSecs>| {
            installed_by::write(
                &dir,
                owner,
                &InstalledBy {
                    app_path: record.app_path.clone(),
                    missing_since: since,
                },
            )
        };
        match decision {
            Decision::Keep => {
                tracing::debug!(event = "self_check_kept");
                Outcome::Kept
            }
            Decision::Wait => {
                tracing::debug!(event = "self_check_waiting");
                Outcome::Waiting
            }
            Decision::Remove => {
                tracing::warn!(event = "self_check_remove");
                Outcome::Remove
            }
            Decision::Reset => match write(None) {
                Ok(()) => {
                    self.timer.record_written();
                    tracing::info!(event = "self_check_reset");
                    Outcome::Reset
                }
                Err(e) => {
                    tracing::warn!(event = "self_check_write_failed", kind = ?e.kind());
                    // Round 2 (F1): a stale `missing_since` must not outlive this process
                    // either: the record is dropped (the self-check is then disabled,
                    // `missing`); when that fails too, the timer's found-copy time keeps it
                    // superseded for this process (Known limit 22).
                    match installed_by::drop_record(&dir) {
                        Ok(()) => {
                            tracing::warn!(event = "self_check_record_dropped");
                            Outcome::RecordDropped
                        }
                        Err(e) => {
                            tracing::warn!(event = "self_check_drop_failed", kind = ?e.kind());
                            Outcome::WriteFailed
                        }
                    }
                }
            },
            Decision::Start(w) => match write(Some(w)) {
                Ok(()) => {
                    self.timer.record_written();
                    tracing::info!(event = "self_check_started");
                    Outcome::Started
                }
                Err(e) => {
                    tracing::warn!(event = "self_check_write_failed", kind = ?e.kind());
                    Outcome::WriteFailed
                }
            },
        }
    }
}

/// The check timing: grace, period, deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// From the start of [`run_checks`] to the first check.
    pub grace: Duration,
    /// Between two checks.
    pub every: Duration,
    /// The most one check may take.
    pub deadline: Duration,
}

/// Runs `job` on the timer (module docs) and sends once on `removal_tx` when it returns
/// [`Outcome::Remove`], then ends. `job` never runs twice at once.
pub async fn run_checks<F>(job: F, timing: Timing, removal_tx: oneshot::Sender<()>)
where
    F: FnMut() -> Outcome + Send + 'static,
{
    let job = Arc::new(Mutex::new(job));
    let start = tokio::time::Instant::now() + timing.grace;
    let mut ticks = tokio::time::interval_at(start, timing.every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut in_flight: Option<tokio::task::JoinHandle<Outcome>> = None;
    loop {
        ticks.tick().await;
        if in_flight.as_ref().is_some_and(|h| !h.is_finished()) {
            tracing::warn!(event = "self_check_skipped", reason = "in_flight");
            continue;
        }
        let job = Arc::clone(&job);
        let mut handle = tokio::task::spawn_blocking(move || {
            let mut job = job.lock().unwrap_or_else(PoisonError::into_inner);
            (*job)()
        });
        match tokio::time::timeout(timing.deadline, &mut handle).await {
            Ok(Ok(Outcome::Remove)) => {
                let _ = removal_tx.send(());
                return;
            }
            Ok(_) => in_flight = None,
            Err(_) => {
                tracing::warn!(event = "self_check_timeout");
                in_flight = Some(handle);
            }
        }
    }
}

/// The production job: [`SelfCheck::check_once`] at the wall clock and a monotonic clock that
/// does not count sleep (`std::time::Instant` on macOS).
pub fn production_job(mut check: SelfCheck) -> impl FnMut() -> Outcome + Send + 'static {
    let base = std::time::Instant::now();
    move || {
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        check.check_once(WallSecs(wall), base.elapsed())
    }
}

/// Why a removal did not finish (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RemovalEnd {
    /// The kill switch could not be cleared: no file was touched (`kill_switch_clear_failed`
    /// or `kill_switch_timeout`).
    #[error("self-removal deferred: {0}")]
    Deferred(&'static str),
    /// A SIGINT or SIGTERM stopped it (whoever stopped the Helper finishes).
    #[error("self-removal aborted by a signal")]
    Aborted,
    /// The file steps' task did not return a report (it panicked): no bootout; the Helper exits
    /// 1 and launchd's restart decides again (round 2, security note 2).
    #[error("self-removal incomplete: the file steps did not finish")]
    Incomplete,
}

/// The removal (module docs). `signal` resolves on the first SIGINT / SIGTERM: during the
/// kill switch's `Clear` it aborts at once; during the file steps it sets the stop flag, so the
/// next step is not run.
///
/// # Errors
/// [`RemovalEnd`].
pub async fn remove_self(
    paths: RemovalPaths,
    kill_switch: &KillSwitchHandle,
    clear_wait: Duration,
    launchctl: Option<PathBuf>,
    signal: impl std::future::Future<Output = ()>,
) -> Result<(), RemovalEnd> {
    let mut signal = std::pin::pin!(signal);
    let clear = tokio::time::timeout(clear_wait, kill_switch.clear());
    tokio::select! {
        r = clear => match r {
            Ok(Ok(Ok(()))) => {}
            Ok(_) => {
                tracing::warn!(event = "self_removal_deferred", reason = "kill_switch_clear_failed");
                return Err(RemovalEnd::Deferred("kill_switch_clear_failed"));
            }
            Err(_) => {
                tracing::warn!(event = "self_removal_deferred", reason = "kill_switch_timeout");
                return Err(RemovalEnd::Deferred("kill_switch_timeout"));
            }
        },
        () = &mut signal => {
            tracing::info!(event = "self_removal_aborted");
            return Err(RemovalEnd::Aborted);
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let mut files = tokio::task::spawn_blocking(move || {
        removal::remove_files(&paths, &mut |t| {
            tracing::debug!(event = "self_removal_step", step = t.name());
            !flag.load(Ordering::SeqCst)
        })
    });
    let steps = tokio::select! {
        r = &mut files => r,
        () = &mut signal => {
            stop.store(true, Ordering::SeqCst);
            files.await
        }
    };
    finish_removal(steps.map_err(|_| ()), launchctl)
}

/// The end of a removal after its file steps (round 2, security note 2): a step task that did
/// not return a report (it panicked or was cancelled) → `self_removal_incomplete`, no bootout,
/// [`RemovalEnd::Incomplete`]; a stopped one → [`RemovalEnd::Aborted`]; else the bootout and
/// `helper_self_removed` with the counts.
///
/// # Errors
/// [`RemovalEnd::Incomplete`], [`RemovalEnd::Aborted`].
fn finish_removal(
    steps: Result<removal::RemovalReport, ()>,
    launchctl: Option<PathBuf>,
) -> Result<(), RemovalEnd> {
    let Ok(report) = steps else {
        tracing::error!(
            event = "self_removal_incomplete",
            reason = "step_task_failed"
        );
        return Err(RemovalEnd::Incomplete);
    };
    if report.stopped_at.is_some() {
        tracing::info!(event = "self_removal_aborted");
        return Err(RemovalEnd::Aborted);
    }
    let bootout = match launchctl.map(|l| removal::spawn_bootout(&l, &RemovalPaths::label())) {
        Some(Ok(())) => "spawned",
        Some(Err(_)) | None => "failed",
    };
    tracing::warn!(
        event = "helper_self_removed",
        left_in_place = report.left_in_place,
        failed = report.failed,
        bootout
    );
    Ok(())
}

#[cfg(test)]
#[path = "self_check_tests.rs"]
mod tests;
