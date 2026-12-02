//! The Helper install model (task 029): whether the Helper is installed and current
//! ([`HelperHealth`]), the one install, update or removal that may run at a time
//! ([`HelperSetup`]), the [`HelperInstaller`] port the Agent's platform module implements, the
//! `osascript` argument builder ([`applescript`]) and the mapping of `osascript`'s exit
//! ([`osascript`]). No OS call: the caller runs the port on a worker and feeds the results back.
//!
//! Requests (closed table, [`HelperSetup::request`]; every other pair, and any request while an
//! op runs, returns `None`):
//!
//! | health | Install | Update | Remove | Uninstall |
//! | --- | --- | --- | --- | --- |
//! | `Missing` | yes | — | — | yes |
//! | `NotResponding` | yes | — | yes | yes |
//! | `Outdated` | — | yes | yes | yes |
//! | `Ok` | — | — | yes | yes |
//! | `Checking` | — | — | — | yes |
//!
//! `Uninstall` (task 029.01: Settings → General → `Uninstall OpenConnect UI…`) runs the same
//! `uninstall.sh` as `Remove`, then the app removes itself and quits.
//!
//! An op's end ([`HelperSetup::on_done`], only for the op that runs): `Done` → `[Check, Nudge]`
//! (`Uninstall`: `[FinishUninstall]`); `Cancelled` → nothing changes; `Failed(code)` → the
//! failure note, `[Check]`; `Refused(_)` → the failure note with code `-1`.

pub mod applescript;
pub mod osascript;

#[cfg(test)]
mod applescript_tests;
#[cfg(test)]
mod tests;

use std::fmt;

pub use applescript::{
    AdminArgv, AllowedUid, CheckedScript, INSTALL_PROMPT, MAX_SCRIPT_PATH, OSASCRIPT,
    REMOVE_PROMPT, ScriptArgs, admin_argv,
};
pub use osascript::{MAX_STDERR, map_outcome};

use crate::ipc::Version;

/// An operation on the installed Helper (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HelperOp {
    /// Install a missing (or not responding) Helper.
    Install,
    /// Replace an outdated Helper.
    Update,
    /// Remove the Helper.
    Remove,
    /// Remove the Helper, then the app (task 029.01).
    Uninstall,
}

impl HelperOp {
    /// The bundled script the op runs: `Install` and `Update` → [`ScriptKind::Install`],
    /// `Remove` and `Uninstall` → [`ScriptKind::Uninstall`].
    #[must_use]
    pub const fn script(self) -> ScriptKind {
        match self {
            Self::Install | Self::Update => ScriptKind::Install,
            Self::Remove | Self::Uninstall => ScriptKind::Uninstall,
        }
    }

    /// The text shown while the op runs.
    #[must_use]
    pub const fn running_text(self) -> &'static str {
        match self {
            Self::Install => "Installing…",
            Self::Update => "Updating…",
            Self::Remove => "Removing…",
            Self::Uninstall => "Uninstalling…",
        }
    }

    /// The op's name in logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Remove => "remove",
            Self::Uninstall => "uninstall",
        }
    }
}

/// A bundled script (closed list); each lives in the app's `Contents/Resources/helper/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptKind {
    /// `install.sh <uid>`.
    Install,
    /// `uninstall.sh`.
    Uninstall,
}

impl ScriptKind {
    /// The script's file name.
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Install => "install.sh",
            Self::Uninstall => "uninstall.sh",
        }
    }
}

/// How the Helper check (`Hello` + `Ping`) failed, as the core sees it (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckError {
    /// No Helper answered: the XPC connection was invalid before any reply.
    NotRunning,
    /// The Helper refused the `Hello` for its protocol version.
    UnsupportedVersion,
    /// Every other failure (timeout, closed connection, I/O error, a bad or other refused reply).
    Other,
}

