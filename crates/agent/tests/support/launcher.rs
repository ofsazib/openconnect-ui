//! A fake SSO sign-in launcher for the controller tests (task 020): counts launches, records the
//! thread each ran on, can hold a launch on a gate, and hands out a child whose stdout the test
//! writes and whose kills it counts. It spawns through `KillCell::spawn_with`, as the real
//! launcher does.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use agent::runtime::sso::{ChildControl, KillCell, LaunchError, Launcher, SignInChild};
use ocui_core::openconnect::sso::AuthArgs;
use tokio::io::{AsyncWriteExt as _, DuplexStream};

/// Upper bound for each wait (a safety net, not a timing assumption).
pub const WAIT: Duration = Duration::from_secs(10);

/// Counts the kills of one child.
#[derive(Default)]
pub struct Kills(AtomicUsize);

impl Kills {
    /// The kills so far.
    pub fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

struct Control(Arc<Kills>);

impl ChildControl for Control {
    fn kill(&self) {
        self.0.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct State {
    launches: usize,
    threads: Vec<String>,
    args: Vec<Vec<String>>,
    held: bool,
    entered: usize,
    writers: Vec<DuplexStream>,
    kills: Vec<Arc<Kills>>,
}

/// The fake (see the module docs).
#[derive(Default)]
pub struct FakeLauncher {
    state: Mutex<State>,
    cv: Condvar,
}

impl FakeLauncher {
    /// A launcher whose launches run at once.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// A launcher whose launches wait in `launch` until [`FakeLauncher::open`].
    pub fn held() -> Arc<Self> {
        let l = Self::default();
        l.state.lock().unwrap().held = true;
        Arc::new(l)
    }

    /// Lets held launches go on.
    pub fn open(&self) {
        self.state.lock().unwrap().held = false;
        self.cv.notify_all();
    }

    /// Waits until `n` launches have entered `launch`.
    pub fn wait_entered(&self, n: usize) {
        let (s, t) = self
            .cv
            .wait_timeout_while(self.state.lock().unwrap(), WAIT, |s| s.entered < n)
            .unwrap();
        assert!(!t.timed_out(), "launch not entered ({} of {n})", s.entered);
    }

    /// Waits until `n` children exist.
    pub fn wait_children(&self, n: usize) {
        let (s, t) = self
            .cv
            .wait_timeout_while(self.state.lock().unwrap(), WAIT, |s| s.kills.len() < n)
            .unwrap();
        assert!(!t.timed_out(), "no child ({} of {n})", s.kills.len());
    }

    /// Launches that entered `launch` (spawned or not).
    pub fn entered_count(&self) -> usize {
        self.state.lock().unwrap().entered
    }

    /// Completed launches (children spawned).
    pub fn launches(&self) -> usize {
        self.state.lock().unwrap().launches
    }

    /// The thread names `launch` ran on.
    pub fn threads(&self) -> Vec<String> {
        self.state.lock().unwrap().threads.clone()
    }

    /// The argv of each launch.
    pub fn args(&self) -> Vec<Vec<String>> {
        self.state.lock().unwrap().args.clone()
    }

    /// The kill counter of child `i`.
    pub fn kills(&self, i: usize) -> Arc<Kills> {
        Arc::clone(&self.state.lock().unwrap().kills[i])
    }

    /// The stdout writer of child `i` (taken once).
    pub fn take_writer(&self, i: usize) -> DuplexStream {
        let mut s = self.state.lock().unwrap();
        let (a, _) = tokio::io::duplex(1);
        std::mem::replace(&mut s.writers[i], a)
    }

    /// Writes `bytes` to child `i`'s stdout on a fresh runtime, then keeps the stream open
    /// (`close = false`) or closes it (`close = true`).
    pub fn write(&self, i: usize, bytes: &[u8], close: bool) {
        let mut w = self.take_writer(i);
        let bytes = bytes.to_vec();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            w.write_all(&bytes).await.unwrap();
            w.flush().await.unwrap();
        });
        if close {
            drop(w);
        } else {
            self.state.lock().unwrap().writers[i] = w;
        }
    }
}

impl Launcher for FakeLauncher {
    fn launch(&self, args: &AuthArgs, cell: &KillCell) -> Result<SignInChild, LaunchError> {
        {
            let mut s = self.state.lock().unwrap();
            s.entered += 1;
            s.threads
                .push(std::thread::current().name().unwrap_or("").to_owned());
            s.args.push(args.tokens().to_vec());
            self.cv.notify_all();
            let (_s, _t) = self.cv.wait_timeout_while(s, WAIT, |s| s.held).unwrap();
        }
        cell.spawn_with(|| {
            let (reader, writer) = tokio::io::duplex(64 * 1024);
            let kills = Arc::new(Kills::default());
            let mut s = self.state.lock().unwrap();
            s.launches += 1;
            s.writers.push(writer);
            s.kills.push(Arc::clone(&kills));
            self.cv.notify_all();
            Ok(SignInChild::new(Box::new(reader), Arc::new(Control(kills))))
        })
    }
}
