//! The OpenConnect UI Agent: the menu-bar app (event loop on the main thread; the menu-bar
//! popover shows the Connection state, connects and disconnects per Profile, opens the logs and
//! quits, rendered
//! from `ocui_core::ui_model`, and opens the Settings window and the password prompt: egui on
//! the same loop, tasks 011 and 012) and
//! its Helper client and Reconnect policy driver (on the tokio runtime, off the main thread), the
//! opening of its Profile store and app settings file, its Keychain adapter ([`KeychainStore`]),
//! and its login-item adapter ([`MacLoginItem`], which allows unsafe — ADR 0006), and its
//! sleep/wake and network monitors ([`MacPowerMonitor`], which allows unsafe — ADR 0007;
//! [`MacNetworkMonitor`]; task 014), and its notification adapter ([`MacNotifier`], task 015),
//! and its SSO sign-in launcher ([`PinnedLauncher`], task 020), and its interface counter reader
//! ([`MacInterfaceTable`], which allows unsafe — ADR 0009) and time-zone adapter
//! ([`MacLocalZone`]; task 027), and its Wi-Fi and Location adapters ([`MacWifiInfo`],
//! [`MacWifiMonitor`], [`MacLocationAccess`], which allow unsafe — ADR 0010; task 023), and its
//! global hotkey adapter ([`MacHotkeys`], task 024, ADR 0011) with its key tables ([`keys`]), and
//! its XPC client of the Helper's Mach service (`platform::xpc`, which allows unsafe — ADR 0012;
//! task 030.01), reached only through [`runtime::link::HelperEndpoint`], and its single-instance
//! start ([`instance`], task 037) with the reopen Apple event handler (`platform::reopen`, which
//! allows unsafe — ADR 0016), and the in-app uninstall's post-quit steps ([`uninstall`], task
//! 029.01), and its Dock presence: the activation policy adapter, the Dock menu, the last-window
//! answer and the quit Apple event handler (`platform::dock`, which allows unsafe — ADR 0018;
//! task 046).
//!
//! The crate's lint level for `unsafe_code` is `deny` (its own lint table); every module below
//! forbids it except `platform`, which forbids it in every submodule except `login_item`,
//! `power`, `ifstats` (ADR 0009), `wifi` (ADR 0010), `reopen` (ADR 0016), `dock` (ADR 0018) and
//! `xpc` (ADR 0012).

#[forbid(unsafe_code)]
pub mod app_settings;
#[forbid(unsafe_code)]
pub mod cli;
#[forbid(unsafe_code)]
pub mod instance;
#[forbid(unsafe_code)]
pub mod keys;
#[cfg(feature = "perf-selftest")]
#[forbid(unsafe_code)]
pub mod perf_selftest;
mod platform;
#[forbid(unsafe_code)]
pub mod profiles;
#[forbid(unsafe_code)]
pub mod runtime;
#[forbid(unsafe_code)]
pub mod ui;
#[forbid(unsafe_code)]
pub mod uninstall;

pub use platform::{
    InstanceLock, KeychainOpenError, KeychainStore, MacAlert, MacHelperInstaller, MacHotkeys,
    MacInterfaceTable, MacLocalZone, MacLocationAccess, MacLoginItem, MacNetworkMonitor,
    MacNotifier, MacPowerMonitor, MacWifiInfo, MacWifiMonitor, NotRespondingAlert, PinnedLauncher,
};

use std::ffi::OsString;
use std::path::PathBuf;

use ocui_core::logging::{DirProblem, FileSpec, LogLevel, Sink};

/// The `HOME` environment variable as the process got it.
#[must_use]
pub fn home_var() -> Option<OsString> {
    platform::home_var()
}

/// The home directory from `HOME`, by this closed list: unset → `None`; empty → `None`; a
/// relative path → `None`; an absolute path → `Some`.
#[must_use]
pub fn classify_home(raw: Option<OsString>) -> Option<PathBuf> {
    let path = PathBuf::from(raw?);
    path.is_absolute().then_some(path)
}

/// The Agent's log sink: its rolling files under `home`, or stderr with a `NoHome` warning when
/// there is no usable home.
#[must_use]
pub fn log_sink(home: Option<PathBuf>) -> Sink {
    match home {
        Some(home) => Sink::File(FileSpec::agent(&home)),
        None => Sink::Unusable(DirProblem::NoHome),
    }
}

/// The start-up lines: `started` (info) and the level in use (debug). They carry no path.
pub fn log_startup(level: LogLevel) {
    tracing::info!(
        event = "started",
        binary = "agent",
        version = env!("CARGO_PKG_VERSION")
    );
    tracing::debug!(event = "log_level", level = %level);
}

#[cfg(test)]
#[forbid(unsafe_code)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn classify_home_kinds() {
        assert_eq!(classify_home(None), None);
        for relative in ["", "rel/dir", "./x", "x", "~"] {
            assert_eq!(classify_home(Some(relative.into())), None, "{relative:?}");
        }
        assert_eq!(
            classify_home(Some("/Users/x".into())),
            Some(PathBuf::from("/Users/x"))
        );
    }

    #[test]
    fn log_sink_without_home_is_unusable() {
        assert_eq!(log_sink(None), Sink::Unusable(DirProblem::NoHome));
        assert_eq!(
            log_sink(Some(PathBuf::from("/Users/x"))),
            Sink::File(FileSpec::agent(Path::new("/Users/x")))
        );
    }

    #[test]
    fn startup_lines_carry_no_path() {
        let logs = ocui_test_support::capture_logs();
        log_startup(LogLevel::Debug);
        let text = logs.text();
        assert!(
            text.contains("event=\"started\"") && text.contains("binary=\"agent\""),
            "{text}"
        );
        assert!(text.contains("event=\"log_level\" level=debug"), "{text}");
        assert!(!text.contains('/'), "{text}");
    }
}
