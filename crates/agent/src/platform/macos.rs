//! macOS adapter.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertStyle, NSApplication,
    NSModalResponseOK, NSOpenPanel, NSScreen, NSWorkspace,
};
use objc2_foundation::{NSArray, NSRect, NSString, NSURL};
use ocui_core::popover::Rect;
use ocui_core::trust_model::MismatchChoice;
use ocui_core::ui_model::QuitChoice;
use winit::error::EventLoopError;
use winit::event_loop::EventLoop;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

use crate::ui::controller::Desktop;
use crate::ui::tray::UserEvent;

/// In debug builds, panics with `<what> on the main thread` when called on the main thread
/// (the Helper connection and the Keychain block; task 009 AC10). Release builds check nothing.
pub fn debug_assert_off_main(what: &str) {
    debug_assert!(
        MainThreadMarker::new().is_none(),
        "{what} on the main thread"
    );
}

/// Makes the Agent the active app (so its window comes to the front). Does nothing off the main
/// thread.
pub fn activate_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        // reason: `activate` exists only from macOS 14; the app supports macOS 13.
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    }
}

/// The primary screen's (`NSScreen::screens` index 0, the one with the menu bar) `frame` and
/// `visibleFrame`, in points; `None` off the main thread or with no screen.
fn primary_screen_frames() -> Option<(NSRect, NSRect)> {
    let mtm = MainThreadMarker::new()?;
    let screen = NSScreen::screens(mtm).firstObject()?;
    Some((screen.frame(), screen.visibleFrame()))
}

/// The primary screen's visible area (`visibleFrame`: the screen less the menu bar and the
/// Dock) as a rect in points with a top-left origin, the frame winit uses (task 043.01: the
/// popover's clamp and the popover self-test's check); `None` off the main thread or with no
/// screen.
#[must_use]
pub fn primary_visible_area() -> Option<Rect> {
    let (frame, visible) = primary_screen_frames()?;
    let top = frame.origin.y + frame.size.height;
    Some(Rect {
        x: visible.origin.x,
        y: top - (visible.origin.y + visible.size.height),
        w: visible.size.width,
        h: visible.size.height,
    })
}

/// The menu-bar item's autosave name as `AppKit` holds it (`NSStatusItem.autosaveName`, task
/// 043.02 AC 1); `None` off the main thread or when `tray-icon` has no status item.
#[must_use]
pub fn status_item_autosave_name(tray: &tray_icon::TrayIcon) -> Option<String> {
    MainThreadMarker::new()?;
    Some(tray.ns_status_item()?.autosaveName().to_string())
}

/// The `AppKit` side of the menu: the Quit question (`NSAlert`) and opening a folder in Finder
/// (`NSWorkspace`). Built only with a `MainThreadMarker`, so only on the main thread.
pub struct MacDesktop {
    mtm: MainThreadMarker,
}

/// The `AppKit` adapter, when called on the main thread; `None` elsewhere.
#[must_use]
pub fn main_desktop() -> Option<MacDesktop> {
    MainThreadMarker::new().map(MacDesktop::new)
}

impl MacDesktop {
    /// The adapter for the main thread `mtm` proves.
    #[must_use]
    pub const fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }
}

impl Desktop for MacDesktop {
    /// An app-modal `NSAlert` with buttons added in this order: `Disconnect and Quit` (the first
    /// button: default, Return), `Quit and Keep VPN Running`, `Cancel` (`AppKit` gives a button
    /// titled `Cancel` the Escape key). First → `DisconnectAndQuit`, second → `KeepRunning`,
    /// every other response → `Cancel`.
    fn ask_quit(&self) -> QuitChoice {
        let app = NSApplication::sharedApplication(self.mtm);
        // reason: `activate` exists only from macOS 14; the app supports macOS 13.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let alert = NSAlert::new(self.mtm);
        alert.setMessageText(&NSString::from_str("Quit OpenConnect UI?"));
        alert.setInformativeText(&NSString::from_str("A VPN connection is active."));
        for title in ["Disconnect and Quit", "Quit and Keep VPN Running", "Cancel"] {
            alert.addButtonWithTitle(&NSString::from_str(title));
        }
        let response = alert.runModal();
        if response == NSAlertFirstButtonReturn {
            QuitChoice::DisconnectAndQuit
        } else if response == NSAlertSecondButtonReturn {
            QuitChoice::KeepRunning
        } else {
            QuitChoice::Cancel
        }
    }

    /// Task 013: an app-modal `NSAlert` with the critical style, message `Server identity
    /// changed`, the Profile named in the text, and buttons added in this order: `Cancel` (the
    /// first button: default, Return; `AppKit` gives a button titled `Cancel` the Escape key) and
    /// `Show Details…`. Second → `ShowDetails`, every other response → `Cancel`.
    fn mismatch_alert(&self, name: &str) -> MismatchChoice {
        let app = NSApplication::sharedApplication(self.mtm);
        // reason: `activate` exists only from macOS 14; the app supports macOS 13.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let alert = NSAlert::new(self.mtm);
        alert.setAlertStyle(NSAlertStyle::Critical);
        alert.setMessageText(&NSString::from_str("Server identity changed"));
        alert.setInformativeText(&NSString::from_str(&format!(
            "The server of {name} presented a different key from the one pinned for this \
             Profile. Someone may be intercepting the connection. Nothing was connected."
        )));
        for title in ["Cancel", "Show Details…"] {
            alert.addButtonWithTitle(&NSString::from_str(title));
        }
        if alert.runModal() == NSAlertSecondButtonReturn {
            MismatchChoice::ShowDetails
        } else {
            MismatchChoice::Cancel
        }
    }