/// The installed Helper as the last check saw it (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperHealth {
    /// No check has answered yet.
    Checking,
    /// No Helper is installed (no such Mach service).
    Missing,
    /// The Helper's version differs from the app's (`helper` is `None` when its protocol
    /// version differs, so its build version is unknown).
    Outdated {
        /// The Helper's version, when it answered `Ping`.
        helper: Option<Version>,
        /// The app's version.
        app: Version,
    },
    /// The Helper answered with the app's version.
    Ok(Version),
    /// The Helper is registered but did not answer the check.
    NotResponding,
}

/// The health one check result gives (exhaustive; [`CheckError::Other`] → `NotResponding`).
#[must_use]
pub fn check_health(result: Result<Version, CheckError>, app: Version) -> HelperHealth {
    match result {
        Ok(v) if v == app => HelperHealth::Ok(v),
        Ok(v) => HelperHealth::Outdated {
            helper: Some(v),
            app,
        },
        Err(CheckError::UnsupportedVersion) => HelperHealth::Outdated { helper: None, app },
        Err(CheckError::NotRunning) => HelperHealth::Missing,
        Err(CheckError::Other) => HelperHealth::NotResponding,
    }
}

/// A failed op's code: the script's exit status, `osascript`'s error number, or `-1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailCode(pub i32);

/// Why an op was refused before `osascript` ran (closed list). Carries no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// The Agent is not running from an `.app` bundle.
    #[error("not running from an app bundle")]
    NotBundled,
    /// The script's real path is not the bundled script inside the running app.
    #[error("script outside the app bundle")]
    OutsideBundle,
    /// The script path holds a control character.
    #[error("script path holds a control character")]
    ControlChar,
    /// The script path is not UTF-8.
    #[error("script path is not UTF-8")]
    NotUtf8,
    /// The script path is longer than [`MAX_SCRIPT_PATH`] bytes.
    #[error("script path too long")]
    TooLong,
    /// The script is not a regular file.
    #[error("script is not a regular file")]
    NotRegularFile,
    /// `/usr/bin/osascript` failed its pin check.
    #[error("osascript failed its pin check")]
    OsascriptUnpinned,
    /// The process's uid can't be a Helper's allowed uid (0 or 4294967295).
    #[error("bad uid")]
    BadUid,
    /// `osascript` could not be started.
    #[error("osascript could not be started")]
    Spawn,
}

impl Refusal {
    /// The refusal's name in logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NotBundled => "not_bundled",
            Self::OutsideBundle => "outside_bundle",
            Self::ControlChar => "control_char",
            Self::NotUtf8 => "not_utf8",
            Self::TooLong => "too_long",
            Self::NotRegularFile => "not_regular_file",
            Self::OsascriptUnpinned => "osascript_unpinned",
            Self::BadUid => "bad_uid",
            Self::Spawn => "spawn",
        }
    }
}

/// How an op ended (closed list). Holds no stderr text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The script exited 0.
    Done,
    /// The user cancelled the administrator prompt.
    Cancelled,
    /// The script or `osascript` failed with this code.
    Failed(FailCode),
    /// Refused before `osascript` ran.
    Refused(Refusal),
}

impl InstallOutcome {
    /// The outcome's name in logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Cancelled => "cancelled",
            Self::Failed(_) => "failed",
            Self::Refused(_) => "refused",
        }
    }
}

/// The Agent's install port (task 029). Every method blocks: the caller runs them on a worker.
pub trait HelperInstaller: Send + Sync {
    /// The bundled script of `kind`, checked to be inside the running app
    /// ([`CheckedScript::new`]).
    ///
    /// # Errors
    /// The [`Refusal`] of the first check that fails.
    fn locate(&self, kind: ScriptKind) -> Result<CheckedScript, Refusal>;
    /// The current process's uid, when it can be a Helper's allowed uid.
    fn uid(&self) -> Option<AllowedUid>;
    /// Runs `argv` and maps how it ended.
    fn run(&self, argv: &AdminArgv) -> InstallOutcome;
}

