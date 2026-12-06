//! Opens the app settings (task 022): `settings.toml` in the Profile store's directory
//! (`~/Library/Application Support/<bundle id>/`, prepared by [`profiles::open_store`]'s rule:
//! mode 0700, a symlink or non-directory refused). The first read is synchronous file I/O at
//! start-up, before the event loop (001's rule for `profiles.toml`); later reads and writes run
//! on the `settings-worker` thread.
//!
//! [`profiles::open_store`]: crate::profiles::open_store

use std::io;

use ocui_core::settings::SettingsStore;
use ocui_core::settings_model::AppSnapshot;

use crate::platform;
use crate::profiles::{OpenError, ensure_private_dir, profile_dir};
use crate::runtime::settings_worker::{SettingsRepo, SettingsStoreRepo, UnavailableSettingsRepo};

/// Logs the outcome: `app_settings_loaded` with the Default Profile id, `connect_on_launch`,
/// `trusted_count`, `disconnect_on_trusted`, `hotkey_set` and `show_in_dock` (never a Wi-Fi
/// name), or
/// `app_settings_load_failed` / `app_settings_open_failed` with the error's text (no value, no
/// path).
pub fn log_outcome(result: &Result<SettingsStore, OpenError>) {
    match result {
        Ok(store) => match store.load_error() {
            None => tracing::info!(
                event = "app_settings_loaded",
                default_profile = store.get().default_profile().map(|id| id.to_string()),
                connect_on_launch = store.get().connect_on_launch(),
                trusted_count = store.get().trusted().len(),
                disconnect_on_trusted = store.get().disconnect_on_trusted(),
                hotkey_set = store.get().hotkey().is_some(),
                show_in_dock = store.get().show_in_dock()
            ),
            Some(e) => tracing::error!(event = "app_settings_load_failed", error = %e),
        },
        Err(e) => tracing::error!(event = "app_settings_open_failed", error = %e),
    }
}

/// Start-up: resolves the directory from `HOME`, prepares it, opens `settings.toml` and logs
/// the outcome.
///
/// # Errors
///
/// [`OpenError`] when `HOME` is unusable or the directory cannot be prepared.
pub fn open_at_startup() -> Result<SettingsStore, OpenError> {
    let result = platform::app_support_dir()
        .map_err(OpenError::from)
        .and_then(|base| {
            let dir = profile_dir(&base);
            ensure_private_dir(&dir).map_err(|e| OpenError::Dir(e.kind()))?;
            Ok(SettingsStore::open(&dir))
        });
    log_outcome(&result);
    result
}

/// What the controller starts with: the settings and why the file is read-only, if it is.
#[must_use]
pub fn start_snapshot(result: &Result<SettingsStore, OpenError>) -> AppSnapshot {
    match result {
        Ok(store) => AppSnapshot::of(store.get(), store.load_error().cloned()),
        Err(e) => AppSnapshot::of(
            ocui_core::settings::AppSettings::default(),
            Some(ocui_core::settings::SettingsLoadError::Io(open_kind(*e))),
        ),
    }
}

const fn open_kind(e: OpenError) -> io::ErrorKind {
    match e {
        OpenError::Dir(kind) => kind,
        OpenError::Home(_) => io::ErrorKind::NotFound,
    }
}

/// The worker's settings repo from the start-up result.
#[must_use]
pub fn repo_of(result: Result<SettingsStore, OpenError>) -> Box<dyn SettingsRepo> {
    match result {
        Ok(store) => Box::new(SettingsStoreRepo(store)),
        Err(e) => Box::new(UnavailableSettingsRepo(open_kind(e))),
    }
}
