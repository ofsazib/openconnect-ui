//! The in-app uninstall's post-quit steps (task 029.01, D6): run by `main` after the event loop
//! has ended and [`crate::ui::controller::Controller::shutdown`] has ended the writers of the data
//! folder and the Keychain (the Settings, login-item and history workers, the cookie keeper, the
//! control socket). The logger still runs: its lines go to the already open day file (a day
//! rollover during the steps could recreate the Logs folder; task 029.01 Known limit 10).
//!
//! [`finish_after_quit`] runs [`ocui_core::uninstall::finish`] on one named thread
//! (`ocui-uninstall`, joined: the Keychain calls must not run on the main thread) with the
//! platform's uninstall adapters (macOS: the login keychain store, `MacAppRemover::production`
//! and `MacLoginItem`; task 051: `platform::uninstall_adapters`, called on that thread), and logs
//! `uninstall_finished` with each step's end (`done`, `skipped`, `failed:<kind>`; no path, no
//! Keychain value).

use ocui_core::credentials::CredentialStore;
use ocui_core::uninstall::{FinishReport, Step, StepEnd, UninstallPlan, finish};

/// Logs `uninstall_finished` with each step's end.
pub fn log_report(report: &FinishReport) {
    let end = |s| report.end(s).map_or_else(String::new, StepEnd::text);
    tracing::info!(
        event = "uninstall_finished",
        keychain = %end(Step::Keychain),
        app_support = %end(Step::AppSupport),
        logs = %end(Step::Logs),
        login_item = %end(Step::LoginItem),
        trash = %end(Step::Trash),
    );
}

/// Runs `plan`'s steps (module docs) and returns their report; `None` when the thread could
/// not start or panicked (logged `uninstall_thread_failed`).
#[must_use]
pub fn finish_after_quit(plan: UninstallPlan) -> Option<FinishReport> {
    let spawned = std::thread::Builder::new()
        .name("ocui-uninstall".to_owned())
        .spawn(move || {
            let a = crate::platform::uninstall_adapters();
            let report = finish(
                plan,
                a.store.as_deref().map(|s| s as &dyn CredentialStore),
                a.remover.as_ref(),
                a.login_item.as_ref(),
            );
            log_report(&report);
            report
        });
    if let Ok(Ok(report)) = spawned.map(std::thread::JoinHandle::join) {
        Some(report)
    } else {
        tracing::error!(event = "uninstall_thread_failed");
        None
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ocui_core::credentials::{MemoryCredentialStore, Password};
    use ocui_core::login_item::{LoginItem, LoginItemError};
    use ocui_core::profile::{ProfileId, Username};
    use ocui_core::redact::SecretString;
    use ocui_core::uninstall::{AppRemover, RemoveError, TrashError, UserDir};

    use super::*;

    struct Remover(PathBuf);

    impl AppRemover for Remover {
        fn remove_user_dir(&self, _: UserDir) -> Result<(), RemoveError> {
            Err(RemoveError::Io)
        }
        fn trash_app(&self) -> Result<(), TrashError> {
            let _ = &self.0;
            Err(TrashError::Os(-1))
        }
    }

    struct Login;

    impl LoginItem for Login {
        fn status(&self) -> isize {
            1
        }
        fn register(&self) -> Result<(), LoginItemError> {
            Ok(())
        }
        fn unregister(&self) -> Result<(), LoginItemError> {
            Err(LoginItemError::Other(5))
        }
        fn open_login_items(&self) {}
        fn location(&self) -> ocui_core::login_item::AppLocation {
            ocui_core::login_item::AppLocation::Applications
        }
    }

    /// UF `finish_logs_no_secret_or_path` (§13.10): the `uninstall_finished` line carries each
    /// step's end and no password, Keychain value or path.
    #[test]
    fn finish_logs_no_secret_or_path() {
        let logs = ocui_test_support::capture_logs();
        let store = MemoryCredentialStore::new();
        store
            .set(
                ProfileId::new_v4(),
                &Username::try_from("PLANTED-user-029-01").unwrap(),
                &Password::parse(SecretString::from("PLANTED-pw-029-01".to_owned())).unwrap(),
            )
            .unwrap();
        let report = finish(
            UninstallPlan { remove_data: true },
            Some(&store),
            &Remover(PathBuf::from("/Users/PLANTED-home/Library")),
            &Login,
        );
        log_report(&report);
        let text = logs.text();
        assert!(text.contains("event=\"uninstall_finished\""), "{text}");
        assert!(text.contains("keychain=done"), "{text}");
        assert!(text.contains("app_support=failed:io"), "{text}");
        assert!(text.contains("login_item=failed:other"), "{text}");
        assert!(text.contains("trash=failed:os"), "{text}");
        assert!(!text.contains("PLANTED"), "{text}");
        assert!(!text.contains('/'), "{text}");
    }
}
