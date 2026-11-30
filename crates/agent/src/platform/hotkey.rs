//! The toggle shortcut's OS side (task 024, ADR 0011): `global-hotkey`, which registers through
//! Carbon's `RegisterEventHotKey` (no Accessibility permission), on the main thread.
//!
//! [`MacHotkeys`] holds one registration at a time. The manager is created at the first call,
//! on the main thread (it installs a handler on the application's event target). Errors are
//! mapped by [`map_error`]: a closed table per call, and `Unavailable` for every other pair.
//! [`install_handler`] sets the crate's one event handler: it calls the given closure for each
//! `Pressed` event and ignores `Released`. The closure runs on the main thread (Carbon's
//! callback) and must only send.
//!
//! Only keys of `ocui_core::hotkey::Key` reach the crate, so its media-key path (a
//! `CGEventTap`, which needs the Accessibility permission) never runs.

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::MainThreadMarker;
use ocui_core::hotkey::{HotkeyError, Hotkeys, Shortcut};

use crate::keys::{accel_mods, code_of};

/// The call that failed (closed list), for [`map_error`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// Creating the manager.
    Start,
    /// Registering.
    Register,
    /// Unregistering.
    Unregister,
}

/// The port error of a crate error (closed table; every other pair → `Unavailable`).
#[must_use]
#[allow(
    clippy::match_same_arms,
    reason = "the listed register row is the table; the wildcard is the refusing default"
)]
pub const fn map_error(e: &global_hotkey::Error, at: Call) -> HotkeyError {
    match (at, e) {
        (Call::Start, _) => HotkeyError::ManagerFailed,
        (Call::Unregister, _) => HotkeyError::UnregisterFailed,
        (
            Call::Register,
            global_hotkey::Error::AlreadyRegistered(_) | global_hotkey::Error::FailedToRegister(_),
        ) => HotkeyError::Unavailable,
        // Any other error of a register call refuses too (the crate's enum is non_exhaustive).
        _ => HotkeyError::Unavailable,
    }
}

/// `true` for a key-down event.
#[must_use]
pub const fn is_press(state: HotKeyState) -> bool {
    matches!(state, HotKeyState::Pressed)
}

/// Sets the crate's event handler: `on_press` runs for each `Pressed` event.
pub fn install_handler(on_press: impl Fn() + Send + Sync + 'static) {
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if is_press(e.state) {
            on_press();
        }
    }));
}

fn hot_key(s: Shortcut) -> HotKey {
    HotKey::new(Some(accel_mods(s.mods())), code_of(s.key()))
}

/// The macOS adapter of [`Hotkeys`] (main thread only).
pub struct MacHotkeys {
    _mtm: MainThreadMarker,
    manager: Option<GlobalHotKeyManager>,
    current: Option<HotKey>,
}

/// The adapter, when called on the main thread (`None` elsewhere).
#[must_use]
pub fn main_hotkeys() -> Option<MacHotkeys> {
    MainThreadMarker::new().map(MacHotkeys::new)
}

impl MacHotkeys {
    /// An adapter with nothing registered.
    #[must_use]
    pub const fn new(mtm: MainThreadMarker) -> Self {
        Self {
            _mtm: mtm,
            manager: None,
            current: None,
        }
    }

    fn manager(&mut self) -> Result<&GlobalHotKeyManager, HotkeyError> {
        if self.manager.is_none() {
            let m = GlobalHotKeyManager::new().map_err(|e| map_error(&e, Call::Start))?;
            self.manager = Some(m);
        }
        self.manager.as_ref().ok_or(HotkeyError::ManagerFailed)
    }
}

impl Hotkeys for MacHotkeys {
    fn register(&mut self, shortcut: Shortcut) -> Result<(), HotkeyError> {
        let hk = hot_key(shortcut);
        self.manager()?
            .register(hk)
            .map_err(|e| map_error(&e, Call::Register))?;
        self.current = Some(hk);
        Ok(())
    }

    fn unregister(&mut self) -> Result<(), HotkeyError> {
        let Some(hk) = self.current.take() else {
            return Ok(());
        };
        let r = self
            .manager()?
            .unregister(hk)
            .map_err(|e| map_error(&e, Call::Unregister));
        if let Err(e) = r {
            tracing::warn!(event = "hotkey_unregister_failed", kind = e.kind());
        }
        r
    }

    fn probe(&mut self, shortcut: Shortcut) -> Result<(), HotkeyError> {
        let hk = hot_key(shortcut);
        let m = self.manager()?;
        m.register(hk).map_err(|e| map_error(&e, Call::Register))?;
        if let Err(e) = m.unregister(hk) {
            let kind = map_error(&e, Call::Unregister).kind();
            tracing::warn!(event = "hotkey_unregister_failed", kind);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use global_hotkey::hotkey::{Code, Modifiers};

    use super::*;

    /// T26: only key-down events are forwarded.
    #[test]
    fn is_press_only_for_pressed() {
        assert!(is_press(HotKeyState::Pressed));
        assert!(!is_press(HotKeyState::Released));
    }

    /// T31 (G5): the error table and its refusing default, built from the crate's own variants.
    #[test]
    fn error_map() {
        let hk = HotKey::new(Some(Modifiers::META), Code::KeyK);
        let os = || global_hotkey::Error::OsError(std::io::Error::other(""));
        let rows = [
            (
                Call::Register,
                global_hotkey::Error::AlreadyRegistered(hk),
                HotkeyError::Unavailable,
            ),
            (
                Call::Register,
                global_hotkey::Error::FailedToRegister(String::new()),
                HotkeyError::Unavailable,
            ),
            (Call::Start, os(), HotkeyError::ManagerFailed),
            (
                Call::Start,
                global_hotkey::Error::FailedToRegister(String::new()),
                HotkeyError::ManagerFailed,
            ),
            (
                Call::Unregister,
                global_hotkey::Error::FailedToUnRegister(hk),
                HotkeyError::UnregisterFailed,
            ),
            (Call::Register, os(), HotkeyError::Unavailable),
            (
                Call::Register,
                global_hotkey::Error::FailedToUnRegister(hk),
                HotkeyError::Unavailable,
            ),
            (
                Call::Register,
                global_hotkey::Error::FailedToWatchMediaKeyEvent,
                HotkeyError::Unavailable,
            ),
            (
                Call::Register,
                global_hotkey::Error::HotKeyParseError(
                    global_hotkey::hotkey::HotKeyParseError::EmptyToken(String::new()),
                ),
                HotkeyError::Unavailable,
            ),
        ];
        for (at, e, want) in rows {
            assert_eq!(map_error(&e, at), want, "{at:?} {e:?}");
        }
    }

    /// The crate's hotkey of a shortcut carries the same modifiers and key.
    #[test]
    fn hot_key_matches() {
        let s = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
        let hk = hot_key(s);
        assert!(hk.matches(
            Modifiers::CONTROL | Modifiers::ALT | Modifiers::META,
            Code::KeyV
        ));
    }
}