/// Runs `op` through `installer`: `locate` → `uid` → [`admin_argv`] → `run`. A refusal at any
/// step returns `Refused(_)` and `run` is not called.
pub fn run_op(installer: &dyn HelperInstaller, op: HelperOp) -> InstallOutcome {
    let script = match installer.locate(op.script()) {
        Ok(s) => s,
        Err(r) => return InstallOutcome::Refused(r),
    };
    let script_args = match op.script() {
        ScriptKind::Install => match installer.uid() {
            Some(uid) => ScriptArgs::Install(uid),
            None => return InstallOutcome::Refused(Refusal::BadUid),
        },
        ScriptKind::Uninstall => ScriptArgs::Uninstall,
    };
    match admin_argv(&script, script_args) {
        Ok(argv) => installer.run(&argv),
        Err(r) => InstallOutcome::Refused(r),
    }
}

/// What the caller does after a model step (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupEffect {
    /// Run this op on a worker.
    Run(HelperOp),
    /// Check the Helper again.
    Check,
    /// End the subscription's backoff wait early.
    Nudge,
    /// The uninstall script succeeded: remove the app's data when asked, move it to the Trash
    /// and quit (task 029.01).
    FinishUninstall,
}

/// The Settings window's Helper row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperRowView {
    /// The status text.
    pub status: String,
    /// The install button: its op and label (`Install…` / `Update…`).
    pub install: Option<(HelperOp, &'static str)>,
    /// `Remove…` is shown.
    pub remove: bool,
    /// The buttons are enabled (no op runs).
    pub enabled: bool,
    /// The failure note.
    pub note: Option<String>,
    /// `Uninstall OpenConnect UI…` is enabled (no op runs; task 029.01).
    pub uninstall_enabled: bool,
}

/// The install model: the health, the op that runs and the last failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelperSetup {
    health: HelperHealth,
    running: Option<HelperOp>,
    failure: Option<(HelperOp, FailCode)>,
}

impl Default for HelperSetup {
    fn default() -> Self {
        Self::new()
    }
}

