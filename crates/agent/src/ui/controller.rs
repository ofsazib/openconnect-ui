//! The menu's controller (task 009): owns the view model ([`UiModel`]), runs its effects, and
//! owns the workers (the tokio runtime with the Helper subscription and the Reconnect policy
//! driver, and the cookie keeper).
//!
//! Task 010: every `StateChanged` goes to the Reconnect policy driver (with `first` for the
//! first since start) before the model applies it; a user Connect, a Disconnect and `Cancel
//! reconnect` send the driver a `DriverMsg::User` step, and leaving the app `Quit`. Sends to the
//! driver never wait.
//!
//! Task 027: the controller owns the session tracker (`ocui_core::history::Tracker`) and the
//! `history-worker` thread. Each Tunnel state reaches the tracker after the auto-answer state and
//! before the driver; the driver's `UiMsg::Reconnect` views and `UiMsg::DropDecision`s, the
//! worker's `UiMsg::Counters`, each `Tick` and the Agent's quit (`Effect::Exit`, and again in
//! [`Controller::shutdown`], where it writes nothing the second time) reach it too. A user step
//! goes through `user_step`, which builds the driver's message with
//! `UserStepMsg::record(step, &mut self.tracker)`: that constructor feeds the `Tracker` passed to
//! it, and the controller passes its own. The tracker's writes and reads are jobs of the history
//! worker; its counter is the menu's `Traffic` line after each message; its next poll is one of
//! [`Controller::next_deadline`]'s deadlines. The History tab's requests go to the same worker.
//!
//! Task 029: with [`ControllerDeps::helper_setup`] set, the controller checks the Helper
//! (`runtime::helper_check::check_task`, one at a time, one more queued) at start, on each
//! `UiMsg::HelperDown`, on the first `UiMsg::State` after one and on `Effect::CheckHelper`; each
//! `UiMsg::HelperChecked` sets the menu model's Helper health. `Effect::HelperOp` runs
//! `install_task` on the runtime (the administrator prompt on the blocking pool; nothing is sent
//! to the Helper first: the uninstall script releases the kill switch); `UiMsg::HelperOpDone` and `UiMsg::HelperRequest` (the Settings Helper
//! row) go to the model; `Effect::NudgeLink` ends the subscription's backoff wait. Quit does not
//! wait for an op.
//!
//! Task 029.01 (in-app uninstall): `UiMsg::UninstallOpen` (Settings → General) opens the
//! confirmation only while the install model allows `Uninstall` (no op runs); a
//! `HelperRequest(Uninstall)` is ignored (the op starts only from the confirmation). Its `Cancel`
//! closes it and changes nothing; its `Uninstall` closes it and runs `on_uninstall_confirm`: a
//! `CancelReconnect` and the menu's `Disconnect` of an up Tunnel first, then the op, whose task
//! waits for that Disconnect task before the administrator prompt (D3). Only `Done` ends in
//! `Effect::FinishUninstall`: the plan is kept for [`Controller::take_finish_plan`] and the
//! controller returns `Control::Exit(0)` (no Quit question); the tray takes the plan before
//! [`Controller::shutdown`] and `main` runs its steps after it (D6). Every other outcome drops
//! the plan.
//!
//! It runs on the main thread and never blocks: Keychain reads and Helper I/O are spawned on the
//! runtime; their results come back as [`UiMsg`]s through the [`UiSink`]. The Quit question and
//! the log folder go through [`Desktop`] (`AppKit` in the app, a fake in tests).
//!
//! It also owns the Settings window's state (task 011): `Settings…` creates it (or asks the tray
//! to focus the open window and sends it `SettingsMsg::Shown`, task 021.01), its jobs go to the `settings-worker` thread, and each job's result
//! refreshes the menu's Profiles before it reaches the window. Quit drops the state without a
//! prompt. Task 045.02: `Effect::EditProfile(p)` opens (or shows) the Settings window and
//! selects `p` through `SettingsMsg::Select` as soon as the window is not busy (a busy window
//! ignores `Select`); closing the window drops that selection. The import sheet's file picker (task 033, `SettingsEffect::ChooseFile`) runs through
//! [`Desktop::choose_xml_file`] on the main thread; its answer goes back to the window as
//! `Import(FileChosen(_))`.
//!
//! It also owns the Server fingerprint trust flow (task 013, [`TrustModel`]): a user connect of
//! a Profile with no stored pin (`trust_model::route`, in `Controller::connect`, which the menu's
//! `Connect` and the password prompt's `Connect` both go through) runs the probe task instead of
//! the connect task, so no password is read or sent for it; the probe's pin opens the trust
//! window; an `Exited` with a certificate reason goes to the flow after the menu model, and a
//! mismatch alert is shown through [`Desktop::mismatch_alert`] (modal); `StorePin` is a `Pin` job
//! on the Settings worker; its `Pinned` result continues the connect as a menu click of that
//! Profile (the menu's own checks apply). While the flow is open the menu's Profile items are
//! frozen; Quit ends it with nothing stored. The flow's presenter inputs (round 2, F1): a probe's
//! pin carries the server it was probed from; each `UiMsg::ConnectBuilt` (sent by `connect_frame`
//! before the frame is written) and each user `Disconnect` of a Profile go to the flow, which
//! pairs a certificate `Exited` only with the one server of that Profile's frames.
//!
//! SSO sign-in (task 020): an SSO Profile's Connect (`SsoProfile`; routed by
//! `ocui_core::profile::connect_kind`) runs `sso_task` instead of `connect_task` and never reads a
//! password; one sign-in runs at a time (the slot refuses a second, logged `sso_busy`);
//! `Cancel sign-in` sends on the slot's cancel for its click; an `sso` Profile that is not an
//! `SsoProfile` is refused (`Failed`, `sso_refused`); `Effect::Exit` and [`Controller::shutdown`]
//! close the slot's `KillCell` first, which kills the sign-in child and stops a spawn that has not
//! happened yet. `ask_password` refuses an SSO Profile. The Reconnect policy driver gets no
//! launcher.
//!
//! Notifications (task 015): the Reconnect policy driver's `UiMsg::Notice`s and the
//! `Couldn't connect` notices of user Connects refused before a Tunnel (table C,
//! `ocui_core::notify::refused_connect`, for the click in the one `connect_click` slot, set when
//! a menu or prompt Connect starts its task) go through the authorization gate
//! (`ocui_core::notify::Gate`) to the [`Notifier`], all on the main thread. A click outcome
//! other than `Sent` also sends the driver `UserConnectEnded`. The authorization answer comes
//! back as `UiMsg::NoticeAuth` through the [`UiSink`]; a refusing answer logs one
//! `notifications_off` info line, and nothing is posted after it.
//!
//! Task 014: [`Controller::new`] starts each [`SystemMonitor`] (sleep/wake, network path) with a
//! [`SystemSink`] to the Reconnect policy driver; [`Controller::shutdown`] drops their guards
//! first. A monitor that fails to start is logged (`system_monitor_failed`) and the app runs
//! without it.
//!
//! It also owns the password prompt's state (task 012): an [`Effect::AskPassword`] opens it
//! (or reuses the open one); its `Connect` becomes a click of the menu model
//! ([`UiModel::begin_prompt_connect`]) sent through `Controller::connect` with the typed
//! password; its Keychain check and its `set` after `Connected` go to the `settings-worker`
//! thread; every Tunnel state, the Helper going down, each click outcome (a probe's too) and each
//! Settings result reach it; the menu's Profile items are frozen while it is open; Quit drops it
//! (nothing is stored).
//! Login-item calls (status, register, unregister, Open Login Items) run on their own
//! login-item-worker thread, separate from the Settings worker; results come back as
//! `UiMsg::LoginItemDone` and are dropped when no Settings window is open (task 021).
//!
//! Task 022: the controller holds the app settings ([`AppSnapshot`], from start-up, then from
//! each `UiMsg::AppSettingsDone`), marks the Default Profile in the menu and passes each snapshot
//! to the open Settings window (and the current one to a window it opens); the window's
//! `SettingsEffect::App` jobs go to the Settings worker. It owns the [`LaunchRule`], built from
//! the start-up settings and Profiles: every handled message first ticks it with that message's
//! `now`; the first `StateChanged` goes to it before the Reconnect policy driver; the driver's
//! `UiMsg::FirstStateTaken` gives its verdict. On `Connect(p)` the controller re-checks that `p`
//! is still listed and is still the Default Profile with Connect on launch on (else
//! `settings_changed`), then runs `UiModel::on_launch_connect` — the menu's own Connect path —
//! and logs `launch_connect` with the Profile id, or `launch_connect_skipped` with
//! `reason=not_idle` when the menu returns no effect. Every skip of the rule logs one
//! `launch_connect_skipped` line with its reason tag.
//!
//! Task 023: each `UiMsg::TrustedNetwork` report sets the menu's trusted network
//! (`UiModel::set_trusted`), goes to the [`LaunchRule`] (`on_trust`), gives the open Settings
//! window the Location authorization and, when it says `disconnect`, runs
//! `UiModel::on_trusted_disconnect` (the menu's `Disconnect` of the active Tunnel, whatever the
//! Reconnect policy's view), logged `trusted_disconnect` with the Profile id, or
//! `trusted_disconnect_skipped` with `reason` = the `TrustedSkip` kind (`no_tunnel`,
//! `link_down`, `quit_waiting`, `click_pending`, `prompt_open`, `trust_busy`).
//! Each `AppSettingsDone` whose trusted list or `disconnect_on_trusted` changed goes to the
//! driver as `TrustSettings`. The Settings effects `RequestLocation` and `OpenPrivacySettings`
//! call [`LocationAccess`] on the main thread; `ReadCurrentSsid` runs `WifiInfo::read` on the
//! runtime's blocking pool (at most `WIFI_READ_TIMEOUT`) and answers with `UiMsg::CurrentSsid`.
//!
//! It also owns the one-time code dialog's state (task 018): `UiMsg::OtpRequested` opens it (or
//! reuses the open one), and, when [`Desktop::app_in_front`] is `false`, first posts the
//! `Code needed for <name>` notice through the gate; its `Send` runs `otp_task` on the runtime (never on the main thread); its
//! `Cancel` sends the Reconnect policy driver `OtpCancelled` first, then a `Disconnect` with a
//! fresh click id ([`UiModel::otp_cancel`]) and no `UserDisconnect` to the driver or the keeper;
//! every Tunnel state, the Helper going down, each Settings result and Quit reach it.
//!
//! Task 019: `UiMsg::OtpRequested` for a Profile listed with `Auth::Password` goes first to the
//! auto-answer state ([`ocui_core::otp_auto::AutoOtp`]); for an SSO Profile or an id not in the
//! list it opens the dialog at once and reads no TOTP secret (task 020). For a Profile not in
//! its manual round it spawns
//! `totp_task` on the runtime (the Keychain read on the blocking pool, the code, the 0–3 s wait
//! and the `ProvideOtp`), with no notice and no dialog; `UiMsg::TotpDone` reports how it ended.
//! The dialog path above runs for a Profile in its manual round, and after an answer that could
//! not be made (`SendFailed`, or `Unavailable` for any Keychain error), its countdown from the
//! request's arrival. Every Tunnel state reaches the auto-answer state before the Reconnect
//! policy driver, so an attempt whose request ended is disarmed (its task sends nothing) before
//! the driver can start another connect; the Helper going down and Quit disarm it too.
//!
//! Task 024 (the global hotkey): each `UiMsg::HotkeyPressed` (sent by the tray's hotkey handler
//! on the main thread) goes through the 500 ms [`Debounce`] first. While the Settings window's
//! recorder records, an accepted press is the stored shortcut typed into the recorder (`Key`),
//! not a toggle. Otherwise [`UiModel::on_hotkey`] gives the toggle rule's action and its menu
//! click's effects, which run like a menu click's; it is logged `hotkey_pressed` with the action
//! tag, or `hotkey_skipped` with the action and `reason` (the `TrustedSkip` kind, or
//! `item_disabled`) when the item was disabled. `SettingsEffect::TryHotkey` runs
//! [`Hotkeys::probe`] on the main thread and answers `Hotkey(Tried(_, _))`. At the end of every
//! handled message (and so at the first `Tick`: the registration at launch) `sync_hotkey`
//! registers the wanted shortcut: none while the recorder records, else the stored one; on a
//! change it unregisters the previous one first; a failure is `HotkeyStatus::Unavailable` and is
//! not retried until the wanted value changes. Each status change, and the status when the
//! window opens, goes to the Settings window. [`Controller::shutdown`] unregisters it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::runtime::link::HelperEndpoint;
use anyhow::{Context, Result};
use ocui_core::credentials::CredentialStore;
use ocui_core::history::{Tracker, TrackerEffect, UserStep};
use ocui_core::hotkey::ToggleAction;
use ocui_core::hotkey::{Debounce, HotkeyStatus, Hotkeys, RecordInput, Shortcut};
use ocui_core::ipc::{OtpLabel, TunnelState};
use ocui_core::launch::{Decision, LaunchRule, Skip};
use ocui_core::login_item::LoginItem;
use ocui_core::notify::{
    AuthAnswer, Event as NoticeEvent, Gate, GateEffect, Notice, Notifier, refused_connect,
};
use ocui_core::otp_auto::{AutoEffect, AutoOtp, TotpOutcome};
use ocui_core::otp_prompt::{OtpEffect, OtpOutcome, OtpState, OtpView};
use ocui_core::password_prompt::{PromptEffect, PromptState, PromptView};
use ocui_core::profile::{Auth, ConnectKind, Profile, ProfileId, SsoProfile, connect_kind};
use ocui_core::reconnect::RandomSource;
use ocui_core::settings_model::{
    AppSnapshot, FormEdit, HistoryMsg, HotkeyMsg, ImportMsg, Job, JobResult, Outcome, Secret,
    SettingsEffect, SettingsMsg, SettingsState, SettingsView,
};
use ocui_core::settings_model::{CurrentSsid, CurrentSsidError};
use ocui_core::theme::{Appearance, ThemeState};
use ocui_core::trust::{LocationAccess, LocationAuth, SsidRead, TrustReport, WifiInfo};
use ocui_core::trust_model::{
    MismatchChoice, PinResult, Route, TrustEffect, TrustInput, TrustModel, TrustView, route,
};
use ocui_core::ui_model::{
    ClickId, ConnectOutcome, Effect, MenuId, ProfileEntry, QuitChoice, TrustedSkip, UiModel, View,
};
use ocui_core::uninstall::{ConfirmEffect, ConfirmModel, ConfirmMsg, ConfirmView, UninstallPlan};
use tokio::runtime::Runtime;
use tokio::sync::watch;

