//! The in-app uninstall (task 029.01): the confirmation window's model ([`ConfirmModel`]), its
//! texts ([`text`]) and the steps that run after the app's event loop has ended ([`finish`]).
//!
//! The uninstall script runs first (the Helper install model's `HelperOp::Uninstall`); only
//! after it succeeded does the app quit and [`finish`] run. What [`finish`] may delete is a
//! closed list, reached only through ports that take no path: the store's own items
//! ([`CredentialStore::delete_all_items`]), the two folders of [`UserDir`]
//! ([`AppRemover::remove_user_dir`]), the app's login item ([`LoginItem::unregister`]) and the
//! running app bundle, moved to the Trash ([`AppRemover::trash_app`]).

use crate::credentials::{CredentialError, CredentialStore};
use crate::login_item::{LoginItem, LoginItemError, LoginItemStatus};

#[cfg(test)]
mod tests;

/// The confirmation window's texts.
pub mod text {
    /// The window title.
    pub const TITLE: &str = "Uninstall OpenConnect UI";
    /// The heading of the removed list.
    pub const REMOVES: &str = "This removes:";
    /// What is removed (closed list, in order).
    pub const REMOVED: [&str; 3] = [
        "The Helper and its files",
        "The kill-switch rules",
        "The app itself (moved to the Trash)",
    ];
    /// The disconnect line.
    pub const DISCONNECT: &str = "The VPN disconnects first.";
    /// The `ocui` link line.
    pub const OCUI_LINK: &str =
        "If you made an ocui link (e.g. ~/.local/bin/ocui), remove it yourself.";
    /// The line shown when the app runs from a translocated copy.
    pub const TRANSLOCATED: &str =
        "This copy runs from a temporary location: move OpenConnect UI to the Trash yourself.";
    /// The checkbox label.
    pub const REMOVE_DATA: &str = "Also remove my settings, logs and saved passwords";
    /// The destructive button.
    pub const UNINSTALL: &str = "Uninstall";
    /// The default button.
    pub const CANCEL: &str = "Cancel";
    /// The Settings → General button.
    pub const ACTION: &str = "Uninstall OpenConnect UI…";
}

/// What the confirmed uninstall does after the script succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UninstallPlan {
    /// Delete the Keychain items and the two folders too.
    pub remove_data: bool,
}

/// A confirmation window message (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmMsg {
    /// The checkbox was toggled.
    ToggleRemoveData,
    /// `Uninstall`.
    Confirm,
    /// `Cancel` (also Escape, Return and the window's close button).
    Cancel,
}

/// What the caller does after a confirmation message (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmEffect {
    /// Close the window; nothing else.
    Close,
    /// Close the window and start the uninstall with this plan.
    Run(UninstallPlan),
}

/// The confirmation window's state: the checkbox, off when the window opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConfirmModel {
    remove_data: bool,
}

impl ConfirmModel {
    /// A window with the box unticked.
    #[must_use]
    pub const fn new() -> Self {
        Self { remove_data: false }
    }

    /// Whether the box is ticked.
    #[must_use]
    pub const fn remove_data(&self) -> bool {
        self.remove_data
    }

    /// Applies `msg`: the toggle flips the box (no effect); `Cancel` → `Close`; `Confirm` →
    /// `Run` with the box's value.
    pub const fn update(&mut self, msg: ConfirmMsg) -> Option<ConfirmEffect> {
        match msg {
            ConfirmMsg::ToggleRemoveData => {
                self.remove_data = !self.remove_data;
                None
            }
            ConfirmMsg::Cancel => Some(ConfirmEffect::Close),
            ConfirmMsg::Confirm => Some(ConfirmEffect::Run(UninstallPlan {
                remove_data: self.remove_data,
            })),
        }
    }

    /// The window's view.
    #[must_use]
    pub const fn view(&self, translocated: bool) -> ConfirmView {
        ConfirmView {
            remove_data: self.remove_data,
            translocated,
        }
    }
}

/// What the confirmation window draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmView {
    /// The box is ticked.
    pub remove_data: bool,
    /// The app runs from a translocated copy: the [`text::TRANSLOCATED`] line is shown.
    pub translocated: bool,
}

/// One of the app's two data folders (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserDir {
    /// `~/Library/Application Support/<bundle id>`.
    AppSupport,
    /// `~/Library/Logs/<bundle id>`.
    Logs,
}

/// A failed folder removal (closed list). Holds no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RemoveError {
    /// The home folder is unknown.
    #[error("no home")]
    NoHome,
    /// An I/O error.
    #[error("io")]
    Io,
}

/// A failed move to the Trash (closed list). Holds no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TrashError {
    /// The Agent is not running from an `.app` bundle.
    #[error("not bundled")]
    NotBundled,
    /// The app runs from a translocated copy: the user moves the original.
    #[error("translocated")]
    Translocated,
    /// The OS refused, with this error code.
    #[error("os error {0}")]
    Os(isize),
}

/// The app's own files, as the platform module removes them. Every method blocks; none takes a
/// path: each resolves its target itself.
pub trait AppRemover: Send + Sync {
    /// Removes `dir` (absent → `Ok`; a symlink is unlinked, never followed).
    ///
    /// # Errors
    /// The [`RemoveError`].
    fn remove_user_dir(&self, dir: UserDir) -> Result<(), RemoveError>;

