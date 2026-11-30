//! The history worker (task 027): one thread, [`HISTORY_THREAD`], with one channel, runs every
//! counter read and every `history.jsonl` read and write in the order sent, so the file has one
//! writer and two jobs never overlap. Results go back through the [`UiSink`].
//!
//! Jobs (closed list, [`HistoryJob`]):
//!
//! | job | work | sends |
//! | --- | --- | --- |
//! | `Prune { wall }` | load; prune; write when a record was removed, a line was skipped or the file is missing (creating it) | — |
//! | `Append { record, wall }` | load (missing → empty); push; prune; write | — |
//! | `Read { token, ip }` | `InterfaceTable::entries` → `find_sample` | [`UiMsg::Counters`] |
//! | `Tab(Load)` | load (missing → empty); each record with its zone offset | [`UiMsg::HistoryDone`] |
//! | `Tab(Clear)` | write an empty history (the rename replaces a file or symlink at the path) | [`UiMsg::HistoryDone`] |
//!
//! A load error (not a regular file, too large, a first line outside the codec's closed list,
//! I/O) makes `Prune` and `Append` write nothing (one `history_save_failed` warning with the
//! error kind) and `Tab(Load)` answer `Failed`. Without a data directory `Prune` and `Append` do nothing and `Tab` answers
//! `Unavailable`. Skipped lines are logged as a count (`history_lines_skipped`). Log lines carry
//! kinds and counts only: no IP, no path.

use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use ocui_core::history::{Decoded, HistoryError, LocalZone, ReadToken, SessionRecord, prune};
use ocui_core::settings_model::{
    HistoryJob as TabJob, HistoryOutcome, HistoryRequest, HistoryResult,
};
use ocui_core::traffic::{InterfaceTable, find_sample};

use super::history_file;
use super::{UiMsg, UiSink};

/// The worker thread's name.
pub const HISTORY_THREAD: &str = "history-worker";

/// A job of the worker (closed list). `Debug` hides the IP.
pub enum HistoryJob {
    /// Prune the file at start.
    Prune {
        /// The wall time.
        wall: u64,
    },
    /// Append a session's record.
    Append {
        /// The record.
        record: SessionRecord,
        /// The wall time.
        wall: u64,
    },
    /// Read the counters of the interface holding `ip`.
    Read {
        /// The read's id.
        token: ReadToken,
        /// The assigned IP.
        ip: IpAddr,
    },
    /// A History tab request.
    Tab(HistoryRequest),
}

impl std::fmt::Debug for HistoryJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Prune { wall } => f.debug_struct("Prune").field("wall", wall).finish(),
            Self::Append { record, wall } => f
                .debug_struct("Append")
                .field("record", record)
                .field("wall", wall)
                .finish(),
            Self::Read { token, .. } => f
                .debug_struct("Read")
                .field("token", token)
                .finish_non_exhaustive(),
            Self::Tab(r) => f.debug_tuple("Tab").field(r).finish(),
        }
    }
}

/// What the worker needs.
pub struct HistoryDeps {
    /// The interface table (`MacInterfaceTable` in the app).
    pub table: Arc<dyn InterfaceTable>,
    /// The time zone (`MacLocalZone` in the app).
    pub zone: Arc<dyn LocalZone>,
    /// The data directory; `None` keeps no history.
    pub dir: Option<PathBuf>,
}

impl HistoryDeps {
    /// For tests that don't use the history: an empty interface table, UTC, no directory.
    #[must_use]
    pub fn none() -> Self {
        Self {
            table: Arc::new(EmptyTable),
            zone: Arc::new(ocui_core::history::Utc),
            dir: None,
        }
    }
}

/// An interface table with no interface.
struct EmptyTable;

impl InterfaceTable for EmptyTable {
    fn entries(&self) -> Result<Vec<ocui_core::traffic::IfEntry>, ocui_core::traffic::IfError> {
        Ok(Vec::new())
    }
}

/// The running worker: a sender and its thread.
#[derive(Debug)]
pub struct HistoryWorker {
    tx: mpsc::Sender<HistoryJob>,
    thread: JoinHandle<()>,
}

