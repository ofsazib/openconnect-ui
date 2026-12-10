//! Task 051 contract tests C3–C5 (AC3): the macOS adapters `platform::adapters()` and the
//! `TrayUi` items hand out, through their ports, give the same results as before the move.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::sync::Arc;

use ocui_core::helper_setup::{AllowedUid, Refusal, ScriptKind};

use crate::runtime::UiMsg;
use crate::runtime::UiSink;
use crate::runtime::system::SystemSink;

struct Drop0;

impl UiSink for Drop0 {
    fn send(&self, _msg: UiMsg) -> bool {
        true
    }
}

/// C3 `HelperInstall`: the production installer, from this test binary (not inside an `.app`),
/// refuses `locate` with `NotBundled` and reports the current uid, as `MacHelperInstaller` did.
#[test]
fn helper_install_adapter_outside_a_bundle() {
    let a = super::adapters();
    assert_eq!(
        a.installer.locate(ScriptKind::Install).unwrap_err(),
        Refusal::NotBundled
    );
    assert_eq!(
        a.installer.locate(ScriptKind::Uninstall).unwrap_err(),
        Refusal::NotBundled
    );
    assert_eq!(
        a.installer.uid(),
        AllowedUid::new(nix::unistd::getuid().as_raw())
    );
    assert!(!a.translocated);
}

/// C4 `PowerEvents`: the monitors are the power, network and Wi-Fi adapters in that order, and the
/// power observer starts (its event mapping: `power.rs`'s
/// `observer_forwards_will_sleep_and_did_wake`, unchanged).
#[test]
fn power_events_wiring_and_start() {
    let a = super::adapters();
    let names: Vec<&str> = a.monitors.iter().map(|m| m.name()).collect();
    assert_eq!(names, ["power", "network", "wifi"]);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let guard = a.monitors[0].start(SystemSink::new(tx));
    assert!(guard.is_ok());
}

/// C5 `TrayUi`: off the main thread (a test thread) the main-thread items give nothing, as before
/// (the main-thread path: `tests/tray_quit.rs` and the `--self-test-popover` test, unchanged).
#[test]
fn tray_ui_off_main_thread() {
    std::thread::spawn(|| {
        assert!(super::main_desktop().is_none());
        assert!(super::main_hotkeys().is_none());
        let sink = || -> Arc<dyn UiSink> { Arc::new(Drop0) };
        assert!(super::install_app_handlers(&sink).is_none());
    })
    .join()
    .unwrap();
}
