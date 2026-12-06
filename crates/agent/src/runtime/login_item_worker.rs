//! The login-item worker (task 021): runs every login-item call (status, register, unregister,
//! Open Login Items) on its own thread, [`LOGIN_ITEM_THREAD`], one request at a time and in the
//! order sent, and sends each result back as [`UiMsg::LoginItemDone`]. One thread and one
//! channel: two calls never overlap. Log lines carry the job, the status tag, the location tag
//! and the error code only.

use std::io;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use ocui_core::login_item::{self, LoginItem, LoginItemRequest, LoginItemResult};

use super::{UiMsg, UiSink};

/// The worker thread's name.
pub const LOGIN_ITEM_THREAD: &str = "login-item-worker";

/// The log line of a result: `event = "login_item"`, the job, the status tag (`unknown` for a
/// raw value outside the known four), the location tag and the error code when the call failed.
pub fn log_result(r: &LoginItemResult) {
    let status = r.status.map_or("unknown", |s| s.tag());
    let location = r.location.tag();
    match r.call {
        Ok(()) => tracing::info!(event = "login_item", job = r.job.tag(), status, location),
        Err(e) => {
            tracing::warn!(
                event = "login_item",
                job = r.job.tag(),
                status,
                location,
                error = e.code()
            );
        }
    }
}

/// The running worker: a sender and its thread.
#[derive(Debug)]
pub struct LoginItemWorker {
    tx: mpsc::Sender<LoginItemRequest>,
    thread: JoinHandle<()>,
}

impl LoginItemWorker {
    /// Starts the worker thread over `item`; each result goes to `sink`. The thread logs through
    /// the caller's `tracing` dispatcher.
    ///
    /// # Errors
    /// When the OS can't start the thread.
    pub fn spawn(item: Arc<dyn LoginItem>, sink: Arc<dyn UiSink>) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<LoginItemRequest>();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let thread = thread::Builder::new()
            .name(LOGIN_ITEM_THREAD.to_owned())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    for req in rx {
                        if let Some(r) = login_item::run(item.as_ref(), req) {
                            log_result(&r);
                            let _ = sink.send(UiMsg::LoginItemDone(r));
                        }
                    }
                });
            })?;
        Ok(Self { tx, thread })
    }

    /// Queues `req` without blocking; `false` when the thread has ended.
    #[must_use]
    pub fn send(&self, req: LoginItemRequest) -> bool {
        self.tx.send(req).is_ok()
    }

    /// Stops taking requests, lets the thread run the queued ones and joins it; `false` when the
    /// thread panicked.
    #[must_use]
    pub fn finish(self) -> bool {
        drop(self.tx);
        self.thread.join().is_ok()
    }
}