    /// Moves the running app bundle to the Trash.
    ///
    /// # Errors
    /// The [`TrashError`].
    fn trash_app(&self) -> Result<(), TrashError>;
}

/// A step of [`finish`] (closed list, in run order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The store's items.
    Keychain,
    /// `~/Library/Application Support/<bundle id>`.
    AppSupport,
    /// `~/Library/Logs/<bundle id>`.
    Logs,
    /// The login item.
    LoginItem,
    /// The app bundle to the Trash.
    Trash,
}

impl Step {
    /// The log field name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keychain => "keychain",
            Self::AppSupport => "app_support",
            Self::Logs => "logs",
            Self::LoginItem => "login_item",
            Self::Trash => "trash",
        }
    }
}

/// How a step ended (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepEnd {
    /// It ran and succeeded.
    Done,
    /// It had nothing to do (the box unticked, or the login item not registered).
    Skipped,
    /// It failed with this kind (a closed tag, never a path or OS text).
    Failed(&'static str),
}

impl StepEnd {
    /// The log text: `done`, `skipped` or `failed:<kind>`.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Done => "done".to_owned(),
            Self::Skipped => "skipped".to_owned(),
            Self::Failed(kind) => format!("failed:{kind}"),
        }
    }
}

/// Each step of [`finish`] with how it ended, in run order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishReport {
    /// `(step, end)` pairs.
    pub steps: Vec<(Step, StepEnd)>,
}

impl FinishReport {
    /// How `step` ended.
    #[must_use]
    pub fn end(&self, step: Step) -> Option<StepEnd> {
        self.steps.iter().find(|(s, _)| *s == step).map(|(_, e)| *e)
    }
}

const fn credential_kind(e: CredentialError) -> &'static str {
    match e {
        CredentialError::NotFound => "not_found",
        CredentialError::Locked => "locked",
        CredentialError::AccessDenied => "access_denied",
        CredentialError::InvalidInput(_) => "invalid_input",
        CredentialError::InvalidCookie(_) => "invalid_cookie",
        CredentialError::InvalidTotp => "invalid_totp",
        CredentialError::Other(_) => "os",
    }
}

const fn remove_kind(e: RemoveError) -> &'static str {
    match e {
        RemoveError::NoHome => "no_home",
        RemoveError::Io => "io",
    }
}

const fn trash_kind(e: TrashError) -> &'static str {
    match e {
        TrashError::NotBundled => "not_bundled",
        TrashError::Translocated => "translocated",
        TrashError::Os(_) => "os",
    }
}

const fn login_kind(e: LoginItemError) -> &'static str {
    match e {
        LoginItemError::AlreadyRegistered => "already_registered",
        LoginItemError::JobNotFound => "job_not_found",
        LoginItemError::LaunchDeniedByUser => "launch_denied_by_user",
        LoginItemError::InvalidSignature => "invalid_signature",
        LoginItemError::Other(_) => "other",
    }
}

/// The login-item step: its status first; `NotRegistered` or `NotFound` → `Skipped` (nothing
/// to unregister); every other status (an unknown raw value too) → `unregister`.
fn unregister(login: &dyn LoginItem) -> StepEnd {
    match LoginItemStatus::from_raw(login.status()) {
        Ok(LoginItemStatus::NotRegistered | LoginItemStatus::NotFound) => StepEnd::Skipped,
        Ok(LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval) | Err(_) => {
            match login.unregister() {
                Ok(()) => StepEnd::Done,
                Err(e) => StepEnd::Failed(login_kind(e)),
            }
        }
    }
}

/// Runs the post-quit steps of `plan`, in [`Step`] order. With `remove_data`: the store's items
/// (`store` `None` → `Failed("unavailable")`), then the two folders; without it those three are
/// `Skipped` and not called. Then always the login item (status first, see `unregister`) and
/// the Trash. Every step runs whatever an earlier one returned.
pub fn finish(
    plan: UninstallPlan,
    store: Option<&dyn CredentialStore>,
    remover: &dyn AppRemover,
    login: &dyn LoginItem,
) -> FinishReport {
    let mut steps = Vec::with_capacity(5);
    if plan.remove_data {
        let keychain = match store.map(CredentialStore::delete_all_items) {
            None => StepEnd::Failed("unavailable"),
            Some(Ok(_)) => StepEnd::Done,
            Some(Err(e)) => StepEnd::Failed(credential_kind(e)),
        };
        steps.push((Step::Keychain, keychain));
        for (step, dir) in [
            (Step::AppSupport, UserDir::AppSupport),
            (Step::Logs, UserDir::Logs),
        ] {
            let end = match remover.remove_user_dir(dir) {
                Ok(()) => StepEnd::Done,
                Err(e) => StepEnd::Failed(remove_kind(e)),
            };
            steps.push((step, end));
        }
    } else {
        steps.push((Step::Keychain, StepEnd::Skipped));
        steps.push((Step::AppSupport, StepEnd::Skipped));
        steps.push((Step::Logs, StepEnd::Skipped));
    }
    steps.push((Step::LoginItem, unregister(login)));
    let trash = match remover.trash_app() {
        Ok(()) => StepEnd::Done,
        Err(e) => StepEnd::Failed(trash_kind(e)),
    };
    steps.push((Step::Trash, trash));
    FinishReport { steps }
}