use crate::runtime::connect::{
    ClickResult, PasswordSource, ResultKind, connect_task, disconnect_task,
};
use crate::runtime::control::{BoundSocket, ControlReplies, ControlTicket};
use crate::runtime::cookies::{CookieKeeper, KeeperCore, KeeperMsg, KeeperSender};
use crate::runtime::helper_check::{check_task, install_task};
use crate::runtime::helper_client::{TokioSleeper, subscribe_loop};
use crate::runtime::history_worker::{HistoryDeps, HistoryJob, HistoryWorker};
use crate::runtime::login_item_worker::LoginItemWorker;
use crate::runtime::otp::{OtpResult, otp_task};
use crate::runtime::probe::{ProbeOutcome, probe_task};
use crate::runtime::reconnect::{
    Clock, DriverDeps, DriverMsg, DriverSender, UserStepMsg, WifiReader, reconnect_driver,
    render_notice,
};
use crate::runtime::settings_worker::{ProfileRepo, SettingsRepo, SettingsWorker};
use crate::runtime::sso::{KillCell, Launcher, SignInDeps, sso_task};
use crate::runtime::system::{MonitorGuard, SystemMonitor, SystemSink};
use crate::runtime::totp::{TotpClock, TotpJob, totp_task};
use crate::runtime::{UiMsg, UiSink, spawn_traced};
use ocui_core::control::watch::{WatchStep, connect_step, disconnect_step};
use ocui_core::control::{
    ActivateTarget, CliRefusal, ControlCommand, ControlName, ControlReply, HostText, ListedProfile,
    StopKind, Target,
};
use ocui_core::password_prompt::PromptMsg;
use ocui_core::ui_model::{CliConnect, CliDisconnect};

/// An SSO Profile that is not an [`SsoProfile`] (unreachable through 001's parse): refused, no
/// task, no Keychain read, no frame (task 020).
fn refuse_sso(id: ProfileId) -> bool {
    tracing::warn!(event = "sso_refused", profile_id = %id);
    false
}

/// How long [`Controller::shutdown`] lets the runtime's tasks finish.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(1);

/// The OS side of the menu that must run on the main thread.
pub trait Desktop {
    /// Asks the Quit question and returns the answer.
    fn ask_quit(&self) -> QuitChoice;
    /// Opens `dir` in Finder; `false` when it could not.
    fn open_folder(&self, dir: &Path) -> bool;
    /// Shows the critical `Server identity changed` alert for the Profile named `name` and
    /// returns the answer (task 013): `Cancel` is the default (Return and Escape).
    fn mismatch_alert(&self, name: &str) -> MismatchChoice;
    /// Asks for one `.xml` file to import (modal); `None` when cancelled.
    fn choose_xml_file(&self) -> Option<PathBuf>;
    /// `true` while the Agent is the active app (task 018: no `Code needed` notice then).
    fn app_in_front(&self) -> bool;
}

/// What the event loop does next (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Keep running.
    Continue,
    /// Call [`Controller::shutdown`], then leave with this exit status.
    Exit(u8),
}

/// What the tray does with the Settings window (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowWish {
    /// Nothing.
    None,
    /// Open the window, or focus it when it is open.
    Show,
    /// Close the window.
    Close,
}

/// What [`Controller::new`] needs.
pub struct ControllerDeps<C: Clock> {
    /// The Helper endpoint.
    pub helper: HelperEndpoint,
    /// The Profiles read at start.
    pub profiles: Vec<Profile>,
    /// `true` when the Profiles could not be read (see `profiles::menu_profiles`).
    pub profiles_unreadable: bool,
    /// The credential store (passwords for Connect; cookies through the keeper; the Settings
    /// window through its worker).
    pub store: Arc<dyn CredentialStore>,
    /// The Profile store, moved to the Settings worker thread.
    pub profile_repo: Box<dyn ProfileRepo>,
    /// The app settings read at start (task 022).
    pub app_settings: AppSnapshot,
    /// The app settings store, moved to the Settings worker thread (task 022).
    pub settings_repo: Box<dyn SettingsRepo>,
    /// The app's login item, moved to the login-item worker thread (task 021).
    pub login_item: Arc<dyn LoginItem>,
    /// The main-thread OS side.
    pub desktop: Box<dyn Desktop>,
    /// Where workers send their messages.
    pub sink: Arc<dyn UiSink>,
    /// The log folder `View logs` opens; `None` without a usable home.
    pub log_dir: Option<PathBuf>,
    /// The start time (the tray deadline counts from it).
    pub now: Instant,
    /// The subscription's first-event deadline (`FIRST_EVENT_DEADLINE` in the app).
    pub first_event_deadline: Duration,
    /// One backoff second (1 s in the app).
    pub backoff_unit: Duration,
    /// The Reconnect policy driver's clock and timer (`SystemClock` in the app).
    pub clock: C,
    /// The Reconnect policy's jitter source (`StdRandom` in the app).
    pub random: Box<dyn RandomSource>,
    /// The cancelled-drop marker's directory (`~/Library/Application Support/<bundle id>/` in
    /// the app); `None` keeps a `Cancel reconnect` for this run only.
    pub marker_dir: Option<PathBuf>,
    /// The sleep/wake and network monitors (task 014; the macOS adapters in the app, fakes or
    /// none in tests).
    pub monitors: Vec<Box<dyn SystemMonitor>>,
    /// How long the will-sleep `Suspend` waits for its reply (`SUSPEND_WAIT` in the app).
    pub suspend_wait: Duration,
    /// Where notices are posted (task 015; `MacNotifier` in the app, a fake in tests).
    pub notifier: Box<dyn Notifier>,
    /// The automatic TOTP answer's clock and timer (task 019; `SystemTotpClock` in the app).
    pub totp_clock: Arc<dyn TotpClock>,
    /// The SSO sign-in launcher (task 020; `PinnedLauncher::production()` in the app, a fake in
    /// tests). Only the controller's user Connect gets it; the Reconnect policy driver doesn't.
    pub launcher: Arc<dyn Launcher>,
    /// The SSO sign-in deadline (`SSO_DEADLINE` in the app).
    pub sso_deadline: Duration,
    /// The Wi-Fi port (task 023; `MacWifiInfo` in the app, a fake in tests).
    pub wifi: Arc<dyn WifiInfo>,
    /// How long a Wi-Fi read may take (`WIFI_READ_TIMEOUT` in the app).
    pub wifi_timeout: Duration,
    /// The Location port (task 023; main thread; `MacLocationAccess` in the app).
    pub location: Box<dyn LocationAccess>,
    /// The traffic counters' and the connection history's I/O (task 027; the macOS adapters
    /// and the data directory in the app, [`HistoryDeps::none`] in tests that don't use it).
    pub history: HistoryDeps,
    /// The global hotkey (task 024; main thread; `MacHotkeys` in the app, a fake in tests).
    pub hotkeys: Box<dyn Hotkeys>,
    /// The Helper install (task 029; `MacHelperInstaller` and the Agent's version in the app):
    /// `None` runs no Helper check and shows no Settings Helper row.
    pub helper_setup: Option<HelperSetupDeps>,
}

/// What the Helper install needs (task 029).
pub struct HelperSetupDeps {
    /// The install port.
    pub installer: Arc<dyn ocui_core::helper_setup::HelperInstaller>,
    /// The app's version: a Helper of another version is outdated.
    pub app_version: ocui_core::ipc::Version,
    /// The app runs from a translocated copy (task 029.01, D18): the uninstall confirmation
    /// shows its extra line.
    pub translocated: bool,
}

/// The click outcome a probe's end stands for: a Server fingerprint to trust is `AwaitingTrust`.
const fn probe_ended(outcome: &ProbeOutcome) -> ConnectOutcome {
    match outcome {
        ProbeOutcome::Pin { .. } => ConnectOutcome::AwaitingTrust,
        ProbeOutcome::Ended(o) => *o,
    }
}

/// The one sign-in that may run (task 020): its click, its cancel and its [`KillCell`].
struct SignInSlot {
    click: ClickId,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    cell: Arc<KillCell>,
}

/// What a control watch waits for (task 036; closed list).
#[derive(Debug)]
enum WatchKind {
    /// The connect of this Profile, named so.
    Connect(ProfileId, ControlName),
    /// A disconnect that stops this.
    Disconnect(StopKind),
}

/// One `ocui` command waiting for its final reply (task 036).
#[derive(Debug)]
struct CliWatch {
    ticket: ControlTicket,
    kind: WatchKind,
}

/// The menu's controller. See the module docs.
pub struct Controller {
    model: UiModel,
    profiles: Vec<Profile>,
    runtime: Option<Runtime>,
    helper: HelperEndpoint,
    store: Arc<dyn CredentialStore>,
    keeper: Option<CookieKeeper>,
    keeper_tx: Option<KeeperSender>,
    desktop: Box<dyn Desktop>,
    sink: Arc<dyn UiSink>,
    log_dir: Option<PathBuf>,
    shutdown_tx: watch::Sender<bool>,
    driver_tx: DriverSender,
    seen_state: bool,
    settings: Option<SettingsState>,
    worker: Option<SettingsWorker>,
    login_worker: Option<LoginItemWorker>,
    window_wish: WindowWish,
    /// The last macOS appearance received (task 042).
    theme: ThemeState,
    menu_wish: WindowWish,
    last_active: Option<ProfileId>,
    app: AppSnapshot,
    launch: LaunchRule,
    trust: TrustModel,
    trust_wish: WindowWish,
    trust_shown: bool,
    /// The Profile `Edit Profile…` asked Settings to select, until the window is not busy
    /// (task 045.02: a busy window ignores `Select`).
    edit_select: Option<ProfileId>,
    monitors: Vec<Box<dyn MonitorGuard>>,
    prompt: PromptState,
    prompt_wish: WindowWish,
    otp: OtpState,
    otp_wish: WindowWish,
    auto: AutoOtp,
    totp_clock: Arc<dyn TotpClock>,
    notifier: Box<dyn Notifier>,
    gate: Gate,
    connect_click: Option<(ClickId, ProfileId)>,
    launcher: Arc<dyn Launcher>,
    sso_deadline: Duration,
    sign_in: Option<SignInSlot>,
    current_reader: WifiReader,
    location: Box<dyn LocationAccess>,
    auth: Option<LocationAuth>,
    tracker: Tracker,
    history: Option<HistoryWorker>,
    hotkeys: Box<dyn Hotkeys>,
    hotkey_synced: bool,
    hotkey_wanted: Option<Shortcut>,
    hotkey_status: HotkeyStatus,
    debounce: Debounce,
    control_replies: Option<Arc<dyn ControlReplies>>,
    control_socket: Option<BoundSocket>,
    /// Task 037 (review r1 F1): closed once a Quit is chosen, so the control server stops
    /// answering `Activate`.
    activate_gate: Arc<crate::runtime::control::ActivateGate>,
    watches: Vec<CliWatch>,
    cli_command: Option<String>,
    helper_setup: Option<HelperSetupDeps>,
    check: CheckSlot,
    nudge_tx: watch::Sender<u64>,
    /// The uninstall confirmation while it is open (task 029.01).
    uninstall: Option<ConfirmModel>,
    uninstall_wish: WindowWish,
    /// The confirmed plan while its `HelperOp::Uninstall` runs.
    uninstall_plan: Option<UninstallPlan>,
    /// The plan of an uninstall whose script succeeded: taken by the tray before `shutdown`.
    finish_plan: Option<UninstallPlan>,
    /// The last spawned Disconnect task: an uninstall's op waits for it (D3).
    last_disconnect: Option<tokio::task::JoinHandle<()>>,
}

