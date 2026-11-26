//! A recording `Notifier` for the controller tests (task 015): it answers the authorization
//! request as its mode says and records each post with the thread that made it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

use ocui_core::notify::{AuthAnswer, Notice, Notifier};

/// How the fake answers the authorization request (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `Granted` at once.
    Grant,
    /// `Denied` at once.
    Deny,
    /// Never on its own: the test calls [`RecordingNotifier::answer`].
    Hold,
}

/// One post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub identifier: String,
    pub thread_id: String,
    pub title: String,
    pub body: String,
    pub thread: ThreadId,
}

type Answer = Box<dyn FnOnce(AuthAnswer) + Send>;

struct Inner {
    mode: Mode,
    requests: AtomicUsize,
    posts: Mutex<Vec<Posted>>,
    held: Mutex<Option<Answer>>,
}

/// The fake; clones share their records.
#[derive(Clone)]
pub struct RecordingNotifier(Arc<Inner>);

impl RecordingNotifier {
    pub fn new(mode: Mode) -> Self {
        Self(Arc::new(Inner {
            mode,
            requests: AtomicUsize::new(0),
            posts: Mutex::new(Vec::new()),
            held: Mutex::new(None),
        }))
    }

    /// A boxed clone for `ControllerDeps::notifier`.
    pub fn boxed(&self) -> Box<dyn Notifier> {
        Box::new(self.clone())
    }

    /// The authorization requests so far.
    pub fn requests(&self) -> usize {
        self.0.requests.load(Ordering::SeqCst)
    }

    /// The posts so far.
    pub fn posts(&self) -> Vec<Posted> {
        self.0.posts.lock().unwrap().clone()
    }

    /// The titles of the posts so far.
    pub fn titles(&self) -> Vec<String> {
        self.posts().into_iter().map(|p| p.title).collect()
    }

    /// Answers a held request (mode `Hold`); `false` when none is held.
    pub fn answer(&self, a: AuthAnswer) -> bool {
        let held = self.0.held.lock().unwrap().take();
        held.map(|f| f(a)).is_some()
    }
}

impl Notifier for RecordingNotifier {
    fn request_authorization(&self, answer: Answer) {
        self.0.requests.fetch_add(1, Ordering::SeqCst);
        match self.0.mode {
            Mode::Grant => answer(AuthAnswer::Granted),
            Mode::Deny => answer(AuthAnswer::Denied),
            Mode::Hold => *self.0.held.lock().unwrap() = Some(answer),
        }
    }

    fn post(&self, notice: &Notice) {
        self.0.posts.lock().unwrap().push(Posted {
            identifier: notice.identifier(),
            thread_id: notice.thread_id(),
            title: notice.title().to_owned(),
            body: notice.body().to_owned(),
            thread: std::thread::current().id(),
        });
    }
}
