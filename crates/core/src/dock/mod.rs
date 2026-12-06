//! The Dock presence rule (task 046, spec A6): the Agent is a regular app (Dock icon, ⌘-Tab)
//! while one of its five windows ([`DockWindow`], closed list; the menu-bar popover is not one)
//! is open and Show in Dock is on, and an accessory app otherwise.
//!
//! [`DockDriver`] holds the policy last pushed to its [`DockPresence`] port (starting at
//! [`Policy::Accessory`], the launch policy) and pushes a new one only when [`desired`] differs
//! from it, so a caller that syncs once per event-loop iteration makes one push for any number
//! of window changes in that iteration. [`DockMenuItem`] is the Dock menu's closed item list and
//! [`quit_kind`] classifies a `kAEQuitApplication` event's `kAEQuitReason` (`'why?'`).

use crate::control::ActivateTarget;

/// An Agent window that counts for the Dock (closed list). The menu-bar popover is not one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockWindow {
    /// The Settings window.
    Settings,
    /// The password prompt.
    PasswordPrompt,
    /// The one-time code dialog.
    CodeDialog,
    /// The Server fingerprint trust window.
    Trust,
    /// The uninstall confirmation.
    Uninstall,
}

impl DockWindow {
    /// Every window, in the order [`OpenWindows::of`] reads its flags.
    pub const ALL: [Self; 5] = [
        Self::Settings,
        Self::PasswordPrompt,
        Self::CodeDialog,
        Self::Trust,
        Self::Uninstall,
    ];

    const fn bit(self) -> u8 {
        match self {
            Self::Settings => 1,
            Self::PasswordPrompt => 1 << 1,
            Self::CodeDialog => 1 << 2,
            Self::Trust => 1 << 3,
            Self::Uninstall => 1 << 4,
        }
    }
}

/// The set of open [`DockWindow`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpenWindows(u8);

impl OpenWindows {
    /// The set where `open[i]` tells whether `DockWindow::ALL[i]` is open.
    #[must_use]
    pub fn of(open: [bool; 5]) -> Self {
        Self(
            DockWindow::ALL
                .iter()
                .zip(open)
                .filter(|(_, o)| *o)
                .fold(0, |acc, (w, _)| acc | w.bit()),
        )
    }

    /// The set with `window` added.
    #[must_use]
    pub const fn with(self, window: DockWindow) -> Self {
        Self(self.0 | window.bit())
    }

    /// Whether `window` is in the set.
    #[must_use]
    pub const fn contains(self, window: DockWindow) -> bool {
        self.0 & window.bit() != 0
    }

    /// Whether no window is open.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// The app's activation policy (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// No Dock icon, no ⌘-Tab entry (the menu-bar app).
    Accessory,
    /// A Dock icon and a ⌘-Tab entry.
    Regular,
}

impl Policy {
    /// The policy's name, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Accessory => "accessory",
            Self::Regular => "regular",
        }
    }
}

/// `Regular` when `show_in_dock` is on and at least one window is open; `Accessory` otherwise.
#[must_use]
pub const fn desired(open: OpenWindows, show_in_dock: bool) -> Policy {
    if show_in_dock && !open.is_empty() {
        Policy::Regular
    } else {
        Policy::Accessory
    }
}

/// Sets the app's activation policy (the platform adapter; a fake in tests).
pub trait DockPresence {
    /// Sets `policy`; `false` when the OS refused it.
    fn set(&self, policy: Policy) -> bool;
}

/// The policy last pushed and the port it goes to (module docs).
#[derive(Debug)]
pub struct DockDriver<P> {
    port: P,
    applied: Policy,
}

impl<P: DockPresence> DockDriver<P> {
    /// A driver at the launch policy, `Accessory`.
    pub const fn new(port: P) -> Self {
        Self {
            port,
            applied: Policy::Accessory,
        }
    }

    /// The policy last pushed (or the launch policy).
    #[must_use]
    pub const fn applied(&self) -> Policy {
        self.applied
    }

    /// The port.
    pub const fn port(&self) -> &P {
        &self.port
    }

    /// Pushes [`desired`]`(open, show_in_dock)` when it differs from the applied policy, which
    /// then becomes it; a refusal by the port is logged `dock_policy_failed` and is not retried
    /// until the desired policy changes again.
    pub fn sync(&mut self, open: OpenWindows, show_in_dock: bool) {
        let want = desired(open, show_in_dock);
        if want == self.applied {
            return;
        }
        if !self.port.set(want) {
            tracing::warn!(event = "dock_policy_failed", policy = want.kind());
        }
        self.applied = want;
    }

    /// Where a reopen of the running app goes: the Settings window while `Regular`, the popover
    /// while `Accessory`.
    #[must_use]
    pub const fn reopen_target(&self) -> ActivateTarget {
        match self.applied {
            Policy::Regular => ActivateTarget::Settings,
            Policy::Accessory => ActivateTarget::Menu,
        }
    }
}

/// An item of the Dock menu (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockMenuItem {
    /// `Open OpenConnect UI`.
    Open,
    /// `Quit OpenConnect UI`.
    Quit,
}

impl DockMenuItem {
    /// The items, in menu order.
    pub const ALL: [Self; 2] = [Self::Open, Self::Quit];

    /// The item's title (also its accessibility label).
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Open => "Open OpenConnect UI",
            Self::Quit => "Quit OpenConnect UI",
        }
    }
}

/// How a `kAEQuitApplication` event is handled (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitKind {
    /// Through the popover's Quit path (the Quit question while a Tunnel is up).
    User,
    /// A system quit: the app terminates as `AppKit` does by default.
    System,
}

/// `kAEQuitAll`.
pub const QUIT_ALL: u32 = u32::from_be_bytes(*b"quia");
/// `kAEShutDown`.
pub const SHUT_DOWN: u32 = u32::from_be_bytes(*b"shut");
/// `kAERestart`.
pub const RESTART: u32 = u32::from_be_bytes(*b"rest");
/// `kAEReallyLogOut`.
pub const REALLY_LOG_OUT: u32 = u32::from_be_bytes(*b"rlgo");
/// The reasons that are a system quit (closed list; `AERegistry.h` `kAEQuitReason`).
pub const SYSTEM_QUIT_REASONS: [u32; 4] = [QUIT_ALL, SHUT_DOWN, RESTART, REALLY_LOG_OUT];

/// `System` for a reason in [`SYSTEM_QUIT_REASONS`]; `User` for no reason and every other code.
#[must_use]
pub fn quit_kind(reason: Option<u32>) -> QuitKind {
    match reason {
        Some(code) if SYSTEM_QUIT_REASONS.contains(&code) => QuitKind::System,
        Some(_) | None => QuitKind::User,
    }
}

#[cfg(test)]
mod tests;
