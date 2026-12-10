//! Work that runs on the tokio runtime, off the main thread, and the messages it sends back to
//! the main thread ([`UiMsg`] through a [`UiSink`]).

pub mod connect;
pub mod control;
pub mod cookies;
pub mod handover;
pub mod helper_check;
pub mod helper_client;
pub mod history_file;
pub mod history_worker;
pub mod lazy_store;
pub mod link;
pub mod login_item_worker;
pub mod marker_file;
pub mod otp;
pub mod probe;
pub mod reconnect;
pub mod settings_worker;
pub mod sso;
pub mod system;
pub mod totp;

/// The `HelperLink` port (task 051): the Agent → Helper transport, `link::Connector`.
pub use link::Connector as HelperLink;

use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result};
use ocui_core::ipc::TunnelState;
use ocui_core::reconnect::ReconnectView;
use ocui_core::ui_model::{ClickId, ConnectOutcome};
use tokio::runtime::Handle;
use tracing::instrument::WithSubscriber as _;

/// A message to the main thread (closed list). `Debug` prints no IP (`TunnelState`'s own
/// `Debug` hides it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiMsg {
    /// A menu item with this id was chosen.
    Menu(String),
    /// The `Subscribe` stream reported this Tunnel state.
    State(TunnelState),
    /// The Helper could not be reached, or its stream failed (once per outage).
    HelperDown,
    /// The `Subscribe` stream reported this kill-switch status (task 032).
    KillSwitch(ocui_core::killswitch::KillSwitchStatus),
    /// The user Connect of this click ended with this outcome.
    ConnectOutcome(ClickId, ConnectOutcome),
    /// The Disconnect command of this click returned.
    DisconnectDone(ClickId),
    /// Time passed (the event loop woke up).
    Tick,
    /// The Reconnect policy driver's view changed (task 010).
    Reconnect(Option<ReconnectView>),
    /// The Reconnect policy driver's notification rule produced this notice (task 015; sent
    /// by the driver only). `Debug` prints its kind and Profile id only.
    Notice(ocui_core::notify::Notice),
    /// The answer to the notification authorization request (task 015; sent by the callback
    /// the controller gives `Notifier::request_authorization` only).
    NoticeAuth(ocui_core::notify::AuthAnswer),
    /// The Settings window sent this message (task 011).
    Settings(ocui_core::settings_model::SettingsMsg),
    /// The Settings worker finished a job (task 011).
    SettingsDone(Box<ocui_core::settings_model::JobResult>),
    /// The fingerprint probe of this click ended (task 013).
    ProbeDone(ClickId, probe::ProbeOutcome),
    /// The Agent built a `Connect` frame of this Profile for this server, before writing it to
    /// the Helper (task 013 round 2; sent by `connect::connect_frame` only).
    ConnectBuilt {
        /// The Profile.
        profile_id: ocui_core::profile::ProfileId,
        /// The frame's server.
        server: ocui_core::profile::ServerUrl,
    },
    /// The trust window sent this message (task 013).
    Trust(ocui_core::trust_model::TrustMsg),
    /// The password prompt sent this message (task 012).
    Prompt(ocui_core::password_prompt::PromptMsg),
    /// The answer of the password prompt's Keychain check (task 012).
    PromptProbe {
        /// The check.
        probe: ocui_core::password_prompt::ProbeId,
        /// Whether a password is stored, or the store's error.
        result: Result<bool, ocui_core::credentials::CredentialError>,
    },
    /// How the Keychain `set` of the prompt's password ended (task 012).
    PasswordSaved {
        /// The Profile.
        profile_id: ocui_core::profile::ProfileId,
        /// The outcome.
        outcome: ocui_core::password_prompt::SaveOutcome,
    },
    /// The login-item worker finished a job (task 021).
    LoginItemDone(ocui_core::login_item::LoginItemResult),
    /// The Reconnect policy driver took the first state since start (task 022); `policy_active`
    /// while the policy is `Waiting`, `Attempting`, `Suspended`, `Resuming` or `Offline` after it.
    FirstStateTaken {
        /// The policy resumes the last drop.
        policy_active: bool,
    },
    /// The Settings worker reported the app settings (task 022).
    AppSettingsDone(Box<ocui_core::settings_model::AppSnapshot>),
    /// The Reconnect policy driver's Trusted network report (task 023; sent by the driver
    /// only). `Debug` prints no Wi-Fi name.
    TrustedNetwork(ocui_core::trust::TrustReport),
    /// The answer to the Settings window's `Add current network` read (task 023). `Debug`
    /// prints no Wi-Fi name.
    CurrentSsid(ocui_core::settings_model::CurrentSsid),
    /// The `Subscribe` stream reported a code request (task 018). `Debug` prints no label.
    OtpRequested {
        /// The Profile the Tunnel runs.
        profile_id: ocui_core::profile::ProfileId,
        /// The prompt's label.
        label: ocui_core::ipc::OtpLabel,
    },
    /// The code dialog sent this message (task 018).
    Otp(ocui_core::otp_prompt::OtpMsg),
    /// The code dialog's `ProvideOtp` ended (task 018).
    OtpSent(ocui_core::otp_prompt::OtpOutcome),
    /// The SSO sign-in of this click started its process (task 020; sent by `sso::sso_task`
    /// only).
    SignInStarted(ClickId),
    /// An automatic answer from a stored TOTP secret ended (task 019; sent by
    /// `totp::totp_task` only). It carries no secret and no code.
    TotpDone {
        /// The attempt.
        attempt: ocui_core::otp_auto::AttemptId,
        /// How it ended.
        outcome: ocui_core::otp_auto::TotpOutcome,
    },
    /// A counter read of the history worker ended (task 027; sent by `history_worker` only):
    /// the Tunnel interface's reading, `None` when none holds the IP, or the OS error.
    Counters {
        /// The read.
        token: ocui_core::history::ReadToken,
        /// Its reading.
        sample: Result<Option<ocui_core::traffic::IfSample>, ocui_core::traffic::IfError>,
    },
    /// The Reconnect policy driver's answer to the drop `(profile_id, at)` (task 027; sent by
    /// the driver only, after the turn that took that drop's `Exited{was_connected: true}`):
    /// its view after that turn.
    DropDecision {
        /// The dropped Profile.
        profile_id: ocui_core::profile::ProfileId,
        /// The `Exited`'s `at`.
        at: u64,
        /// The policy's view.
        view: Option<ReconnectView>,
    },
    /// A History tab job ended (task 027; sent by `history_worker` only).
    HistoryDone(Box<ocui_core::settings_model::HistoryResult>),
    /// The toggle shortcut was pressed (task 024; sent by the hotkey handler on the main
    /// thread).
    HotkeyPressed,
    /// An `ocui` command arrived on the control socket (task 036; sent by `control::serve`
    /// only). `Debug` prints no Profile name (`ControlName`'s own `Debug` is redacted).
    Control(control::ControlTicket, ocui_core::control::ControlCommand),
    /// That control connection closed before its final reply (task 036).
    ControlGone(control::ControlTicket),
    /// The Helper check (`Hello` + `Ping`) ended (task 029; sent by `helper_check::check_task`
    /// only).
    HelperChecked(Result<ocui_core::ipc::Version, ocui_core::helper_setup::CheckError>),
    /// A Helper op ended (task 029; sent by `helper_check::install_task` only).
    HelperOpDone(
        ocui_core::helper_setup::HelperOp,
        ocui_core::helper_setup::InstallOutcome,
    ),
    /// The Settings window's Helper row asked for this op (task 029).
    HelperRequest(ocui_core::helper_setup::HelperOp),
    /// Settings → General → `Uninstall OpenConnect UI…` was clicked (task 029.01).
    UninstallOpen,
    /// The uninstall confirmation window sent this (task 029.01).
    Uninstall(ocui_core::uninstall::ConfirmMsg),
    /// A second launch's `Activate { what }` (task 037; sent by `control::serve`, the Dock
    /// menu's `Open` (task 046), the tray for a `Reopen` and, with `--settings`, by
    /// `ui::tray::run` at start).
    Activate(ocui_core::control::ActivateTarget),
    /// A `LaunchServices` reopen of the running app (task 046; sent by the reopen handler only):
    /// the tray turns it into `Activate(Menu)`, or `Activate(Settings)` while the Dock icon
    /// shows.
    Reopen,
    /// The Settings window reported this macOS appearance (task 042; `ThemeChanged`).
    Appearance(ocui_core::theme::Appearance),
    /// The Mac goes to sleep or woke (task 043; sent by the system monitors' UI tap only):
    /// the popover closes.
    Power(PowerEvent),
}

