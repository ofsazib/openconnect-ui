//! Test-only helpers shared by the workspace crates (a dev-dependency of each, never a normal one).
//!
//! [`capture_logs`] records the `tracing` events of a test so it can assert that a planted secret
//! or personal value never appears. [`fake`] sets up the `fake-openconnect` binary the Helper's
//! Tunnel tests run, [`fake_pf`] the kill switch's fake pfctl and sysctl, and [`budget`] the
//! kill-switch tests' time bounds and their fake-script writer (task 032), and [`launchd`] the
//! XPC tests' launchd jobs and [`xpc_probe_bin`] their test client (task 030.01), and
//! [`helper_imports`] the Helper binary's closed import, library, segment and section lists and
//! its kernel-entry instruction check (G5, task 030.02).

#![forbid(unsafe_code)]

pub mod budget;
pub mod fake;
pub mod fake_pf;
pub mod helper_imports;
pub mod launchd;

/// The built `xpc-probe` in the cargo profile directory that holds the running test binary (the
/// nearest ancestor of `current_exe()` with that file).
///
/// # Panics
/// When none is found (run the tests with `--workspace`).
#[must_use]
pub fn xpc_probe_bin() -> std::path::PathBuf {
    // Finds the cargo profile dir of the running test binary (test-only), not a security decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().unwrap_or_default();
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join("xpc-probe"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            #[allow(
                clippy::panic,
                reason = "test support: a missing binary fails the test"
            )]
            {
                panic!("xpc-probe not built: run the tests with --workspace")
            }
        })
}

/// Plants a stale Unix socket file at `path` (task 030.02): binds a std `UnixListener` in a fresh
/// temp dir under `/tmp` (`path` may be too long for `sun_path`), drops it, then renames the file
/// to `path`. Nothing listens on it: a connect gets `ConnectionRefused`. The Helper's crate refuses
/// Unix-socket binding APIs (`crates/helper/clippy.toml`), so its tests plant socket files here.
///
/// # Panics
/// When the temp dir, the bind or the rename fails (a failed test setup).
pub fn plant_socket_file(path: &std::path::Path) {
    #[allow(
        clippy::panic,
        reason = "test support: a failed setup is a failed test"
    )]
    fn fail(what: &str, e: &std::io::Error) -> ! {
        panic!("plant_socket_file: {what}: {e}")
    }
    let short = tempfile::tempdir_in("/tmp").unwrap_or_else(|e| fail("temp dir", &e));
    let bound = short.path().join("s");
    drop(std::os::unix::net::UnixListener::bind(&bound).unwrap_or_else(|e| fail("bind", &e)));
    std::fs::rename(&bound, path).unwrap_or_else(|e| fail("rename", &e));
}

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use tracing::subscriber::DefaultGuard;
use tracing_subscriber::fmt::MakeWriter;

/// The events captured by [`capture_logs`], formatted as the production log lines are
/// (`tracing_subscriber::fmt` default format, no ANSI colours).
pub struct Captured {
    _guard: DefaultGuard,
    buf: SharedBuf,
}

impl Captured {
    /// Everything captured so far, as text.
    #[must_use]
    pub fn text(&self) -> String {
        self.buf.text()
    }
}

/// Starts capturing every `tracing` event at every level (trace to error), until the returned
/// [`Captured`] is dropped.
///
/// Known limit: `capture_logs()` records only events emitted on the calling thread while its
/// guard lives; a test asserting absence must also assert a positive control line from the same
/// code path is present.
#[must_use]
pub fn capture_logs() -> Captured {
    let buf = SharedBuf::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buf.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    Captured { _guard: guard, buf }
}

/// A byte buffer shared between the subscriber's writers and [`Captured`].
#[derive(Clone, Default)]
pub struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl SharedBuf {
    /// The bytes written so far, as text (invalid UTF-8 replaced).
    #[must_use]
    pub fn text(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl io::Write for SharedBuf {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuf {
    type Writer = SharedBuf;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// `openconnect --version` outputs and the minor version the v9 rule accepts (`None` = refused),
/// shared by `ocui_core::openconnect::version` and the install-script test so the Rust rule and
/// the script's regex run the same rows.
pub const OPENCONNECT_VERSION_SHAPES: &[(&[u8], Option<u16>)] = &[
    (b"OpenConnect version v9.21", Some(21)),
    (b"OpenConnect version v9.21\n", Some(21)),
    (b"OpenConnect version v9.12-3-gabc", Some(12)),
    (b"OpenConnect version v9.0", Some(0)),
    (b"OpenConnect version v9.9999", Some(9999)),
    (b"OpenConnect version v9.21\r", Some(21)),
    (
        b"OpenConnect version v9.21\nUsing GnuTLS 3.8.14. Features present: PKCS#11\n",
        Some(21),
    ),
    (b"OpenConnect version v8.20", None),
    (b"OpenConnect version v10.0", None),
    (b"OpenConnect version v9.", None),
    (b"OpenConnect version v9", None),
    (b"OpenConnect version v90.1", None),
    (b"OpenConnect version v9.12345", None),
    (b"OpenConnect version v9 21", None),
    (b"", None),
    (b"\n", None),
    (b"openconnect version v9.21", None),
    (b"OpenConnect-Version v9.21", None),
    (b" OpenConnect version v9.21", None),
    (b"garbage\nOpenConnect version v9.21", None),
    (b"\xff OpenConnect version v9.21", None),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_every_level() {
        let logs = capture_logs();
        tracing::trace!(n = 1, "lvl-trace");
        tracing::debug!(n = 2, "lvl-debug");
        tracing::info!(n = 3, "lvl-info");
        tracing::warn!(n = 4, "lvl-warn");
        tracing::error!(n = 5, "lvl-error");
        let text = logs.text();
        assert_eq!(text.lines().count(), 5, "{text}");
        for (level, msg) in [
            ("TRACE", "lvl-trace"),
            ("DEBUG", "lvl-debug"),
            ("INFO", "lvl-info"),
            ("WARN", "lvl-warn"),
            ("ERROR", "lvl-error"),
        ] {
            assert!(
                text.lines().any(|l| l.contains(level) && l.contains(msg)),
                "{level} {msg}: {text}"
            );
        }
    }

    #[test]
    fn events_from_another_thread_are_not_captured() {
        let logs = capture_logs();
        std::thread::spawn(|| tracing::info!("from-other-thread"))
            .join()
            .unwrap();
        tracing::info!("from-this-thread");
        let text = logs.text();
        assert!(text.contains("from-this-thread"), "{text}");
        assert!(!text.contains("from-other-thread"), "{text}");
    }
}