/// The Helper check's slot (task 029): one runs at a time; `again` starts one more after it;
/// `was_down` asks for one at the next Tunnel state after a `HelperDown`.
#[derive(Debug, Default)]
struct CheckSlot {
    running: bool,
    again: bool,
    was_down: bool,
}

/// Starts the history worker (task 027) and queues its start-up prune (it creates a missing
/// file).
fn spawn_history(deps: HistoryDeps, sink: &Arc<dyn UiSink>) -> Result<HistoryWorker> {
    let history =
        HistoryWorker::spawn(deps, Arc::clone(sink)).context("cannot start the history worker")?;
    let _ = history.send(HistoryJob::Prune { wall: wall_now() });
    Ok(history)
}

/// Starts each monitor with a sink to the driver that also taps sleep and wake to `ui`
/// (task 043); one that fails to start logs `system_monitor_failed` with its name and is left
/// out.
fn start_monitors(
    monitors: Vec<Box<dyn SystemMonitor>>,
    driver_tx: &DriverSender,
    ui: &Arc<dyn UiSink>,
) -> Vec<Box<dyn MonitorGuard>> {
    let mut guards = Vec::new();
    for monitor in monitors {
        match monitor.start(SystemSink::new(driver_tx.clone()).with_ui(Arc::clone(ui))) {
            Ok(guard) => guards.push(guard),
            Err(e) => tracing::warn!(
                event = "system_monitor_failed",
                monitor = monitor.name(),
                error = %e
            ),
        }
    }
    guards
}

/// The launch rule over the settings and Profiles read at start (task 022); a skip at once is
/// logged.
fn launch_rule(app: &AppSnapshot, profiles: &[Profile], now: Instant) -> LaunchRule {
    let (launch, skip) = LaunchRule::new(&app.settings, profiles.iter().map(Profile::id), now);
    if let Some(skip) = skip {
        log_skip(skip);
    }
    launch
}

/// Logs a launch rule's skip (one `launch_connect_skipped` line with its reason tag).
fn log_skip(skip: Skip) {
    tracing::info!(event = "launch_connect_skipped", reason = skip.tag());
}