impl HelperSetup {
    /// A model with no check answered and nothing running.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            health: HelperHealth::Checking,
            running: None,
            failure: None,
        }
    }

    /// The health.
    #[must_use]
    pub const fn health(&self) -> HelperHealth {
        self.health
    }

    /// The op that runs.
    #[must_use]
    pub const fn running(&self) -> Option<HelperOp> {
        self.running
    }

    /// `true` while health is `Missing` or `Outdated`, or an op runs: a user Connect is refused.
    #[must_use]
    pub const fn blocks_connect(&self) -> bool {
        self.running.is_some()
            || matches!(
                self.health,
                HelperHealth::Missing | HelperHealth::Outdated { .. }
            )
    }

    /// A check answered. `Ok` clears the failure note; the op that runs is kept.
    pub const fn on_check(&mut self, health: HelperHealth) {
        self.health = health;
        if matches!(health, HelperHealth::Ok(_)) {
            self.failure = None;
        }
    }

    /// The op the tray's `helper_action` item starts for the current health.
    #[must_use]
    pub const fn tray_op(&self) -> Option<HelperOp> {
        match self.health {
            HelperHealth::Missing => Some(HelperOp::Install),
            HelperHealth::Outdated { .. } => Some(HelperOp::Update),
            HelperHealth::Checking | HelperHealth::Ok(_) | HelperHealth::NotResponding => None,
        }
    }

    /// `true` when the request table (module docs) allows `op` now.
    #[must_use]
    pub const fn allows(&self, op: HelperOp) -> bool {
        if self.running.is_some() {
            return false;
        }
        matches!(
            (self.health, op),
            (
                HelperHealth::Missing | HelperHealth::NotResponding,
                HelperOp::Install
            ) | (HelperHealth::Outdated { .. }, HelperOp::Update)
                | (
                    HelperHealth::NotResponding
                        | HelperHealth::Outdated { .. }
                        | HelperHealth::Ok(_),
                    HelperOp::Remove
                )
                | (_, HelperOp::Uninstall)
        )
    }

    /// A request for `op`: `Some(Run(op))` when the table allows it (the op then runs and the
    /// failure note is cleared); `None` otherwise.
    pub const fn request(&mut self, op: HelperOp) -> Option<SetupEffect> {
        if !self.allows(op) {
            return None;
        }
        self.running = Some(op);
        self.failure = None;
        Some(SetupEffect::Run(op))
    }

    /// `op` ended with `outcome` (module docs); an op other than the running one is ignored.
    pub fn on_done(&mut self, op: HelperOp, outcome: InstallOutcome) -> Vec<SetupEffect> {
        if self.running != Some(op) {
            return Vec::new();
        }
        self.running = None;
        match outcome {
            InstallOutcome::Done if op == HelperOp::Uninstall => {
                self.failure = None;
                vec![SetupEffect::FinishUninstall]
            }
            InstallOutcome::Done => {
                self.failure = None;
                vec![SetupEffect::Check, SetupEffect::Nudge]
            }
            InstallOutcome::Cancelled => Vec::new(),
            InstallOutcome::Failed(code) => {
                self.failure = Some((op, code));
                vec![SetupEffect::Check]
            }
            InstallOutcome::Refused(_) => {
                self.failure = Some((op, FailCode(-1)));
                Vec::new()
            }
        }
    }

    /// The failure note: `Helper install failed (exit <n>)` (Install, Update),
    /// `Helper removal failed (exit <n>)` (Remove) or `Uninstall failed (exit <n>)` (Uninstall).
    #[must_use]
    pub fn failure_text(&self) -> Option<String> {
        self.failure.map(|(op, FailCode(n))| match op {
            HelperOp::Install | HelperOp::Update => format!("Helper install failed (exit {n})"),
            HelperOp::Remove => format!("Helper removal failed (exit {n})"),
            HelperOp::Uninstall => format!("Uninstall failed (exit {n})"),
        })
    }

    /// The tray's `helper_action` label and whether it is enabled: the running op's text
    /// (disabled) while one runs, else `Install Helper…` (`Missing`) or `Update Helper…`
    /// (`Outdated`), else none.
    #[must_use]
    pub const fn tray_action(&self) -> Option<(&'static str, bool)> {
        if let Some(op) = self.running {
            return Some((op.running_text(), false));
        }
        match self.tray_op() {
            Some(HelperOp::Install) => Some(("Install Helper…", true)),
            Some(HelperOp::Update) => Some(("Update Helper…", true)),
            Some(HelperOp::Remove | HelperOp::Uninstall) | None => None,
        }
    }

    /// The Settings row (module docs of `settings_view`, task 029).
    #[must_use]
    pub fn row(&self) -> HelperRowView {
        let status = match (self.running, self.health) {
            (Some(op), _) => op.running_text().to_owned(),
            (None, h) => health_text(h),
        };
        let install = match self.health {
            HelperHealth::Missing | HelperHealth::NotResponding => {
                Some((HelperOp::Install, "Install…"))
            }
            HelperHealth::Outdated { .. } => Some((HelperOp::Update, "Update…")),
            HelperHealth::Checking | HelperHealth::Ok(_) => None,
        };
        let remove = matches!(
            self.health,
            HelperHealth::Ok(_) | HelperHealth::Outdated { .. } | HelperHealth::NotResponding
        );
        HelperRowView {
            status,
            install,
            remove,
            enabled: self.running.is_none(),
            note: self.failure_text(),
            uninstall_enabled: self.running.is_none(),
        }
    }
}

/// The Settings status text of a health.
#[must_use]
pub fn health_text(h: HelperHealth) -> String {
    match h {
        HelperHealth::Checking => "Checking…".to_owned(),
        HelperHealth::Missing => "Not installed".to_owned(),
        HelperHealth::Outdated {
            helper: Some(v),
            app,
        } => format!("Outdated ({v}, app {app})"),
        HelperHealth::Outdated { helper: None, app } => format!("Outdated (unknown, app {app})"),
        HelperHealth::Ok(v) => format!("Installed, version {v}"),
        HelperHealth::NotResponding => "Not responding".to_owned(),
    }
}

impl fmt::Display for HelperOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind())
    }
}
