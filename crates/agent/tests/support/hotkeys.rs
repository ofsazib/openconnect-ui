//! A fake of the global hotkey port (task 024): records each call; registrations of the
//! shortcuts in its fail set, and unregisters while `fail_unregister` is set, are refused.

#![allow(dead_code, reason = "each test binary uses a subset")]

use std::sync::{Arc, Mutex};

use ocui_core::hotkey::{HotkeyError, Hotkeys, Shortcut};

/// One call (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// `register`.
    Register(Shortcut),
    /// `unregister`.
    Unregister,
    /// `probe`.
    Probe(Shortcut),
}

#[derive(Default)]
struct Inner {
    calls: Vec<Call>,
    fail: Vec<Shortcut>,
    fail_unregister: bool,
}

/// The fake; clones share their state.
#[derive(Clone, Default)]
pub struct FakeHotkeys(Arc<Mutex<Inner>>);

impl FakeHotkeys {
    /// A fake that accepts everything.
    pub fn new() -> Self {
        Self::default()
    }

    /// A boxed handle for `ControllerDeps`.
    pub fn boxed(&self) -> Box<dyn Hotkeys> {
        Box::new(self.clone())
    }

    /// Refuses `register` and `probe` of `s` from now on.
    pub fn fail(&self, s: Shortcut) {
        self.0.lock().unwrap().fail.push(s);
    }

    /// Refuses (or accepts again) `unregister`.
    pub fn fail_unregister(&self, on: bool) {
        self.0.lock().unwrap().fail_unregister = on;
    }

    /// The calls so far.
    pub fn calls(&self) -> Vec<Call> {
        self.0.lock().unwrap().calls.clone()
    }
}

impl Hotkeys for FakeHotkeys {
    fn register(&mut self, shortcut: Shortcut) -> Result<(), HotkeyError> {
        let mut g = self.0.lock().unwrap();
        g.calls.push(Call::Register(shortcut));
        if g.fail.contains(&shortcut) {
            Err(HotkeyError::Unavailable)
        } else {
            Ok(())
        }
    }

    fn unregister(&mut self) -> Result<(), HotkeyError> {
        let mut g = self.0.lock().unwrap();
        g.calls.push(Call::Unregister);
        if g.fail_unregister {
            Err(HotkeyError::UnregisterFailed)
        } else {
            Ok(())
        }
    }

    fn probe(&mut self, shortcut: Shortcut) -> Result<(), HotkeyError> {
        let mut g = self.0.lock().unwrap();
        g.calls.push(Call::Probe(shortcut));
        if g.fail.contains(&shortcut) {
            Err(HotkeyError::Unavailable)
        } else {
            Ok(())
        }
    }
}
