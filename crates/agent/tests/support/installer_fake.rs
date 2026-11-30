//! Task 029: a recording `HelperInstaller` for the controller tests. `locate` builds its
//! `CheckedScript` with the core's own check over `<bundle>/Contents/Resources/helper/<file>`
//! (no files needed), `uid` is 501, and `run` records each argv, waits on an optional gate,
//! calls an optional hook and returns the configured outcome.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ocui_core::helper_setup::{
    AdminArgv, AllowedUid, CheckedScript, HelperInstaller, InstallOutcome, Refusal, ScriptKind,
};

const WAIT: Duration = Duration::from_secs(10);

/// What `run` does.
#[derive(Default)]
struct Shared {
    runs: Mutex<Vec<Vec<String>>>,
    runs_cv: Condvar,
    held: Mutex<bool>,
    held_cv: Condvar,
}

/// The fake installer.
pub struct RecordingInstaller {
    bundle: PathBuf,
    outcome: Mutex<InstallOutcome>,
    shared: Arc<Shared>,
    hook: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

#[allow(dead_code, reason = "each test binary uses a part of the fake")]
impl RecordingInstaller {
    /// A fake for the app at `bundle` whose runs end with `outcome`.
    pub fn new(bundle: &str, outcome: InstallOutcome) -> Arc<Self> {
        Arc::new(Self {
            bundle: PathBuf::from(bundle),
            outcome: Mutex::new(outcome),
            shared: Arc::new(Shared::default()),
            hook: Mutex::new(None),
        })
    }

    /// Sets the outcome of the next runs.
    pub fn set_outcome(&self, outcome: InstallOutcome) {
        *self.outcome.lock().unwrap() = outcome;
    }

    /// Runs `hook` in each `run`, after recording, before returning.
    pub fn on_run(&self, hook: impl FnMut() + Send + 'static) {
        *self.hook.lock().unwrap() = Some(Box::new(hook));
    }

    /// Holds every `run` until [`RecordingInstaller::release`].
    pub fn hold(&self) {
        *self.shared.held.lock().unwrap() = true;
    }

    /// Releases held runs.
    pub fn release(&self) {
        *self.shared.held.lock().unwrap() = false;
        self.shared.held_cv.notify_all();
    }

    /// The argv of every run so far.
    pub fn runs(&self) -> Vec<Vec<String>> {
        self.shared.runs.lock().unwrap().clone()
    }

    /// Waits until `n` runs started.
    pub fn wait_runs(&self, n: usize) {
        let mut runs = self.shared.runs.lock().unwrap();
        let end = std::time::Instant::now() + WAIT;
        while runs.len() < n {
            let left = end.saturating_duration_since(std::time::Instant::now());
            assert!(!left.is_zero(), "no {n} run(s) within 10 s");
            runs = self.shared.runs_cv.wait_timeout(runs, left).unwrap().0;
        }
    }
}

impl HelperInstaller for RecordingInstaller {
    fn locate(&self, kind: ScriptKind) -> Result<CheckedScript, Refusal> {
        let script = self
            .bundle
            .join("Contents/Resources/helper")
            .join(kind.file_name());
        CheckedScript::new(kind, &self.bundle, &script)
    }

    fn uid(&self) -> Option<AllowedUid> {
        AllowedUid::new(501)
    }

    fn run(&self, argv: &AdminArgv) -> InstallOutcome {
        {
            let mut runs = self.shared.runs.lock().unwrap();
            runs.push(argv.as_slice().to_vec());
            self.shared.runs_cv.notify_all();
        }
        let mut held = self.shared.held.lock().unwrap();
        while *held {
            held = self.shared.held_cv.wait(held).unwrap();
        }
        drop(held);
        if let Some(hook) = self.hook.lock().unwrap().as_mut() {
            hook();
        }
        *self.outcome.lock().unwrap()
    }
}