impl HistoryWorker {
    /// Starts the worker thread; results go to `sink`. The thread logs through the caller's
    /// `tracing` dispatcher.
    ///
    /// # Errors
    /// When the OS can't start the thread.
    pub fn spawn(deps: HistoryDeps, sink: Arc<dyn UiSink>) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<HistoryJob>();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let thread = thread::Builder::new()
            .name(HISTORY_THREAD.to_owned())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    for job in rx {
                        run(&deps, sink.as_ref(), &job);
                    }
                });
            })?;
        Ok(Self { tx, thread })
    }

    /// Queues `job` without blocking; `false` when the thread has ended.
    #[must_use]
    pub fn send(&self, job: HistoryJob) -> bool {
        self.tx.send(job).is_ok()
    }

    /// Stops taking jobs, lets the thread run the queued ones and joins it; `false` when the
    /// thread panicked.
    #[must_use]
    pub fn finish(self) -> bool {
        drop(self.tx);
        self.thread.join().is_ok()
    }
}

/// Loads the file in `dir`, logging skipped lines; a missing file is `Ok(None)`.
fn load(dir: &std::path::Path) -> Result<Option<Decoded>, HistoryError> {
    let got = history_file::load(dir)?;
    if let Some(d) = &got
        && d.skipped > 0
    {
        tracing::warn!(event = "history_lines_skipped", count = d.skipped);
    }
    Ok(got)
}

fn save_failed(e: HistoryError) {
    tracing::warn!(event = "history_save_failed", error = e.kind());
}

fn run(deps: &HistoryDeps, sink: &dyn UiSink, job: &HistoryJob) {
    match *job {
        HistoryJob::Prune { wall } => {
            let Some(dir) = &deps.dir else { return };
            match load(dir) {
                Ok(None) => {
                    let _ = write(dir, &[]);
                }
                Ok(Some(d)) => {
                    let skipped = d.skipped;
                    let (kept, removed) = prune(d.records, wall);
                    if removed > 0 || skipped > 0 {
                        tracing::info!(event = "history_pruned", removed, skipped);
                        let _ = write(dir, &kept);
                    }
                }
                Err(e) => save_failed(e),
            }
        }
        HistoryJob::Append { record, wall } => {
            let Some(dir) = &deps.dir else { return };
            match load(dir) {
                Ok(got) => {
                    let mut records = got.map_or_else(Vec::new, |d| d.records);
                    records.push(record);
                    let (kept, _) = prune(records, wall);
                    if write(dir, &kept) {
                        tracing::info!(
                            event = "history_appended",
                            profile_id = %record.profile_id,
                            end = record.end.kind()
                        );
                    }
                }
                Err(e) => save_failed(e),
            }
        }
        HistoryJob::Read { token, ip } => {
            let sample = match deps.table.entries() {
                Ok(entries) => Ok(find_sample(&entries, ip)),
                Err(e) => {
                    tracing::debug!(event = "interface_read_failed", error = %e);
                    Err(e)
                }
            };
            let _ = sink.send(UiMsg::Counters { token, sample });
        }
        HistoryJob::Tab(req) => {
            let outcome = match (&deps.dir, req.job) {
                (None, _) => HistoryOutcome::Unavailable,
                (Some(dir), TabJob::Load) => match load(dir) {
                    Ok(got) => {
                        let d = got.unwrap_or_default();
                        HistoryOutcome::Loaded {
                            records: d
                                .records
                                .into_iter()
                                .map(|r| (r, deps.zone.offset_secs(r.started_at)))
                                .collect(),
                            skipped: d.skipped,
                        }
                    }
                    Err(e) => {
                        tracing::warn!(event = "history_read_failed", error = e.kind());
                        HistoryOutcome::Failed(e)
                    }
                },
                (Some(dir), TabJob::Clear) => match history_file::save(dir, &[]) {
                    Ok(()) => {
                        tracing::info!(event = "history_cleared");
                        HistoryOutcome::Cleared
                    }
                    Err(e) => {
                        save_failed(e);
                        HistoryOutcome::Failed(e)
                    }
                },
            };
            let _ = sink.send(UiMsg::HistoryDone(Box::new(HistoryResult {
                epoch: req.epoch,
                job: req.job,
                outcome,
            })));
        }
    }
}

/// Saves `records`; `false` (logged) when the save failed.
fn write(dir: &std::path::Path, records: &[SessionRecord]) -> bool {
    match history_file::save(dir, records) {
        Ok(()) => true,
        Err(e) => {
            save_failed(e);
            false
        }
    }
}