/// A sleep or wake, as the UI hears it (closed list, task 043).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    /// The Mac is about to sleep.
    WillSleep,
    /// The Mac woke.
    DidWake,
}

/// Where workers send [`UiMsg`]s: the event-loop proxy in the app, a channel in tests.
pub trait UiSink: Send + Sync {
    /// Sends `msg`; `false` when the receiver is gone (the app is quitting).
    fn send(&self, msg: UiMsg) -> bool;
}

/// Spawns `fut` on `handle`, carrying the caller's `tracing` subscriber into the task.
pub fn spawn_traced<F>(handle: &Handle, fut: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle.spawn(fut.with_current_subscriber())
}

/// `spawn_blocking` on the current runtime, carrying the caller's `tracing` subscriber.
pub fn spawn_blocking_traced<F, R>(f: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    tokio::task::spawn_blocking(move || tracing::dispatcher::with_default(&dispatch, f))
}

/// Runs `fut` as a task on a fresh multi-thread runtime (a worker thread, never the calling
/// thread) and waits for its output.
///
/// # Errors
/// When the runtime can't start or the task panics.
pub fn run_off_main<F>(fut: F) -> Result<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("cannot start the tokio runtime")?;
    let task = runtime.spawn(fut);
    runtime.block_on(task).context("the runtime task failed")
}

