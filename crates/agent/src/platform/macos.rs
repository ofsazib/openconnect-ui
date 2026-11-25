//! macOS adapter.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use winit::error::EventLoopError;
use winit::event_loop::EventLoop;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

use crate::ui::tray::UserEvent;

/// The main-thread event loop, with the accessory activation policy (no Dock icon when run
/// outside the bundle; the bundle's `LSUIElement` does the same inside it).
pub fn event_loop() -> Result<EventLoop<UserEvent>, EventLoopError> {
    EventLoop::with_user_event()
        .with_activation_policy(ActivationPolicy::Accessory)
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

#[cfg(test)]
mod tests {
    use super::*;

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