    /// `NSApplication.isActive`.
    fn app_in_front(&self) -> bool {
        NSApplication::sharedApplication(self.mtm).isActive()
    }

    /// `NSWorkspace openURL:` of a file URL; `false` for a non-UTF-8 path or when `AppKit` refuses.
    fn open_folder(&self, dir: &Path) -> bool {
        let Some(path) = dir.to_str() else {
            return false;
        };
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSWorkspace::sharedWorkspace().openURL(&url)
    }

    /// An app-modal `NSOpenPanel`: one file, no folders, filtered to `.xml` (the filter is a
    /// convenience; the import reader checks the file). `OK` with a file URL → its path; every
    /// other response → `None`.
    fn choose_xml_file(&self) -> Option<PathBuf> {
        // reason: `activate` exists only from macOS 14; the app supports macOS 13.
        #[allow(deprecated)]
        NSApplication::sharedApplication(self.mtm).activateIgnoringOtherApps(true);
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        let types = NSArray::from_retained_slice(&[NSString::from_str("xml")]);
        // reason: `allowedContentTypes` needs the UniformTypeIdentifiers crate; this filter is UX only.
        #[allow(deprecated)]
        panel.setAllowedFileTypes(Some(&types));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let path = panel.URL()?.path()?;
        Some(PathBuf::from(path.to_string()))
    }
}

/// The main-thread event loop, with the accessory activation policy (no Dock icon when run
/// outside the bundle; the bundle's `LSUIElement` does the same inside it) and no default app
/// menu (task 024): winit's default menu has the key equivalents ⌘Q, ⌘H and ⌥⌘H, which `AppKit`
/// runs before a window sees the key, so the shortcut recorder could not see them and ⌘Q would
/// quit without the Quit question. The Agent shows no menu bar (accessory app), so this menu is
/// shown nowhere. The builder is one chain (`tests/build_config.rs` checks it with `syn`).
pub fn event_loop() -> Result<EventLoop<UserEvent>, EventLoopError> {
    EventLoop::with_user_event()
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_default_menu(false)
        .build()
}

/// `HOME` is unset, empty or not an absolute path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("HOME is unset, empty or not an absolute path")]
pub struct HomeError;

/// `~/Library/Application Support`, from the `HOME` environment variable.
pub fn app_support_dir() -> Result<PathBuf, HomeError> {
    app_support_from_home(std::env::var_os("HOME").as_deref())
}

/// `<home>/Library/Application Support` for an absolute, non-empty `home`.
fn app_support_from_home(home: Option<&OsStr>) -> Result<PathBuf, HomeError> {
    let home = Path::new(home.ok_or(HomeError)?);
    if !home.is_absolute() {
        return Err(HomeError);
    }
    Ok(home.join("Library").join("Application Support"))
}

/// The raw `HOME` environment variable (not the passwd entry: `std::env::home_dir` falls back to
/// it when `HOME` is unset). `crate::classify_home` decides whether it is usable.
pub fn home_var() -> Option<OsString> {
    std::env::var_os("HOME")
}

/// Opens System Settings → Privacy & Security → Location Services (task 023) through
/// `NSWorkspace openURL:`; `false` when `AppKit` refuses.
pub fn open_location_settings() -> bool {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(
        "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices",
    )) else {
        return false;
    };
    NSWorkspace::sharedWorkspace().openURL(&url)
}

/// The Mac's time zone for the History table (task 027): the offset of `NSTimeZone`'s
/// `localTimeZone` at each record's start.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacLocalZone;

impl ocui_core::history::LocalZone for MacLocalZone {
    #[allow(
        clippy::cast_precision_loss,
        reason = "Unix seconds up to 2^53 are exact in an f64"
    )]
    fn offset_secs(&self, unix: u64) -> i32 {
        let date = objc2_foundation::NSDate::dateWithTimeIntervalSince1970(unix as f64);
        let offset = objc2_foundation::NSTimeZone::localTimeZone().secondsFromGMTForDate(&date);
        i32::try_from(offset).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T71: the offset is a whole number of quarter hours within ±14 h.
    #[test]
    fn local_zone_matches_offset() {
        use ocui_core::history::LocalZone as _;
        for t in [0, 1_700_000_000, 1_720_000_000] {
            let o = MacLocalZone.offset_secs(t);
            assert_eq!(o % 900, 0, "{o}");
            assert!(o.abs() <= 14 * 3600, "{o}");
        }
    }

    #[test]
    fn app_support_from_home() {
        assert_eq!(
            super::app_support_from_home(Some(OsStr::new("/Users/u"))),
            Ok(PathBuf::from("/Users/u/Library/Application Support"))
        );
        for bad in [None, Some(OsStr::new("")), Some(OsStr::new("rel/dir"))] {
            assert_eq!(super::app_support_from_home(bad), Err(HomeError), "{bad:?}");
        }
    }
}
