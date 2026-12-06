//! The login-item adapter (task 021): `SMAppService.mainApp` through `objc2-service-management`.
//!
//! One of the four modules of the workspace that allow `unsafe` (ADR 0006; the others are
//! `power`, ADR 0007, `ifstats`, ADR 0009, and `wifi`, ADR 0010): its five `ServiceManagement`
//! methods each make one call that the binding declares `unsafe fn`; `location` (task 021.01) is
//! safe code. Each method panics on the main thread in debug builds (`login item on the main
//! thread`) before any OS call: they are XPC calls or file-system reads and may block.

use std::path::PathBuf;

use objc2_service_management::SMAppService;
use ocui_core::login_item::{AppLocation, LoginItem, LoginItemError};

/// The app's own login item (`SMAppService.mainApp`).
#[derive(Debug, Default, Clone, Copy)]
pub struct MacLoginItem;

fn off_main() {
    super::macos::debug_assert_off_main("login item");
}

#[allow(
    unsafe_code,
    reason = "SMAppService has no safe binding in objc2-service-management 0.3.2 (ADR 0006)"
)]
fn main_app() -> objc2::rc::Retained<SMAppService> {
    // SAFETY: a class method with no argument that returns a retained, non-null shared
    // instance for the running app (macOS 13+, the app's minimum).
    // Reviewed per ADR 0006; the SAFETY comment above holds.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { SMAppService::mainAppService() }
}

impl LoginItem for MacLoginItem {
    #[allow(
        unsafe_code,
        reason = "SMAppService has no safe binding in objc2-service-management 0.3.2 (ADR 0006)"
    )]
    fn status(&self) -> isize {
        off_main();
        let service = main_app();
        // SAFETY: a getter with no argument on a valid `SMAppService` held by `service`.
        // Reviewed per ADR 0006; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { service.status() }.0
    }

    #[allow(
        unsafe_code,
        reason = "SMAppService has no safe binding in objc2-service-management 0.3.2 (ADR 0006)"
    )]
    fn register(&self) -> Result<(), LoginItemError> {
        off_main();
        let service = main_app();
        // SAFETY: no argument besides the error out-pointer the binding manages; `service` is a
        // valid `SMAppService`.
        // Reviewed per ADR 0006; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { service.registerAndReturnError() }.map_err(|e| LoginItemError::from_code(e.code()))
    }

    #[allow(
        unsafe_code,
        reason = "SMAppService has no safe binding in objc2-service-management 0.3.2 (ADR 0006)"
    )]
    fn unregister(&self) -> Result<(), LoginItemError> {
        off_main();
        let service = main_app();
        // SAFETY: as `register`: only the binding-managed error out-pointer; `service` is valid.
        // Reviewed per ADR 0006; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { service.unregisterAndReturnError() }
            .map_err(|e| LoginItemError::from_code(e.code()))
    }

    #[allow(
        unsafe_code,
        reason = "SMAppService has no safe binding in objc2-service-management 0.3.2 (ADR 0006)"
    )]
    fn open_login_items(&self) {
        off_main();
        // SAFETY: a class method with no argument and no result.
        // Reviewed per ADR 0006; the SAFETY comment above holds.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }

    /// [`AppLocation::classify`] over the canonical path of the running executable and `$HOME`;
    /// `Elsewhere` (register refused) when the executable's path can't be read or canonicalized.
    fn location(&self) -> AppLocation {
        off_main();
        // Not a trust decision (task 021.01): the path only picks the row's note and whether the
        // row offers `register`; a forged path can at most offer a register macOS checks itself.
        // nosemgrep: rust.lang.security.current-exe.current-exe
        let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) else {
            return AppLocation::Elsewhere;
        };
        let home = super::macos::home_var().map(PathBuf::from);
        AppLocation::classify(&exe, home.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 021.01: the test binary under `target/` is not an `.app` bundle.
    #[test]
    fn mac_location_of_test_binary() {
        assert_eq!(MacLoginItem.location(), AppLocation::NotBundled);
    }

    /// T29: off the main thread the real status is one of the four known raw values. Read only:
    /// no test registers or unregisters (that would change the developer's login items).
    #[test]
    fn mac_status_is_a_known_raw_value() {
        let raw = MacLoginItem.status();
        assert!(
            ocui_core::login_item::LoginItemStatus::from_raw(raw).is_ok(),
            "{raw}"
        );
    }
}
