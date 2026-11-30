//! The platform port of the global hotkey (task 024). The Agent's adapter registers through
//! Carbon on the main thread; tests use a fake. The Agent registers at most one shortcut.

use super::Shortcut;

/// Why a registration call failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    /// macOS refused the combination (taken by another app, or refused).
    #[error("the shortcut is unavailable")]
    Unavailable,
    /// The hotkey manager could not start.
    #[error("the hotkey manager could not start")]
    ManagerFailed,
    /// macOS refused to unregister the shortcut.
    #[error("the shortcut could not be unregistered")]
    UnregisterFailed,
}

impl HotkeyError {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::ManagerFailed => "manager_failed",
            Self::UnregisterFailed => "unregister_failed",
        }
    }
}

/// What the registration of the stored shortcut came to (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HotkeyStatus {
    /// Nothing is registered (none stored, or recording).
    #[default]
    None,
    /// This shortcut is registered.
    Registered(Shortcut),
    /// Registering this shortcut failed.
    Unavailable(Shortcut),
}

/// The OS's global hotkeys (main thread).
pub trait Hotkeys {
    /// Registers `shortcut`; the caller unregisters a previous one first.
    ///
    /// # Errors
    ///
    /// [`HotkeyError`] when macOS refuses it.
    fn register(&mut self, shortcut: Shortcut) -> Result<(), HotkeyError>;

    /// Unregisters the registered shortcut, if any. The slot is empty afterwards either way.
    ///
    /// # Errors
    ///
    /// [`HotkeyError::UnregisterFailed`] when macOS refused.
    fn unregister(&mut self) -> Result<(), HotkeyError>;

    /// Registers `shortcut` and unregisters it at once: whether it can be registered now.
    ///
    /// # Errors
    ///
    /// [`HotkeyError`] when macOS refuses it.
    fn probe(&mut self, shortcut: Shortcut) -> Result<(), HotkeyError>;
}