/// The current Unix time in seconds (0 before the epoch).
#[must_use]
pub fn wall_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Controller {
    /// Starts the runtime (2 workers), the cookie keeper and the Helper subscription.
    ///
    /// # Errors
    /// When the runtime or the keeper thread can't start.
    #[allow(
        clippy::too_many_lines,
        reason = "the workers' start-up and one line per field of the controller (023's and 027's added)"
    )]
    pub fn new<C: Clock>(deps: ControllerDeps<C>) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("agent-runtime")
            .enable_all()
            .build()
            .context("cannot start the tokio runtime")?;
        let keeper = CookieKeeper::spawn(Arc::clone(&deps.store))
            .context("cannot start the cookie keeper")?;
        let worker = SettingsWorker::spawn(
            deps.profile_repo,
            deps.settings_repo,
            Arc::clone(&deps.store),
            Arc::clone(&deps.sink),
        )
        .context("cannot start the Settings worker")?;
        let login_worker = LoginItemWorker::spawn(deps.login_item, Arc::clone(&deps.sink))
            .context("cannot start the login-item worker")?;
        let keeper_tx = keeper.sender();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (nudge_tx, nudge_rx) = watch::channel(0u64);
        let sleeper = TokioSleeper {
            shutdown: shutdown_rx,
            unit: deps.backoff_unit,
            nudge: Some(nudge_rx),
        };
        spawn_traced(
            runtime.handle(),
            subscribe_loop(
                deps.helper.clone(),
                Arc::clone(&deps.sink),
                keeper_tx.clone(),
                sleeper,
                deps.first_event_deadline,
            ),
        );
        let (driver_tx, driver_rx) = tokio::sync::mpsc::unbounded_channel();
        spawn_traced(
            runtime.handle(),
            reconnect_driver(
                DriverDeps {
                    helper: deps.helper.clone(),
                    profiles: deps.profiles.clone(),
                    store: Arc::clone(&deps.store),
                    sink: Arc::clone(&deps.sink),
                    clock: deps.clock,
                    random: deps.random,
                    marker_dir: deps.marker_dir,
                    suspend_wait: deps.suspend_wait,
                    wifi: Arc::clone(&deps.wifi),
                    wifi_timeout: deps.wifi_timeout,
                    trust_settings: deps.app_settings.settings.clone(),
                },
                driver_rx,
                driver_tx.clone(),
            ),
        );
        let monitors = start_monitors(deps.monitors, &driver_tx, &deps.sink);
        let entries = deps.profiles.iter().map(ProfileEntry::of).collect();
        let mut model = UiModel::new(entries, deps.profiles_unreadable, deps.now);
        model.set_default(deps.app_settings.settings.default_profile());
        model.set_hotkey(deps.app_settings.settings.hotkey());
        let launch = launch_rule(&deps.app_settings, &deps.profiles, deps.now);
        let mut controller = Self {
            history: Some(spawn_history(deps.history, &deps.sink)?),
            model,
            profiles: deps.profiles,
            runtime: Some(runtime),
            helper: deps.helper,
            store: deps.store,
            keeper: Some(keeper),
            keeper_tx: Some(keeper_tx),
            desktop: deps.desktop,
            sink: deps.sink,
            log_dir: deps.log_dir,
            shutdown_tx,
            driver_tx,
            seen_state: false,
            settings: None,
            worker: Some(worker),
            login_worker: Some(login_worker),
            window_wish: WindowWish::None,
            theme: ThemeState::default(),
            menu_wish: WindowWish::None,
            last_active: None,
            app: deps.app_settings,
            launch,
            trust: TrustModel::new(),
            trust_wish: WindowWish::None,
            trust_shown: false,
            edit_select: None,
            monitors,
            prompt: PromptState::new(),
            prompt_wish: WindowWish::None,
            otp: OtpState::new(),
            otp_wish: WindowWish::None,
            auto: AutoOtp::new(),
            totp_clock: deps.totp_clock,
            notifier: deps.notifier,
            gate: Gate::new(),
            connect_click: None,
            launcher: deps.launcher,
            sso_deadline: deps.sso_deadline,
            sign_in: None,
            current_reader: WifiReader::new(deps.wifi, deps.wifi_timeout),
            location: deps.location,
            auth: None,
            tracker: Tracker::new(),
            hotkeys: deps.hotkeys,
            hotkey_synced: false,
            hotkey_wanted: None,
            hotkey_status: HotkeyStatus::None,
            debounce: Debounce::new(),
            control_replies: None,
            control_socket: None,
            activate_gate: Arc::new(crate::runtime::control::ActivateGate::new()),
            watches: Vec::new(),
            // Display only (task 036): the path becomes the Settings row's `ln -s` text, and only
            // when every byte is in `ln_command`'s allow-list; nothing is opened, run or trusted.
            // nosemgrep: rust.lang.security.current-exe.current-exe
            cli_command: std::env::current_exe()
                .ok()
                .and_then(|exe| ocui_core::control::install::ln_command(&exe)),

            helper_setup: deps.helper_setup,
            check: CheckSlot::default(),
            nudge_tx,
            uninstall: None,
            uninstall_wish: WindowWish::None,
            uninstall_plan: None,
            finish_plan: None,
            last_disconnect: None,
        };
        controller.check_helper();
        Ok(controller)
    }

    /// Starts a Helper check (task 029) when the install is set up: one at a time; a request
    /// while one runs starts one more after it.
    fn check_helper(&mut self) {
        if self.helper_setup.is_none() {
            return;
        }
        if self.check.running {
            self.check.again = true;
            return;
        }
        if let Some(runtime) = &self.runtime {
            self.check.running = true;
            spawn_traced(
                runtime.handle(),
                check_task(self.helper.clone(), Arc::clone(&self.sink)),
            );
        }
    }

    /// A Helper check ended (task 029).
    fn on_helper_checked(
        &mut self,
        result: Result<ocui_core::ipc::Version, ocui_core::helper_setup::CheckError>,
    ) {
        self.check.running = false;
        if let Some(setup) = &self.helper_setup {
            let health = ocui_core::helper_setup::check_health(result, setup.app_version);
            self.model.on_helper_check(health);
        }
        if std::mem::take(&mut self.check.again) {
            self.check_helper();
        }
    }

    /// Starts a Helper op on the runtime (task 029). An `Uninstall` (task 029.01, D3) first
    /// waits for the last spawned Disconnect task, so its `Disconnect {}` is sent before the
    /// administrator prompt.
    fn run_helper_op(&mut self, op: ocui_core::helper_setup::HelperOp) {
        let (Some(setup), Some(runtime)) = (&self.helper_setup, &self.runtime) else {
            return;
        };
        tracing::info!(event = "helper_op_started", op = op.kind());
        let before = if op == ocui_core::helper_setup::HelperOp::Uninstall {
            self.last_disconnect.take()
        } else {
            None
        };
        let task = install_task(Arc::clone(&setup.installer), op, Arc::clone(&self.sink));
        spawn_traced(runtime.handle(), async move {
            if let Some(before) = before {
                let _ = before.await;
            }
            task.await;
        });
    }

    /// `Uninstall OpenConnect UI…` (task 029.01): opens the confirmation (or keeps the open
    /// one) only when the install is set up and the install model allows `Uninstall` now.
    fn open_uninstall(&mut self) {
        if self.helper_setup.is_none()
            || !self
                .model
                .helper()
                .allows(ocui_core::helper_setup::HelperOp::Uninstall)
        {
            return;
        }
        if self.uninstall.is_none() {
            self.uninstall = Some(ConfirmModel::new());
        }
        self.uninstall_wish = WindowWish::Show;
    }

    /// A confirmation message (task 029.01): the toggle flips the box; `Cancel` closes the
    /// window and changes nothing else; `Uninstall` closes it, then runs the model's
    /// `on_uninstall_confirm` effects (a Disconnect of the active Tunnel first, then the op)
    /// and keeps the plan while the op runs.
    fn on_uninstall(&mut self, msg: ConfirmMsg) -> Vec<Effect> {
        let Some(state) = self.uninstall.as_mut() else {
            return Vec::new();
        };
        match state.update(msg) {
            None => Vec::new(),
            Some(ConfirmEffect::Close) => {
                self.uninstall = None;
                self.uninstall_wish = WindowWish::Close;
                tracing::info!(event = "uninstall_cancelled");
                Vec::new()
            }
            Some(ConfirmEffect::Run(plan)) => {
                self.uninstall = None;
                self.uninstall_wish = WindowWish::Close;
                let effects = self.model.on_uninstall_confirm();
                if effects.contains(&Effect::HelperOp(
                    ocui_core::helper_setup::HelperOp::Uninstall,
                )) {
                    tracing::info!(
                        event = "uninstall_confirmed",
                        remove_data = plan.remove_data
                    );
                    self.uninstall_plan = Some(plan);
                }
                effects
            }
        }
    }

    /// The confirmation's view while it is open (task 029.01).
    #[must_use]
    pub fn uninstall_view(&self) -> Option<ConfirmView> {
        let translocated = self.helper_setup.as_ref().is_some_and(|s| s.translocated);
        self.uninstall.map(|m| m.view(translocated))
    }

    /// What the tray should do with the confirmation window since the last call (task 029.01).
    pub const fn take_uninstall_wish(&mut self) -> WindowWish {
        std::mem::replace(&mut self.uninstall_wish, WindowWish::None)
    }

    /// The confirmation window could not open (task 029.01): it is dropped, nothing runs.
    pub fn uninstall_window_failed(&mut self) {
        tracing::warn!(event = "uninstall_window_failed");
        self.uninstall = None;
    }

    /// The plan of an uninstall whose script succeeded, once (task 029.01): the tray takes it
    /// after `Control::Exit` and before [`Controller::shutdown`]; `main` runs its steps after.
    pub const fn take_finish_plan(&mut self) -> Option<UninstallPlan> {
        self.finish_plan.take()
    }

    /// The Settings window's Helper row (task 029), when the install is set up.
    #[must_use]
    pub fn helper_row(&self) -> Option<ocui_core::helper_setup::HelperRowView> {
        self.helper_setup.as_ref().map(|_| self.model.helper_row())
    }

    /// What the tray renders at `now`.
    #[must_use]
    pub fn view(&self, now: Instant) -> View {
        self.model.view(now)
    }

    /// Whether the tray item should exist at `now`.
    #[must_use]
    pub fn tray_due(&self, now: Instant) -> bool {
        self.model.tray_due(now)
    }

    /// The next time the event loop must wake up.
    #[must_use]
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let launch = self.launch.deadline().filter(|d| *d > now);
        [
            self.model.next_deadline(now),
            self.otp.next_deadline(now),
            launch,
            self.tracker.next_poll(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// The app settings the controller holds (task 022).
    #[must_use]
    pub const fn app_settings(&self) -> &AppSnapshot {
        &self.app
    }

    /// Logs a launch decision that is a skip; returns the Profile of a `Connect`.
    fn launch_decided(decision: Decision) -> Option<ProfileId> {
        match decision {
            Decision::Connect(p) => Some(p),
            Decision::Skip(skip) => {
                log_skip(skip);
                None
            }
            Decision::Nothing => None,
        }
    }

    /// The launch rule's `Connect(p)`: re-checked against the current settings and Profiles,
    /// then the menu's Connect path (module docs).
    fn launch_connect(&mut self, p: ProfileId, now: Instant) -> Vec<Effect> {
        let still = self
            .app
            .settings
            .resolved(self.profiles.iter().map(Profile::id))
            .is_some_and(|d| d.profile() == p && d.connect_on_launch());
        if !still {
            log_skip(Skip::SettingsChanged);
            return Vec::new();
        }
        let effects = self.model.on_launch_connect(p, now);
        if effects.is_empty() {
            log_skip(Skip::NotIdle);
        } else {
            tracing::info!(event = "launch_connect", profile_id = %p);
        }
        effects
    }

    /// A notice from a worker (task 015) goes to the notification gate; no menu effect.
    fn on_notice(&mut self, notice: Notice) -> Vec<Effect> {
        let fx = self.gate.on_notice(notice);
        self.run_gate(fx);
        Vec::new()
    }

    /// The driver took the first state (task 022): the launch rule's verdict, and its `Connect`.
    fn on_first_taken(&mut self, policy_active: bool, now: Instant) -> Vec<Effect> {
        match Self::launch_decided(self.launch.on_policy(policy_active, now)) {
            Some(p) => self.launch_connect(p, now),
            None => Vec::new(),
        }
    }

    /// A Trusted network report (task 023; module docs).
    fn on_trusted(&mut self, report: &TrustReport, now: Instant) -> Vec<Effect> {
        self.model.set_trusted(report.trusted.clone());
        self.auth = Some(report.auth);
        self.settings_update(SettingsMsg::Location(report.auth));
        let mut effects = match Self::launch_decided(self.launch.on_trust(report.on(), now)) {
            Some(p) => self.launch_connect(p, now),
            None => Vec::new(),
        };
        if report.disconnect {
            match self.model.on_trusted_disconnect() {
                Ok((p, click)) => {
                    tracing::info!(event = "trusted_disconnect", profile_id = %p);
                    effects.push(Effect::Disconnect(p, click));
                }
                Err(skip) => {
                    tracing::info!(event = "trusted_disconnect_skipped", reason = skip.kind());
                }
            }
        }
        effects
    }

    /// The answer to `Add current network` goes to the Settings window (task 023).
    fn on_current_ssid(&mut self, current: CurrentSsid) -> Vec<Effect> {
        self.settings_update(SettingsMsg::CurrentSsid(current));
        Vec::new()
    }

    /// Reads the current Wi-Fi name for the Settings window on the runtime (task 023).
    fn read_current_ssid(&self) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let reader = self.current_reader.clone();
        let sink = Arc::clone(&self.sink);
        spawn_traced(runtime.handle(), async move {
            let current: CurrentSsid = match reader.read(true).await {
                Ok(r) => match r.ssid {
                    SsidRead::Read(Some(s)) => Ok(s),
                    SsidRead::Read(None) => Err(CurrentSsidError::NoSsid),
                    SsidRead::NotRead => Err(CurrentSsidError::NotAuthorized),
                },
                Err(f) => {
                    tracing::warn!(event = "wifi_read_failed", kind = f.kind());
                    Err(CurrentSsidError::Failed)
                }
            };
            let _ = sink.send(UiMsg::CurrentSsid(current));
        });
    }

    /// The app settings after a job (task 022): the menu's `★`, the held copy and the window.
    /// Returns no menu effect.
    fn on_app_settings(&mut self, snapshot: Box<AppSnapshot>) -> Vec<Effect> {
        self.model.set_default(snapshot.settings.default_profile());
        self.model.set_hotkey(snapshot.settings.hotkey());
        let (old, new) = (&self.app.settings, &snapshot.settings);
        if old.trusted() != new.trusted()
            || old.disconnect_on_trusted() != new.disconnect_on_trusted()
        {
            self.drive(DriverMsg::TrustSettings(Box::new(new.clone())));
        }
        self.app = (*snapshot).clone();
        self.settings_update(SettingsMsg::App(snapshot));
        Vec::new()
    }

    /// Applies `msg` and runs its effects; never blocks (the Quit question is modal).
    #[allow(clippy::too_many_lines, reason = "one arm per `UiMsg` variant")]
    pub fn handle(&mut self, msg: UiMsg, now: Instant, wall_now: u64) -> Control {
        let _ = Self::launch_decided(self.launch.on_tick(now));
        let effects = match msg {
            UiMsg::Menu(id) => match MenuId::parse(&id) {
                Some(id) => self.model.on_click(id, now),
                None => Vec::new(),
            },
            UiMsg::State(state) => {
                if std::mem::take(&mut self.check.was_down) {
                    self.check_helper();
                }
                self.on_tunnel_state(state, now, wall_now)
            }
            UiMsg::ProbeDone(click, outcome) => {
                self.on_click_outcome(click, probe_ended(&outcome));
                self.on_probe_done(click, outcome, now)
            }
            UiMsg::Notice(notice) => self.on_notice(notice),
            UiMsg::NoticeAuth(answer) => {
                let fx = self.gate.on_answer(answer);
                self.run_gate(fx);
                Vec::new()
            }
            UiMsg::ConnectBuilt { profile_id, server } => self.trust_step(
                TrustInput::ConnectBuilt {
                    id: profile_id,
                    server,
                },
                now,
            ),
            UiMsg::Trust(msg) => self.trust_step(TrustInput::Msg(msg), now),
            UiMsg::Reconnect(view) => {
                self.on_history_msg(UiMsg::Reconnect(view), now, wall_now);
                self.model.on_reconnect(view)
            }
            m @ (UiMsg::DropDecision { .. } | UiMsg::Counters { .. } | UiMsg::HistoryDone(_)) => {
                self.on_history_msg(m, now, wall_now);
                Vec::new()
            }
            UiMsg::KillSwitch(status) => self.on_kill_switch(status),
            UiMsg::HelperDown => {
                self.on_helper_down(now);
                self.check.was_down = true;
                self.check_helper();
                Vec::new()
            }
            UiMsg::HelperChecked(result) => {
                self.on_helper_checked(result);
                Vec::new()
            }
            UiMsg::HelperOpDone(op, outcome) => {
                if op == ocui_core::helper_setup::HelperOp::Uninstall
                    && outcome != ocui_core::helper_setup::InstallOutcome::Done
                {
                    self.uninstall_plan = None;
                }
                self.model.on_helper_done(op, outcome)
            }
            // Task 029.01: Settings' Uninstall goes through its confirmation, never straight
            // to the op.
            UiMsg::HelperRequest(ocui_core::helper_setup::HelperOp::Uninstall) => {
                tracing::debug!(event = "uninstall_request_ignored");
                Vec::new()
            }
            UiMsg::HelperRequest(op) => self.model.on_helper_request(op),
            UiMsg::UninstallOpen => {
                self.open_uninstall();
                Vec::new()
            }
            UiMsg::Uninstall(msg) => self.on_uninstall(msg),
            UiMsg::SignInStarted(click) => {
                self.model.on_sign_in_started(click);
                Vec::new()
            }
            UiMsg::ConnectOutcome(click, outcome) => {
                self.on_click_outcome(click, outcome);
                let effects = self.model.on_connect_outcome(click, outcome);
                let fx = self.prompt.on_connect_outcome(click, outcome);
                self.run_prompt(fx);
                effects
            }
            UiMsg::DisconnectDone(click) => {
                self.model.on_disconnect_done(click);
                Vec::new()
            }
            UiMsg::Tick => {
                self.on_history_msg(UiMsg::Tick, now, wall_now);
                self.model.on_tick(now)
            }
            UiMsg::Settings(msg) => {
                self.settings_update(msg);
                Vec::new()
            }
            UiMsg::SettingsDone(result) => self.on_settings_done(*result, now),
            UiMsg::Prompt(msg) => {
                let fx = self.prompt.update(msg);
                self.run_prompt(fx);
                Vec::new()
            }
            UiMsg::PromptProbe { probe, result } => {
                self.prompt.on_probe(probe, result);
                Vec::new()
            }
            UiMsg::PasswordSaved {
                profile_id,
                outcome,
            } => {
                self.model.on_password_saved(profile_id, outcome);
                Vec::new()
            }
            UiMsg::LoginItemDone(result) => {
                self.settings_update(SettingsMsg::LoginItemDone(result));
                Vec::new()
            }
            UiMsg::FirstStateTaken { policy_active } => self.on_first_taken(policy_active, now),
            UiMsg::AppSettingsDone(snapshot) => self.on_app_settings(snapshot),
            UiMsg::TrustedNetwork(report) => self.on_trusted(&report, now),
            UiMsg::CurrentSsid(current) => self.on_current_ssid(current),
            UiMsg::OtpRequested { profile_id, label } => {
                self.on_otp_request(profile_id, label, now)
            }
            UiMsg::TotpDone { attempt, outcome } => {
                let fx = self.auto.on_done(attempt, outcome);
                self.run_auto(fx)
            }
            UiMsg::Otp(msg) => {
                let fx = self.otp.update(msg);
                self.run_otp(fx, now);
                Vec::new()
            }
            UiMsg::OtpSent(outcome) => {
                let fx = self.otp.on_sent(outcome);
                self.run_otp(fx, now);
                Vec::new()
            }
            UiMsg::HotkeyPressed => self.on_hotkey(now),
            UiMsg::Activate(what) => self.on_activate(what, now),
            // Task 046: the tray maps a reopen to its target first; one that reaches the
            // controller (no Dock state) opens the popover, the reopen of task 037.
            UiMsg::Reopen => self.on_activate(ocui_core::control::ActivateTarget::Menu, now),
            UiMsg::Appearance(a) => {
                self.on_appearance(a);
                Vec::new()
            }
            // Task 043: the tray closes the popover; the driver gets the event itself.
            UiMsg::Power(_) => Vec::new(),
            UiMsg::Control(ticket, command) => self.on_control(ticket, command, now),
            UiMsg::ControlGone(ticket) => {
                self.watches.retain(|w| w.ticket != ticket);
                Vec::new()
            }
        };
        let control = self.run(effects, now, wall_now);
        if control == Control::Continue {
            self.sync_active();
        }
        self.model.set_prompt_open(self.prompt.profile());
        self.model.set_traffic(self.tracker.traffic());
        if control == Control::Continue {
            self.sync_hotkey();
            self.step_watches(now);
        }
        control
    }

    /// Where the replies to `ocui` commands go (task 036): the control socket's router in the
    /// app, a fake in tests.
    pub fn attach_control(&mut self, replies: Arc<dyn ControlReplies>) {
        self.control_replies = Some(replies);
    }

    /// Binds the control socket in `dir` and serves it on the runtime (task 036); a refusal is
    /// logged `control_socket_unavailable` with its kind and the Agent runs without it.
    pub fn start_control_socket(&mut self, dir: Option<&Path>) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let bound = match dir {
            None => Err(crate::runtime::control::BindRefusal::NoHome),
            Some(dir) => crate::runtime::control::bind(dir),
        };
        let (listener, socket) = match bound {
            Ok(b) => b,
            Err(r) => {
                tracing::warn!(event = "control_socket_unavailable", kind = r.kind());
                return;
            }
        };
        let Some(signature) = crate::platform::control_signature() else {
            tracing::error!(event = "control_socket_unavailable", kind = "requirement");
            let mut socket = socket;
            socket.remove_if_ours();
            return;
        };
        let router = Arc::new(crate::runtime::control::Router::new());
        let config = crate::runtime::control::ServerConfig {
            policy: ocui_core::ipc::PeerPolicy {
                allowed_uid: nix::unistd::geteuid().as_raw(),
            },
            signature,
            peers: Arc::new(crate::runtime::control::OsPeers),
            deadline: crate::runtime::control::FRAME_DEADLINE,
            activate: Arc::clone(&self.activate_gate),
        };
        spawn_traced(
            runtime.handle(),
            crate::runtime::control::serve(
                listener,
                config,
                Arc::clone(&self.sink),
                Arc::clone(&router),
            ),
        );
        tracing::info!(event = "control_socket_serving");
        self.control_replies = Some(router);
        self.control_socket = Some(socket);
    }

    /// Removes the control socket this Agent bound (both quit paths; at most once).
    fn remove_control_socket(&mut self) {
        if let Some(socket) = self.control_socket.as_mut() {
            socket.remove_if_ours();
        }
    }

    fn reply(&self, ticket: ControlTicket, reply: ControlReply) {
        tracing::info!(
            event = "control_reply",
            ticket = ticket.get(),
            kind = reply.kind()
        );
        if let Some(r) = &self.control_replies {
            let _ = r.send(ticket, reply);
        }
    }

    fn control_name(&self, id: ProfileId) -> Option<ControlName> {
        self.profiles
            .iter()
            .find(|p| p.id() == id)
            .map(|p| ControlName::from(p.fields().name().clone()))
    }

    /// An `ocui` command (task 036): `List` answers at once; `Connect` and `Disconnect` go
    /// through the menu model's closed tables (`UiModel::on_cli_connect` /
    /// `UiModel::on_cli_disconnect`), and a started one is watched until its final reply.
    fn on_control(
        &mut self,
        ticket: ControlTicket,
        command: ControlCommand,
        now: Instant,
    ) -> Vec<Effect> {
        match command {
            ControlCommand::List => {
                self.reply(ticket, self.list_reply());
                Vec::new()
            }
            ControlCommand::Connect(target) => self.cli_connect(ticket, &target, now),
            ControlCommand::Disconnect => self.cli_disconnect(ticket),
            // The control server answers `Activate` itself (`UiMsg::Activate`); one that reaches
            // the controller as a command is handled the same way: answered `Activated {}` while
            // the gate is open, refused `Quitting` once a Quit was chosen (review r1 F1).
            ControlCommand::Activate(what) => {
                if self.activate_gate.is_closed() {
                    self.reply(
                        ticket,
                        ControlReply::Refused {
                            refusal: CliRefusal::Quitting,
                            name: None,
                        },
                    );
                    return Vec::new();
                }
                self.reply(ticket, ControlReply::Activated {});
                self.on_activate(what, now)
            }
        }
    }

    /// A second launch's `Activate { what }` (task 037): the menu model's table
    /// (`UiModel::on_activate`), logged `activate` with its outcome.
    fn on_activate(&mut self, what: ActivateTarget, now: Instant) -> Vec<Effect> {
        let effects = self.model.on_activate(what, now);
        let outcome = if effects.is_empty() {
            "skipped"
        } else {
            "shown"
        };
        tracing::info!(event = "activate", what = what.kind(), outcome);
        effects
    }

    fn list_reply(&self) -> ControlReply {
        let default = self.model.default_profile();
        let mut profiles: Vec<&Profile> = self.profiles.iter().collect();
        profiles.sort_by(|a, b| {
            a.fields()
                .name()
                .key()
                .cmp(&b.fields().name().key())
                .then(a.id().cmp(&b.id()))
        });
        let profiles = profiles
            .into_iter()
            .filter_map(|p| {
                let host = HostText::try_from(p.fields().server_url().host().to_owned()).ok()?;
                Some(ListedProfile {
                    id: p.id(),
                    name: ControlName::from(p.fields().name().clone()),
                    host,
                    default: default == Some(p.id()),
                })
            })
            .collect();
        ControlReply::Profiles {
            profiles,
            helper: self.model.link_kind(),
        }
    }

    fn refused(refusal: CliRefusal) -> ControlReply {
        ControlReply::Refused {
            refusal,
            name: None,
        }
    }

    fn cli_connect(&mut self, ticket: ControlTicket, target: &Target, now: Instant) -> Vec<Effect> {
        let resolved = match target {
            Target::Default => self
                .model
                .default_profile()
                .ok_or(CliRefusal::NoDefaultProfile),
            Target::Name(name) => self
                .model
                .profile_by_key(&name.key())
                .ok_or(CliRefusal::NoSuchProfile),
        };
        let (p, name) = match resolved.and_then(|p| {
            self.control_name(p)
                .map(|n| (p, n))
                .ok_or(CliRefusal::NoSuchProfile)
        }) {
            Ok(found) => found,
            Err(r) => {
                self.reply(ticket, Self::refused(r));
                return Vec::new();
            }
        };
        match self.model.on_cli_connect(p, now) {
            CliConnect::Start(_, effects) => {
                tracing::info!(event = "cli_connect", ticket = ticket.get(), profile_id = %p);
                self.reply(
                    ticket,
                    ControlReply::Started {
                        profile_id: p,
                        name: name.clone(),
                    },
                );
                self.watches.push(CliWatch {
                    ticket,
                    kind: WatchKind::Connect(p, name),
                });
                effects
            }
            CliConnect::AlreadyConnected(ip) => {
                self.reply(
                    ticket,
                    ControlReply::Connected {
                        profile_id: p,
                        name,
                        ip,
                        already: true,
                    },
                );
                Vec::new()
            }
            CliConnect::HelperDown => {
                self.reply(ticket, ControlReply::HelperDown {});
                Vec::new()
            }
            CliConnect::Refused(refusal, other) => {
                let name = other.and_then(|q| self.control_name(q));
                self.reply(ticket, ControlReply::Refused { refusal, name });
                Vec::new()
            }
        }
    }

    fn cli_disconnect(&mut self, ticket: ControlTicket) -> Vec<Effect> {
        match self.model.on_cli_disconnect() {
            CliDisconnect::Stopping(what, effects) => {
                tracing::info!(event = "cli_disconnect", ticket = ticket.get());
                self.reply(ticket, ControlReply::Stopping { what });
                self.watches.push(CliWatch {
                    ticket,
                    kind: WatchKind::Disconnect(what),
                });
                effects
            }
            CliDisconnect::NotConnected => {
                self.reply(ticket, ControlReply::NotConnected {});
                Vec::new()
            }
            CliDisconnect::HelperDown => {
                self.reply(ticket, ControlReply::HelperDown {});
                Vec::new()
            }
            CliDisconnect::Refused(r) => {
                self.reply(ticket, Self::refused(r));
                Vec::new()
            }
        }
    }

    /// Each waiting `ocui` command's watch (`ocui_core::control::watch`) on the model as it is now;
    /// a final reply ends its watch.
    fn step_watches(&mut self, now: Instant) {
        if self.watches.is_empty() {
            return;
        }
        let input = self.model.watch_input(now);
        let mut done = Vec::new();
        self.watches.retain(|w| {
            let step = match &w.kind {
                WatchKind::Connect(p, name) => connect_step(&input, *p, name),
                WatchKind::Disconnect(what) => disconnect_step(&input, *what),
            };
            match step {
                WatchStep::Pending => true,
                WatchStep::Done(reply) => {
                    done.push((w.ticket, reply));
                    false
                }
            }
        });
        for (ticket, reply) in done {
            self.reply(ticket, reply);
        }
    }

    /// Whether the Settings window's shortcut recorder records (task 024): the tray then reads
    /// that window's key events itself.
    #[must_use]
    pub fn hotkey_recording(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(SettingsState::hotkey_recording)
    }

    /// A press of the toggle shortcut (task 024; module docs).
    fn on_hotkey(&mut self, now: Instant) -> Vec<Effect> {
        if !self.debounce.accept(now) {
            tracing::debug!(event = "hotkey_debounced");
            return Vec::new();
        }
        if self.hotkey_recording() {
            if let Some(s) = self.app.settings.hotkey() {
                let input = RecordInput::Combo {
                    mods: s.mods(),
                    key: s.key(),
                };
                self.settings_update(SettingsMsg::Hotkey(HotkeyMsg::Key(input)));
            }
            return Vec::new();
        }
        let (action, effects) = self.model.on_hotkey(now);
        if effects.is_empty()
            && !matches!(action, ToggleAction::NoDefault | ToggleAction::Nothing(_))
        {
            let reason = self
                .model
                .frozen_by()
                .map_or("item_disabled", TrustedSkip::kind);
            tracing::info!(event = "hotkey_skipped", action = action.tag(), reason);
        } else {
            tracing::info!(event = "hotkey_pressed", action = action.tag());
        }
        effects
    }

    /// The wanted registration (task 024): none while the recorder records, else the stored
    /// shortcut. When it differs from the last one attempted, the current one is unregistered
    /// and the wanted one registered; a failure sets `Unavailable` and is not retried until the
    /// wanted value changes. Each status change goes to the open Settings window.
    fn sync_hotkey(&mut self) {
        let wanted = if self.hotkey_recording() {
            None
        } else {
            self.app.settings.hotkey()
        };
        if self.hotkey_synced && self.hotkey_wanted == wanted {
            return;
        }
        if matches!(self.hotkey_status, HotkeyStatus::Registered(_)) {
            // The adapter logs a refused unregister and empties its slot either way.
            let _ = self.hotkeys.unregister();
            tracing::info!(event = "hotkey_unregistered");
        }
        self.hotkey_synced = true;
        self.hotkey_wanted = wanted;
        let status = match wanted {
            None => HotkeyStatus::None,
            Some(s) => match self.hotkeys.register(s) {
                Ok(()) => {
                    tracing::info!(event = "hotkey_registered", shortcut = %s);
                    HotkeyStatus::Registered(s)
                }
                Err(e) => {
                    tracing::warn!(event = "hotkey_register_failed", kind = e.kind());
                    HotkeyStatus::Unavailable(s)
                }
            },
        };
        if status != self.hotkey_status {
            self.hotkey_status = status;
            self.settings_update(SettingsMsg::Hotkey(HotkeyMsg::Status(status)));
        }
    }

    /// A Tunnel state: to the auto-answer state (task 019), the session tracker (task 027), the
    /// Reconnect policy driver, the password prompt, the code dialog, the menu model and the
    /// trust flow, in that order. The tracker gets it before the driver, so a view the driver
    /// derives from it reaches the tracker after it.
    fn on_tunnel_state(&mut self, state: TunnelState, now: Instant, wall_now: u64) -> Vec<Effect> {
        self.auto.on_state(&state);
        let first = !self.seen_state;
        self.seen_state = true;
        let fx = self.tracker.on_state(&state, first, now, wall_now);
        self.run_tracker(fx, wall_now);
        if first {
            let _ = Self::launch_decided(self.launch.on_first_state(&state, now));
        }
        self.drive(DriverMsg::State {
            state: state.clone(),
            first,
        });
        let fx = self.prompt.on_state(&state);
        self.run_prompt(fx);
        let fx = self.otp.on_state(&state);
        self.run_otp(fx, now);
        let mut effects = self.model.on_state(state.clone(), now, wall_now);
        effects.extend(self.trust_step(TrustInput::State(state), now));
        effects
    }

    /// The Helper went down: the menu model, the password prompt and the code dialog learn it.
    fn on_helper_down(&mut self, now: Instant) {
        self.auto.on_helper_down();
        self.model.on_helper_down();
        let fx = self.prompt.on_helper_down();
        self.run_prompt(fx);
        let fx = self.otp.on_helper_down();
        self.run_otp(fx, now);
    }

    /// The password prompt's window could not be opened (task 012): the prompt closes, nothing
    /// is sent or stored, and the menu's Profile items are enabled again.
    pub fn prompt_window_failed(&mut self) {
        let fx = self.prompt.on_window_failed();
        self.run_prompt(fx);
        self.prompt_wish = WindowWish::None;
        self.model.set_prompt_open(self.prompt.profile());
    }

    /// The code dialog's window could not be opened (task 018): as its `Cancel`.
    pub fn otp_window_failed(&mut self, now: Instant) {
        let fx = self.otp.on_window_failed();
        self.run_otp(fx, now);
        self.otp_wish = WindowWish::None;
    }

    /// The code dialog's view at `now`, while it is open (task 018).
    #[must_use]
    pub fn otp_view(&self, now: Instant) -> Option<OtpView> {
        self.otp.view(now)
    }

    /// The code dialog's field as the renderer gets it, while it is open (task 018).
    pub fn otp_edit(&mut self) -> Option<Secret<'_>> {
        self.otp.edit()
    }

    /// What the tray should do with the code dialog's window since the last call (task 018).
    pub const fn take_otp_wish(&mut self) -> WindowWish {
        std::mem::replace(&mut self.otp_wish, WindowWish::None)
    }

    /// Runs the code dialog's effects (see the module docs).
    fn run_otp(&mut self, effects: Vec<OtpEffect>, now: Instant) {
        for effect in effects {
            match effect {
                OtpEffect::Show => self.otp_wish = WindowWish::Show,
                OtpEffect::Close => self.otp_wish = WindowWish::Close,
                OtpEffect::Send { profile_id, code } => {
                    tracing::info!(event = "otp_send_requested", profile_id = %profile_id);
                    if let Some(runtime) = &self.runtime {
                        spawn_traced(
                            runtime.handle(),
                            otp_task(
                                self.helper.clone(),
                                code,
                                OtpResult::new(Arc::clone(&self.sink)),
                            ),
                        );
                    } else {
                        drop(code);
                        let fx = self.otp.on_sent(OtpOutcome::Failed);
                        self.run_otp(fx, now);
                    }
                }
                OtpEffect::Cancel { profile_id } => {
                    tracing::info!(event = "otp_cancel_requested", profile_id = %profile_id);
                    self.drive(DriverMsg::OtpCancelled);
                    let effects = self.model.otp_cancel(profile_id);
                    let _ = self.run(effects, now, wall_now());
                }
            }
        }
    }

    /// A code request (task 019, routed by task 020's D15): the automatic answer only for a
    /// Profile listed with `Auth::Password`; an SSO Profile or an id not in the list gets 018's
    /// dialog at once, with no Keychain read.
    fn on_otp_request(
        &mut self,
        profile_id: ProfileId,
        label: OtpLabel,
        now: Instant,
    ) -> Vec<Effect> {
        let auth = self
            .profiles
            .iter()
            .find(|p| p.id() == profile_id)
            .map(|p| p.fields().auth());
        match auth {
            Some(Auth::Password) => {
                let fx = self.auto.on_requested(profile_id, label, now);
                self.run_auto(fx)
            }
            Some(Auth::Sso) | None => {
                tracing::info!(event = "totp_auto_skipped", profile_id = %profile_id);
                self.on_otp_requested(profile_id, label, now);
                Vec::new()
            }
        }
    }

    /// Runs the auto-answer state's effects (task 019): `ReadTotp` spawns `totp_task` on the
    /// runtime (with no runtime it ends at once as `SendFailed`); `Dialog` opens 018's dialog.
    /// Returns no menu effect.
    fn run_auto(&mut self, effects: Vec<AutoEffect>) -> Vec<Effect> {
        for effect in effects {
            match effect {
                AutoEffect::ReadTotp { profile_id, token } => {
                    if let Some(runtime) = &self.runtime {
                        spawn_traced(
                            runtime.handle(),
                            totp_task(TotpJob {
                                profile_id,
                                token,
                                store: Arc::clone(&self.store),
                                helper: self.helper.clone(),
                                clock: Arc::clone(&self.totp_clock),
                                sink: Arc::clone(&self.sink),
                            }),
                        );
                    } else {
                        let fx = self.auto.on_done(token.attempt(), TotpOutcome::SendFailed);
                        let _ = self.run_auto(fx);
                    }
                }
                AutoEffect::Dialog {
                    profile_id,
                    label,
                    requested_at,
                } => self.on_otp_requested(profile_id, label, requested_at),
            }
        }
        Vec::new()
    }

    /// The password prompt's view, while it is open (task 012).
    #[must_use]
    pub fn prompt_view(&self) -> Option<PromptView> {
        self.prompt.view()
    }

    /// The password prompt's field as the renderer gets it ([`Secret::Edit`] only while it waits
    /// for input), while it is open.
    pub fn prompt_edit(&mut self) -> Option<Secret<'_>> {
        self.prompt.edit()
    }

    /// What the tray should do with the password prompt's window since the last call.
    pub const fn take_prompt_wish(&mut self) -> WindowWish {
        std::mem::replace(&mut self.prompt_wish, WindowWish::None)
    }

    /// Runs the password prompt's effects (see the module docs).
    fn run_prompt(&mut self, effects: Vec<PromptEffect>) {
        for effect in effects {
            match effect {
                PromptEffect::Show => self.prompt_wish = WindowWish::Show,
                PromptEffect::Close => self.prompt_wish = WindowWish::Close,
                PromptEffect::Probe {
                    probe,
                    profile_id,
                    username,
                } => {
                    let sent = self
                        .worker
                        .as_ref()
                        .is_some_and(|w| w.probe(probe, profile_id, username));
                    if !sent {
                        tracing::error!(event = "settings_worker_gone");
                    }
                }
                PromptEffect::Store {
                    profile_id,
                    username,
                    password,
                } => {
                    let sent = self
                        .worker
                        .as_ref()
                        .is_some_and(|w| w.store_password(profile_id, username, password));
                    if !sent {
                        tracing::error!(event = "settings_worker_gone");
                    }
                }
                PromptEffect::Connect {
                    profile_id,
                    password,
                } => self.prompt_connect(profile_id, password),
            }
        }
    }

    /// Sends the prompt's `Connect` of `id` as a click of the menu model, or tells the prompt
    /// the start was refused.
    fn prompt_connect(&mut self, id: ProfileId, password: ocui_core::credentials::Password) {
        let Some(click) = self.model.begin_prompt_connect(id) else {
            let fx = self.prompt.on_start_refused();
            self.run_prompt(fx);
            return;
        };
        self.prompt.on_click_started(click);
        self.user_step(UserStep::Connect, wall_now());
        if self.connect(id, click, PasswordSource::Typed(password)) {
            self.connect_click = Some((click, id));
        } else {
            self.drive(DriverMsg::UserConnectEnded);
            let effects = self.model.on_connect_outcome(click, ConnectOutcome::Failed);
            debug_assert!(effects.is_empty(), "Failed asks nothing");
            let fx = self
                .prompt
                .on_connect_outcome(click, ConnectOutcome::Failed);
            self.run_prompt(fx);
        }
    }

    /// Opens the password prompt for `id` (an [`Effect::AskPassword`]).
    fn ask_password(&mut self, id: ProfileId, cause: ocui_core::password_prompt::Cause) {
        let Some(profile) = self.profiles.iter().find(|p| p.id() == id).cloned() else {
            tracing::warn!(event = "password_prompt_skipped", profile_id = %id, reason = "unknown_profile");
            return;
        };
        if profile.fields().auth() == Auth::Sso {
            tracing::warn!(event = "password_prompt_skipped", profile_id = %id, reason = "sso");
            return;
        }
        let fx = self.prompt.open(&profile, cause);
        self.run_prompt(fx);
    }

    /// The Settings window's view, while it is open.
    #[must_use]
    pub fn settings_view(&self) -> Option<SettingsView> {
        self.settings.as_ref().map(SettingsState::view)
    }

    /// The Settings window's buffers as the renderer gets them ([`FormEdit`]: a text field is
    /// editable only while the state allows it), while it is open.
    pub fn settings_form(&mut self) -> Option<FormEdit<'_>> {
        self.settings.as_mut().map(SettingsState::edit)
    }

    /// The Settings window's state, while it is open.
    #[must_use]
    pub const fn settings(&self) -> Option<&SettingsState> {
        self.settings.as_ref()
    }

    /// An appearance arrived (task 042): `true` when it differs from the last one (the theme
    /// changes), `false` for the same again. It touches no window state, so an open sheet,
    /// prompt or confirm stays.
    pub fn on_appearance(&mut self, appearance: Appearance) -> bool {
        self.theme.receive(appearance)
    }

    /// The last macOS appearance received (task 042; `Light` before any).
    #[must_use]
    pub const fn appearance(&self) -> Appearance {
        self.theme.current()
    }

    /// Whether the Dock icon shows while an Agent window is open (task 046): the stored
    /// `show_in_dock` of the last app-settings snapshot (on before the first, and while
    /// `settings.toml` is unreadable).
    #[must_use]
    pub const fn show_in_dock(&self) -> bool {
        self.app.settings.show_in_dock()
    }

    /// What the tray should do with the window since the last call.
    pub const fn take_window_wish(&mut self) -> WindowWish {
        std::mem::replace(&mut self.window_wish, WindowWish::None)
    }

    /// `true` once after an `Activate { Menu }` (task 037): the tray opens its popover. The tray
    /// takes it only while its item exists, so a wish made before stays until then.
    pub fn take_menu_wish(&mut self) -> bool {
        matches!(
            std::mem::replace(&mut self.menu_wish, WindowWish::None),
            WindowWish::Show
        )
    }

    fn open_settings(&mut self) {
        if self.settings.is_none() {
            let active = self.model.active_profile();
            let (mut state, effects) = SettingsState::new(self.profiles.clone(), active);
            state.set_cli_command(self.cli_command.clone());
            self.last_active = active;
            self.settings = Some(state);
            self.settings_update(SettingsMsg::App(Box::new(self.app.clone())));
            if let Some(auth) = self.auth {
                self.settings_update(SettingsMsg::Location(auth));
            }
            let status = self.hotkey_status;
            self.settings_update(SettingsMsg::Hotkey(HotkeyMsg::Status(status)));
            self.run_settings(effects);
        } else {
            // Task 021.01: the open window shown again re-reads the login item's status.
            self.settings_update(SettingsMsg::Shown);
        }
        if self.settings.is_some() {
            self.window_wish = WindowWish::Show;
        }
    }

    fn settings_update(&mut self, msg: SettingsMsg) {
        if let Some(state) = self.settings.as_mut() {
            let effects = state.update(msg);
            self.run_settings(effects);
        }
        // Task 045.02: `Edit Profile…`'s selection, once the window takes a `Select`.
        if let Some(p) = self.edit_select
            && self.settings.as_ref().is_some_and(|s| !s.is_busy())
        {
            self.edit_select = None;
            self.settings_update(SettingsMsg::Select(p));
        }
    }

    fn run_settings(&mut self, effects: Vec<SettingsEffect>) {
        for effect in effects {
            match effect {
                SettingsEffect::Run(job) => {
                    let sent = self.worker.as_ref().is_some_and(|w| w.send(*job));
                    if !sent {
                        tracing::error!(event = "settings_worker_gone");
                    }
                }
                SettingsEffect::CloseWindow => {
                    self.settings = None;
                    self.edit_select = None;
                    self.window_wish = WindowWish::Close;
                }
                // Task 046: after a save or a duplicate, the open window comes forward.
                SettingsEffect::FocusWindow => self.window_wish = WindowWish::Show,
                SettingsEffect::ChooseFile => {
                    let chosen = self.desktop.choose_xml_file();
                    self.settings_update(SettingsMsg::Import(ImportMsg::FileChosen(chosen)));
                }
                SettingsEffect::App(job) => {
                    let sent = self.worker.as_ref().is_some_and(|w| w.send_app(job));
                    if !sent {
                        tracing::error!(event = "settings_worker_gone");
                    }
                }
                SettingsEffect::LoginItem(req) => {
                    let sent = self.login_worker.as_ref().is_some_and(|w| w.send(req));
                    if !sent {
                        tracing::error!(event = "login_item_worker_gone");
                    }
                }
                SettingsEffect::RequestLocation => {
                    tracing::info!(event = "location_requested");
                    self.location.request();
                }
                SettingsEffect::ReadCurrentSsid => self.read_current_ssid(),
                SettingsEffect::OpenPrivacySettings => {
                    if !self.location.open_settings() {
                        tracing::warn!(event = "privacy_settings_open_failed");
                    }
                }
                SettingsEffect::TryHotkey(s) => {
                    let result = self.hotkeys.probe(s);
                    if let Err(e) = result {
                        tracing::info!(event = "hotkey_probe_refused", kind = e.kind());
                    }
                    self.settings_update(SettingsMsg::Hotkey(HotkeyMsg::Tried(s, result)));
                }
                SettingsEffect::History(req) => {
                    let sent = self
                        .history
                        .as_ref()
                        .is_some_and(|w| w.send(HistoryJob::Tab(req)));
                    if !sent {
                        tracing::error!(event = "history_worker_gone");
                    }
                }
            }
        }
    }

    /// A job's result: the menu's Profiles first, then the password prompt, then the window,
    /// then (a `Pin` job's result, task 013) the trust flow.
    fn on_settings_done(&mut self, result: JobResult, now: Instant) -> Vec<Effect> {
        let entries = result.list.iter().map(ProfileEntry::of).collect();
        self.model.set_profiles(entries, result.read_only.is_some());
        self.profiles.clone_from(&result.list);
        self.drive(DriverMsg::Profiles(result.list.clone()));
        let fx = self.prompt.on_profiles(&result.list);
        self.run_prompt(fx);
        self.otp.on_profiles(&result.list);
        let pin = match &result.outcome {
            Outcome::Pinned { id, pin } => Some(PinResult::Pinned {
                id: *id,
                pin: pin.clone(),
            }),
            Outcome::PinRefused { id, .. } => Some(PinResult::Refused { id: *id }),
            _ => None,
        };
        self.settings_update(SettingsMsg::Worker(result));
        pin.map_or_else(Vec::new, |r| self.trust_step(TrustInput::PinResult(r), now))
    }

    /// The fingerprint probe of click `click` ended (task 013): the click's outcome reaches the
    /// menu model and the password prompt (`AwaitingTrust` for a pin), then a pin goes to the
    /// trust flow.
    fn on_probe_done(
        &mut self,
        click: ClickId,
        outcome: ProbeOutcome,
        now: Instant,
    ) -> Vec<Effect> {
        let (connect_outcome, pin) = match outcome {
            ProbeOutcome::Pin { id, server, pin } => (
                ConnectOutcome::AwaitingTrust,
                Some(TrustInput::ProbePin { id, server, pin }),
            ),
            ProbeOutcome::Ended(o) => (o, None),
        };
        let mut effects = self.model.on_connect_outcome(click, connect_outcome);
        let fx = self.prompt.on_connect_outcome(click, connect_outcome);
        self.run_prompt(fx);
        if let Some(input) = pin {
            effects.extend(self.trust_step(input, now));
        }
        effects
    }

    /// What the trust window shows, while it is open (task 013).
    #[must_use]
    pub fn trust_view(&self) -> Option<TrustView> {
        self.trust.view()
    }

    /// What the tray should do with the trust window since the last call (task 013).
    pub const fn take_trust_wish(&mut self) -> WindowWish {
        std::mem::replace(&mut self.trust_wish, WindowWish::None)
    }

    /// Feeds the trust flow and runs its effects; returns the menu effects they caused (a
    /// continued connect).
    fn trust_step(&mut self, input: TrustInput, now: Instant) -> Vec<Effect> {
        let request = matches!(
            input,
            TrustInput::ProbePin { .. }
                | TrustInput::State(ocui_core::ipc::TunnelState::Exited {
                    reason: ocui_core::ipc::ExitReason::CertMismatch { .. }
                        | ocui_core::ipc::ExitReason::CertUntrusted { .. },
                    ..
                })
        );
        let was_busy = self.trust.busy();
        let effects = self.trust.step(input, &self.profiles);
        if request && was_busy && effects.is_empty() {
            tracing::info!(event = "trust_request_dropped");
        }
        self.model.set_trust_busy(self.trust.busy());
        let mut menu = Vec::new();
        for effect in effects {
            match effect {
                TrustEffect::StorePin {
                    id,
                    server,
                    expected,
                    pin,
                } => {
                    tracing::info!(event = "pin_requested", profile_id = %id);
                    let job = Job::Pin {
                        id,
                        server,
                        expected,
                        pin,
                    };
                    if !self.worker.as_ref().is_some_and(|w| w.send(job)) {
                        tracing::error!(event = "settings_worker_gone");
                        menu.extend(
                            self.trust_step(TrustInput::PinResult(PinResult::Refused { id }), now),
                        );
                    }
                }
                TrustEffect::Connect(id) => {
                    tracing::info!(event = "trusted_connect", profile_id = %id);
                    menu.extend(self.model.on_click(MenuId::Profile(id), now));
                }
                TrustEffect::Alert { id, name } => {
                    tracing::warn!(event = "server_fingerprint_mismatch", profile_id = %id);
                    let choice = self.desktop.mismatch_alert(&name);
                    let kind = match choice {
                        MismatchChoice::Cancel => "cancel",
                        MismatchChoice::ShowDetails => "show_details",
                    };
                    tracing::info!(event = "mismatch_alert_answer", profile_id = %id, choice = kind);
                    menu.extend(self.trust_step(TrustInput::Alert(choice), now));
                }
                TrustEffect::Notice(n) => self.model.set_notice(n),
            }
        }
        self.model.set_trust_busy(self.trust.busy());
        self.sync_trust_window();
        menu
    }

    /// Asks the tray to show the trust window while the flow has a view, and to close it when the
    /// view goes away.
    fn sync_trust_window(&mut self) {
        let has_view = self.trust.view().is_some();
        if has_view && !self.trust_shown {
            self.trust_wish = WindowWish::Show;
        } else if self.trust_shown {
            self.trust_wish = WindowWish::Close;
        }
        self.trust_shown = has_view;
    }

    /// The stream's kill-switch status (task 032) reaches the menu model.
    fn on_kill_switch(&mut self, status: ocui_core::killswitch::KillSwitchStatus) -> Vec<Effect> {
        self.model.on_kill_switch(status);
        Vec::new()
    }

    fn sync_active(&mut self) {
        let active = self.model.active_profile();
        if active != self.last_active {
            self.last_active = active;
            self.settings_update(SettingsMsg::Active(active));
        }
    }

    fn run(&mut self, effects: Vec<Effect>, now: Instant, wall_now: u64) -> Control {
        let mut queue = std::collections::VecDeque::from(effects);
        while let Some(effect) = queue.pop_front() {
            match effect {
                Effect::Connect(id, click) => {
                    self.user_step(UserStep::Connect, wall_now);
                    let source = PasswordSource::Keychain(Arc::clone(&self.store));
                    if self.connect(id, click, source) {
                        self.connect_click = Some((click, id));
                    } else {
                        self.drive(DriverMsg::UserConnectEnded);
                        queue.extend(self.model.on_connect_outcome(click, ConnectOutcome::Failed));
                    }
                }
                Effect::AskPassword(id, cause) => self.ask_password(id, cause),
                Effect::Disconnect(id, click) => {
                    self.user_step(UserStep::Disconnect, wall_now);
                    queue.extend(self.trust_step(TrustInput::UserDisconnect(id), now));
                    if !self.disconnect(id, click) {
                        self.model.on_disconnect_done(click);
                    }
                }
                Effect::CancelSignIn(click) => {
                    if let Some(slot) = self.sign_in.as_mut().filter(|s| s.click == click)
                        && let Some(cancel) = slot.cancel.take()
                    {
                        tracing::info!(event = "sso_cancel_requested");
                        let _ = cancel.send(());
                    }
                }
                Effect::CancelOtp(id, click) => {
                    if !self.spawn_disconnect(id, click) {
                        self.model.on_disconnect_done(click);
                    }
                }
                Effect::OpenLogs => self.open_logs(),
                Effect::AskQuit => queue.extend(self.ask_quit(now)),
                Effect::WarnQuitTimeout => tracing::warn!(event = "quit_wait_timeout"),
                Effect::CancelReconnect(id) => {
                    tracing::info!(event = "reconnect_cancel_requested", profile_id = %id);
                    self.user_step(UserStep::Cancel, wall_now);
                }
                Effect::CloseUserPrompts => self.close_user_prompts(),
                Effect::KillSwitchOff => {
                    // Task 032: sent on the runtime, never on the UI thread.
                    tracing::info!(event = "kill_switch_off_requested");
                    if let Some(runtime) = &self.runtime {
                        spawn_traced(
                            runtime.handle(),
                            crate::runtime::connect::kill_switch_off_task(self.helper.clone()),
                        );
                    }
                }
                Effect::OpenSettings => self.open_settings(),
                Effect::EditProfile(p) => {
                    // Task 045.02: the Failed card's `Edit Profile…`; a busy window (its Load
                    // or a Keychain status read) takes the `Select` when its job is done.
                    self.edit_select = Some(p);
                    // Both of `open_settings`' paths run `settings_update`, which selects `p`
                    // once the window is not busy.
                    self.open_settings();
                }
                Effect::ShowMenu => self.menu_wish = WindowWish::Show,
                Effect::HelperOp(op) => self.run_helper_op(op),
                Effect::CheckHelper => self.check_helper(),
                Effect::FinishUninstall => {
                    // Task 029.01 (D6): the plan's steps run after the event loop and
                    // `shutdown`; no Quit question (the Helper is gone).
                    tracing::info!(event = "uninstall_quit");
                    self.finish_plan = self.uninstall_plan.take();
                    queue.clear();
                    queue.push_back(Effect::Exit(0));
                }
                Effect::NudgeLink => {
                    self.nudge_tx.send_modify(|n| *n = n.wrapping_add(1));
                }
                Effect::Exit(code) => {
                    // No `Activate` is answered from here on (review r1 F1).
                    self.activate_gate.close();
                    // Quit kills a running sign-in's child first (task 020, plan fix F1).
                    self.close_sign_in();
                    // The open session's record (task 027); `shutdown` drains the worker.
                    let fx = self.tracker.on_quit(now);
                    self.run_tracker(fx, wall_now);
                    self.drive(DriverMsg::Quit);
                    // Quit ends the trust flow: nothing is stored.
                    let _ = self.trust.step(TrustInput::Quit, &self.profiles);
                    self.model.set_trust_busy(false);
                    self.sync_trust_window();
                    // Quit discards unsaved Settings edits without a prompt.
                    if let Some(mut state) = self.settings.take() {
                        let _ = state.on_agent_quit();
                        self.window_wish = WindowWish::Close;
                    }
                    // Quit disarms an automatic answer in flight (task 019).
                    self.auto.on_quit();
                    // Quit drops the code dialog (task 018); the Helper times out at 60 s.
                    if self.otp.profile().is_some() {
                        self.otp.on_quit();
                        self.otp_wish = WindowWish::Close;
                    }
                    // Quit drops the password prompt (and any password it holds).
                    if self.prompt.profile().is_some() {
                        self.prompt.on_quit();
                        self.prompt_wish = WindowWish::Close;
                    }
                    // Task 029.01: Quit drops the uninstall confirmation (nothing runs).
                    if self.uninstall.take().is_some() {
                        self.uninstall_wish = WindowWish::Close;
                    }
                    // Task 036: the control socket this Agent bound goes.
                    self.remove_control_socket();
                    return Control::Exit(code);
                }
            }
        }
        Control::Continue
    }

    /// The Quit question (`Effect::AskQuit`) and the model's effects of its answer. Every answer
    /// but Cancel quits (at once or after the Disconnect wait): the control server stops
    /// answering `Activate` (review r1 F1), and the code dialog, the password prompt (and any
    /// password it holds) and an automatic answer in flight are dropped at once.
    fn ask_quit(&mut self, now: Instant) -> Vec<Effect> {
        let choice = self.desktop.ask_quit();
        if choice != QuitChoice::Cancel {
            self.activate_gate.close();
            self.auto.on_quit();
            if self.otp.profile().is_some() {
                self.otp.on_quit();
                self.otp_wish = WindowWish::Close;
            }
            if self.prompt.profile().is_some() {
                self.prompt.on_quit();
                self.prompt_wish = WindowWish::Close;
            }
        }
        self.model.on_quit_answer(choice, now)
    }

    /// The outcome of a user Connect click (task 015): only the click in the `connect_click`
    /// slot counts (any other click changes nothing). `Sent` leaves the notice to the Tunnel
    /// states; any other outcome tells the driver `UserConnectEnded`, and a table C outcome
    /// (`ocui_core::notify::refused_connect`) posts `Couldn't connect` through the gate.
    fn on_click_outcome(&mut self, click: ClickId, outcome: ConnectOutcome) {
        // The click's outcome ends its sign-in slot (task 020).
        if self.sign_in.as_ref().is_some_and(|s| s.click == click) {
            self.sign_in = None;
        }
        let Some((current, id)) = self.connect_click else {
            return;
        };
        if current != click {
            return;
        }
        self.connect_click = None;
        if outcome == ConnectOutcome::Sent {
            return;
        }
        self.drive(DriverMsg::UserConnectEnded);
        if let Some((reason, text)) = refused_connect(outcome) {
            let event = NoticeEvent::Failed {
                profile_id: id,
                reason,
                text,
            };
            self.post_event(&event);
        }
    }

    /// The Helper asks a code for `profile_id` (task 018): while the Agent is not the active app
    /// the `Code needed for <name>` notice goes to the gate first; then the dialog opens.
    fn on_otp_requested(&mut self, profile_id: ProfileId, label: OtpLabel, now: Instant) {
        if !self.desktop.app_in_front() {
            self.post_event(&NoticeEvent::CodeNeeded { profile_id });
        }
        let profile = self.profiles.iter().find(|p| p.id() == profile_id);
        let fx = self.otp.on_requested(profile_id, profile, label, now);
        self.run_otp(fx, now);
    }

    /// Renders `event` with its Profile's name and hands it to the gate; an event for a Profile
    /// not in the list posts nothing (`render_notice`).
    fn post_event(&mut self, event: &NoticeEvent) {
        if let Some(notice) = render_notice(&self.profiles, event) {
            let fx = self.gate.on_notice(notice);
            self.run_gate(fx);
        }
    }

    /// Runs the notification gate's effects (task 015) on the main thread.
    fn run_gate(&self, effects: Vec<GateEffect>) {
        for effect in effects {
            match effect {
                GateEffect::RequestAuth => {
                    let sink = Arc::clone(&self.sink);
                    self.notifier
                        .request_authorization(Box::new(move |answer: AuthAnswer| {
                            let _ = sink.send(UiMsg::NoticeAuth(answer));
                        }));
                }
                GateEffect::Post(notice) => {
                    tracing::debug!(
                        event = "notice_posted",
                        kind = notice.kind().kind(),
                        profile_id = %notice.profile_id()
                    );
                    self.notifier.post(&notice);
                }
                GateEffect::LogOff(answer) => {
                    tracing::info!(event = "notifications_off", reason = answer.kind());
                }
            }
        }
    }

    /// Sends `msg` to the Reconnect policy driver (never waits; a gone driver drops it).
    fn drive(&self, msg: DriverMsg) {
        let _ = self.driver_tx.send(msg);
    }

    /// A message for the session tracker or the History tab (task 027): a view, a drop
    /// decision, a reading, a tick (a due poll) or a History job's result.
    fn on_history_msg(&mut self, msg: UiMsg, now: Instant, wall_now: u64) {
        let fx = match msg {
            UiMsg::Reconnect(view) => self.tracker.on_view(view),
            UiMsg::DropDecision {
                profile_id,
                at,
                view,
            } => self.tracker.on_decision(profile_id, at, view),
            UiMsg::Counters { token, sample } => {
                self.tracker.on_sample(token, sample.ok().flatten());
                Vec::new()
            }
            UiMsg::Tick => self.tracker.on_tick(now),
            UiMsg::HistoryDone(result) => {
                self.settings_update(SettingsMsg::History(HistoryMsg::Done(*result)));
                Vec::new()
            }
            _ => Vec::new(),
        };
        self.run_tracker(fx, wall_now);
    }

    /// A user step (task 027): [`UserStepMsg::record`] feeds the controller's own tracker, then
    /// the message goes to the driver.
    fn user_step(&mut self, step: UserStep, wall_now: u64) {
        let (msg, fx) = UserStepMsg::record(step, &mut self.tracker);
        self.run_tracker(fx, wall_now);
        self.drive(DriverMsg::User(msg));
    }

    /// Sends the tracker's effects to the history worker (never waits).
    fn run_tracker(&self, effects: Vec<TrackerEffect>, wall_now: u64) {
        for effect in effects {
            let job = match effect {
                TrackerEffect::Write(record) => HistoryJob::Append {
                    record,
                    wall: wall_now,
                },
                TrackerEffect::Read(req) => HistoryJob::Read {
                    token: req.token,
                    ip: req.ip,
                },
            };
            if !self.history.as_ref().is_some_and(|w| w.send(job)) {
                tracing::error!(event = "history_worker_gone");
            }
        }
    }

    /// Spawns the Connect task of click `click` with the password from `source` for a Profile
    /// with a stored pin, or its fingerprint probe for one without (task 013,
    /// `trust_model::route`; `source` is then dropped unread: no Keychain read, the typed
    /// password zeroized); `false` when none was spawned (no runtime, or `id` is not a known
    /// Profile), so the caller applies the click's `Failed` itself.
    fn connect(&mut self, id: ProfileId, click: ClickId, source: PasswordSource) -> bool {
        let (Some(runtime), Some(keeper)) = (&self.runtime, &self.keeper_tx) else {
            return false;
        };
        let Some(profile) = self.profiles.iter().find(|p| p.id() == id).cloned() else {
            return false;
        };
        match route(profile) {
            Route::Connect(pinned) => {
                let f = pinned.profile().fields();
                match connect_kind(f.auth(), f.protocol()) {
                    ConnectKind::Password => {}
                    ConnectKind::Sso => {
                        drop(source);
                        return match SsoProfile::try_from(pinned) {
                            Ok(sso) => self.spawn_sign_in(sso, click),
                            Err(_) => refuse_sso(id),
                        };
                    }
                    ConnectKind::Refused => {
                        drop(source);
                        return refuse_sso(id);
                    }
                }
                tracing::info!(event = "connect_requested", profile_id = %id);
                spawn_traced(
                    runtime.handle(),
                    connect_task(
                        self.helper.clone(),
                        pinned,
                        source,
                        keeper.clone(),
                        ClickResult::new(Arc::clone(&self.sink), click, ResultKind::Connect),
                    ),
                );
            }
            Route::Probe(profile) => {
                drop(source);
                tracing::info!(event = "probe_requested", profile_id = %id);
                spawn_traced(
                    runtime.handle(),
                    probe_task(
                        self.helper.clone(),
                        profile,
                        ClickResult::new(Arc::clone(&self.sink), click, ResultKind::Probe),
                    ),
                );
            }
        }
        true
    }

    /// Spawns the SSO sign-in of click `click` (task 020) into the one sign-in slot; `false`
    /// when none was spawned (no runtime, or a sign-in already runs: `sso_busy`).
    fn spawn_sign_in(&mut self, profile: SsoProfile, click: ClickId) -> bool {
        let (Some(runtime), Some(keeper)) = (&self.runtime, &self.keeper_tx) else {
            return false;
        };
        let id = profile.pinned().profile().id();
        if self.sign_in.is_some() {
            tracing::warn!(event = "sso_busy", profile_id = %id);
            return false;
        }
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        let cell = KillCell::new();
        tracing::info!(event = "sso_requested", profile_id = %id);
        spawn_traced(
            runtime.handle(),
            sso_task(
                SignInDeps {
                    helper: self.helper.clone(),
                    launcher: Arc::clone(&self.launcher),
                    keeper: keeper.clone(),
                    sink: Arc::clone(&self.sink),
                    deadline: self.sso_deadline,
                },
                profile,
                Arc::clone(&cell),
                cancel_rx,
                ClickResult::new(Arc::clone(&self.sink), click, ResultKind::Connect),
            ),
        );
        self.sign_in = Some(SignInSlot {
            click,
            cancel: Some(cancel_tx),
            cell,
        });
        true
    }

    /// `Effect::CloseUserPrompts` (task 036): the password prompt closes as its `Cancel` (the
    /// window's own close when it is past editing), the code dialog and the trust flow close as
    /// at Quit; nothing is stored or sent.
    fn close_user_prompts(&mut self) {
        if self.prompt.profile().is_some() {
            let fx = self.prompt.update(PromptMsg::Cancel);
            self.run_prompt(fx);
            if self.prompt.profile().is_some() {
                self.prompt.on_quit();
            }
            self.prompt_wish = WindowWish::Close;
        }
        if self.otp.profile().is_some() {
            self.otp.on_quit();
            self.otp_wish = WindowWish::Close;
        }
        if self.trust.busy() {
            let _ = self.trust.step(TrustInput::Quit, &self.profiles);
            self.model.set_trust_busy(false);
            self.sync_trust_window();
        }
        tracing::info!(event = "user_prompts_closed");
    }

    /// Closes the running sign-in's [`KillCell`] (its child is killed; no later spawn runs).
    fn close_sign_in(&self) {
        if let Some(slot) = &self.sign_in {
            tracing::info!(event = "sso_closed_on_quit");
            slot.cell.close();
        }
    }

    /// Queues the keeper's `UserDisconnect` and spawns the Disconnect task of click `click`;
    /// `false` when no task was spawned (no runtime), so the caller applies the click's
    /// `DisconnectDone` itself.
    fn disconnect(&mut self, id: ocui_core::profile::ProfileId, click: ClickId) -> bool {
        tracing::info!(event = "disconnect_requested", profile_id = %id);
        if let Some(keeper) = &self.keeper_tx {
            let _ = keeper.send(KeeperMsg::UserDisconnect { profile_id: id });
        }
        self.spawn_disconnect(id, click)
    }

    /// Spawns the Disconnect task of click `click` (no keeper message); `false` when no task was
    /// spawned (no runtime).
    fn spawn_disconnect(&mut self, id: ProfileId, click: ClickId) -> bool {
        tracing::debug!(event = "disconnect_spawned", profile_id = %id);
        let Some(runtime) = &self.runtime else {
            return false;
        };
        let handle = spawn_traced(
            runtime.handle(),
            disconnect_task(
                self.helper.clone(),
                ClickResult::new(Arc::clone(&self.sink), click, ResultKind::Disconnect),
            ),
        );
        self.last_disconnect = Some(handle);
        true
    }

    fn open_logs(&self) {
        let Some(dir) = &self.log_dir else {
            tracing::warn!(event = "view_logs_unavailable");
            return;
        };
        if !self.desktop.open_folder(dir) {
            tracing::warn!(event = "view_logs_failed");
        }
    }

    /// Stops the workers: closes the `Activate` gate and removes the control socket (tasks 036,
    /// 037), stops the system monitors (task 014), ends the subscription, drops the
    /// Settings state and the password prompt (task 012), joins the Settings worker and then the
    /// login-item worker (their queued jobs run first), shuts the runtime down (its tasks are
    /// dropped, with their keeper senders), then drains and joins the cookie keeper, so every queued
    /// cookie delete (the `UserDisconnect` of `Disconnect and Quit`) runs before this returns.
    /// Runs on the main thread at exit; a Keychain prompt raised by a queued delete holds it.
    /// Returns the keeper's state (`None` when its thread panicked). Task 024: the toggle
    /// shortcut is unregistered first.
    pub fn shutdown(mut self) -> Option<KeeperCore> {
        self.activate_gate.close();
        self.remove_control_socket();
        self.close_sign_in();
        // The open session's record (task 027): nothing when `Effect::Exit` already wrote it.
        let fx = self.tracker.on_quit(Instant::now());
        self.run_tracker(fx, wall_now());
        self.monitors.clear();
        // Task 024: the toggle shortcut is unregistered at exit.
        if matches!(self.hotkey_status, HotkeyStatus::Registered(_)) {
            let _ = self.hotkeys.unregister();
            self.hotkey_status = HotkeyStatus::None;
        }
        let _ = self.shutdown_tx.send(true);
        self.settings = None;
        self.prompt.on_quit();
        self.otp.on_quit();
        self.auto.on_quit();
        if let Some(worker) = self.worker.take() {
            let _ = worker.finish();
        }
        if let Some(worker) = self.login_worker.take() {
            let _ = worker.finish();
        }
        if let Some(worker) = self.history.take() {
            let _ = worker.finish();
        }
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
        }
        drop(self.keeper_tx.take());
        self.keeper.take().and_then(CookieKeeper::finish)
    }
}