/// `agent --ping-helper`: prints `helper <version>` to `out` and returns 0, or prints
/// `agent: cannot reach the Helper at <service name>: <reason>` to `err` and returns 1.
pub fn ping_cli(
    helper: &link::HelperEndpoint,
    deadline: Duration,
    out: &mut impl Write,
    err: &mut impl Write,
) -> u8 {
    let target = helper.clone();
    let result = run_off_main(async move { helper_client::ping(&target, deadline).await });
    let reason = match result {
        Ok(Ok(version)) => match writeln!(out, "helper {version}") {
            Ok(()) => return 0,
            Err(e) => format!("cannot write the version ({:?})", e.kind()),
        },
        Ok(Err(e)) => e.to_string(),
        Err(e) => format!("{e:#}"),
    };
    let _ = writeln!(
        err,
        "agent: cannot reach the Helper at {}: {reason}",
        helper.name()
    );
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    #[test]
    fn ping_runs_on_a_runtime_worker_thread() {
        let caller = std::thread::current().id();
        let worker = run_off_main(async { std::thread::current().id() }).unwrap();
        assert_ne!(worker, caller);
    }

    #[test]
    fn ping_cli_names_the_service_when_no_helper_runs() {
        let name = format!(
            "{}.test.absent.{}",
            ocui_core::BUNDLE_ID,
            std::process::id()
        );
        let cli = crate::cli::Cli::try_parse_from(["agent", "--test-mach-service", &name]);
        let Ok(cli) = cli else {
            // Release test builds have no --test-mach-service.
            return;
        };
        let helper = link::HelperEndpoint::from_cli(&cli);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = ping_cli(&helper, Duration::from_secs(5), &mut out, &mut err);
        assert_eq!(code, 1);
        assert_eq!(out, b"");
        assert_eq!(
            String::from_utf8(err).unwrap(),
            format!("agent: cannot reach the Helper at {name}: the Helper is not running\n")
        );
    }
}
