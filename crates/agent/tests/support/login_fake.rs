//! A fake login item (task 021): a settable raw status, queued register / unregister errors, an
//! optional gate that holds register / unregister until opened, a call log with the calling
//! thread's name, the highest number of calls that ran at once, and a settable app location
//! (default `Applications`; `location` calls are not logged). A successful register sets
//! the raw status to 1 (enabled), a successful unregister to 0 (not registered), like macOS.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

use ocui_core::login_item::{AppLocation, LoginItem, LoginItemError};

/// One call: its name and the thread it ran on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub name: &'static str,
    pub thread: Option<String>,
}

#[derive(Default)]
struct State {
    raw: isize,
    location: Option<AppLocation>,
    register_errors: VecDeque<LoginItemError>,
    unregister_errors: VecDeque<LoginItemError>,
    calls: Vec<Call>,
    running: usize,
    max_running: usize,
    gated: bool,
    open: bool,
    entered: usize,
}

/// See the module docs.
#[derive(Default)]
pub struct FakeLoginItem {
    state: Mutex<State>,
    cv: Condvar,
}

impl FakeLoginItem {
    /// A fake reporting `raw`, not gated.
    pub fn new(raw: isize) -> Arc<Self> {
        let f = Self::default();
        f.state.lock().unwrap().raw = raw;
        Arc::new(f)
    }
    /// A fake reporting `raw` whose register / unregister wait for [`Self::open_gate`].
    pub fn gated(raw: isize) -> Arc<Self> {
        let f = Self::new(raw);
        f.state.lock().unwrap().gated = true;
        f
    }
    /// Sets the raw status (as System Settings would).
    pub fn set_raw(&self, raw: isize) {
        self.state.lock().unwrap().raw = raw;
    }
    /// Sets the app's location (default `Applications`).
    pub fn set_location(&self, location: AppLocation) {
        self.state.lock().unwrap().location = Some(location);
    }
    /// The next register fails with `e`.
    pub fn fail_register(&self, e: LoginItemError) {
        self.state.lock().unwrap().register_errors.push_back(e);
    }
    /// The calls so far, by name.
    pub fn names(&self) -> Vec<&'static str> {
        self.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .map(|c| c.name)
            .collect()
    }
    /// The calls so far.
    pub fn calls(&self) -> Vec<Call> {
        self.state.lock().unwrap().calls.clone()
    }
    /// The most calls that ran at the same time.
    pub fn max_running(&self) -> usize {
        self.state.lock().unwrap().max_running
    }
    /// Waits until `n` gated calls have entered the gate.
    pub fn wait_entered(&self, n: usize) {
        let mut s = self.state.lock().unwrap();
        while s.entered < n {
            s = self.cv.wait(s).unwrap();
        }
    }
    /// Lets every gated call through, now and later.
    pub fn open_gate(&self) {
        self.state.lock().unwrap().open = true;
        self.cv.notify_all();
    }

    fn enter(&self, name: &'static str, gate: bool) -> std::sync::MutexGuard<'_, State> {
        let mut s = self.state.lock().unwrap();
        s.calls.push(Call {
            name,
            thread: std::thread::current().name().map(str::to_owned),
        });
        s.running += 1;
        s.max_running = s.max_running.max(s.running);
        if gate && s.gated {
            s.entered += 1;
            self.cv.notify_all();
            while !s.open {
                s = self.cv.wait(s).unwrap();
            }
        }
        s
    }

    fn leave(mut s: std::sync::MutexGuard<'_, State>) {
        s.running -= 1;
    }
}

impl LoginItem for FakeLoginItem {
    fn status(&self) -> isize {
        let s = self.enter("status", false);
        let raw = s.raw;
        Self::leave(s);
        raw
    }
    fn register(&self) -> Result<(), LoginItemError> {
        let mut s = self.enter("register", true);
        let r = if let Some(e) = s.register_errors.pop_front() {
            Err(e)
        } else {
            s.raw = 1;
            Ok(())
        };
        Self::leave(s);
        r
    }
    fn unregister(&self) -> Result<(), LoginItemError> {
        let mut s = self.enter("unregister", true);
        let r = if let Some(e) = s.unregister_errors.pop_front() {
            Err(e)
        } else {
            s.raw = 0;
            Ok(())
        };
        Self::leave(s);
        r
    }
    fn open_login_items(&self) {
        let s = self.enter("open", false);
        Self::leave(s);
    }
    fn location(&self) -> AppLocation {
        self.state
            .lock()
            .unwrap()
            .location
            .unwrap_or(AppLocation::Applications)
    }
}
