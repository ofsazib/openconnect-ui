//! The menu's controller (task 009): owns the view model ([`UiModel`]), runs its effects, and
//! owns the workers (the tokio runtime with the Helper subscription and the Reconnect policy
//! driver, and the cookie keeper).
//!
//! Task 010: every `StateChanged` goes to the Reconnect policy driver (with `first` for the
//! first since start) before the model applies it; a user Connect sends the driver
//! `UserConnect`, a Disconnect `UserDisconnect`, `Cancel reconnect` `Cancel`, and leaving the
//! app `Quit`. Sends to the driver never wait.
//!
//! It runs on the main thread and never blocks: Keychain reads and socket I/O are spawned on the
//! runtime; their results come back as [`UiMsg`]s through the [`UiSink`]. The Quit question and
//! the log folder go through [`Desktop`] (`AppKit` in the app, a fake in tests).
//!
//! It also owns the Settings window's state (task 011): `Settings…` creates it (or asks the tray
//! to focus the open window), its jobs go to the `settings-worker` thread, and each job's result
//! refreshes the menu's Profiles before it reaches the window. Quit drops the state without a
//! prompt. The import sheet's file picker (task 033, `SettingsEffect::ChooseFile`) runs through
//! [`Desktop::choose_xml_file`] on the main thread; its answer goes back to the window as
//! `Import(FileChosen(_))`.
//!
//! Task 014: [`Controller::new`] starts each [`SystemMonitor`] (sleep/wake, network path) with a
//! [`SystemSink`] to the Reconnect policy driver; [`Controller::shutdown`] drops their guards
//! first. A monitor that fails to start is logged (`system_monitor_failed`) and the app runs
//! without it.
//!
//! It also owns the password prompt's state (task 012): an [`Effect::AskPassword`] opens it
//! (or reuses the open one); its `Connect` becomes a click of the menu model
//! ([`UiModel::begin_prompt_connect`]) sent through `connect_task` with the typed password; its
//! Keychain check and its `set` after `Connected` go to the `settings-worker` thread; every
//! Tunnel state, the Helper going down, each click outcome and each Settings result reach it;
//! the menu's Profile items are frozen while it is open; Quit drops it (nothing is stored).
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

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use ocui_core::credentials::CredentialStore;
use ocui_core::ipc::SocketPath;
use ocui_core::launch::{Decision, LaunchRule, Skip};
use ocui_core::login_item::LoginItem;
use ocui_core::password_prompt::{PromptEffect, PromptState, PromptView};
use ocui_core::profile::{Profile, ProfileId};
use ocui_core::reconnect::RandomSource;
use ocui_core::settings_model::{
    AppSnapshot, FormEdit, ImportMsg, JobResult, Secret, SettingsEffect, SettingsMsg, SettingsState,
    SettingsView,
};
use ocui_core::ui_model::{
    ClickId, ConnectOutcome, Effect, MenuId, ProfileEntry, QuitChoice, UiModel, View,
};
use tokio::runtime::Runtime;
use tokio::sync::watch;

use crate::runtime::connect::{
    ClickResult, PasswordSource, ResultKind, connect_task, disconnect_task,
};
use crate::runtime::cookies::{CookieKeeper, KeeperCore, KeeperMsg, KeeperSender};
use crate::runtime::helper_client::{TokioSleeper, subscribe_loop};
use crate::runtime::login_item_worker::LoginItemWorker;
use crate::runtime::reconnect::{Clock, DriverDeps, DriverMsg, DriverSender, reconnect_driver};
use crate::runtime::settings_worker::{ProfileRepo, SettingsRepo, SettingsWorker};
use crate::runtime::system::{MonitorGuard, SystemMonitor, SystemSink};
use crate::runtime::{UiMsg, UiSink, spawn_traced};

/// How long [`Controller::shutdown`] lets the runtime's tasks finish.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(1);

/// The OS side of the menu that must run on the main thread.
pub trait Desktop {
    /// Asks the Quit question and returns the answer.
    fn ask_quit(&self) -> QuitChoice;
    /// Opens `dir` in Finder; `false` when it could not.
    fn open_folder(&self, dir: &Path) -> bool;
    /// Asks for one `.xml` file to import (modal); `None` when cancelled.
    fn choose_xml_file(&self) -> Option<PathBuf>;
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
    /// The Helper socket.
    pub socket: SocketPath,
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
}

/// The menu's controller. See the module docs.
pub struct Controller {
    model: UiModel,
    profiles: Vec<Profile>,
    runtime: Option<Runtime>,
    socket: SocketPath,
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
    last_active: Option<ProfileId>,
    app: AppSnapshot,
    launch: LaunchRule,
    monitors: Vec<Box<dyn MonitorGuard>>,
    prompt: PromptState,
    prompt_wish: WindowWish,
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
        let sleeper = TokioSleeper {
            shutdown: shutdown_rx,
            unit: deps.backoff_unit,
        };
        spawn_traced(
            runtime.handle(),
            subscribe_loop(
                deps.socket.clone(),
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
                    socket: deps.socket.clone(),
                    profiles: deps.profiles.clone(),
                    store: Arc::clone(&deps.store),
                    sink: Arc::clone(&deps.sink),
                    clock: deps.clock,
                    random: deps.random,
                    marker_dir: deps.marker_dir,
                    suspend_wait: deps.suspend_wait,
                },
                driver_rx,
                driver_tx.clone(),
            ),
        );
        let mut monitors = Vec::new();
        for monitor in deps.monitors {
            match monitor.start(SystemSink::new(driver_tx.clone())) {
                Ok(guard) => monitors.push(guard),
                Err(e) => tracing::warn!(
                    event = "system_monitor_failed",
                    monitor = monitor.name(),
                    error = %e
                ),
            }
        }
        let entries = deps.profiles.iter().map(ProfileEntry::of).collect();
        let mut model = UiModel::new(entries, deps.profiles_unreadable, deps.now);
        model.set_default(deps.app_settings.settings.default_profile());
        let (launch, skip) = LaunchRule::new(
            deps.app_settings.settings,
            deps.profiles.iter().map(Profile::id),
            deps.now,
        );
        if let Some(skip) = skip {
            log_skip(skip);
        }
        Ok(Self {
            model,
            profiles: deps.profiles,
            runtime: Some(runtime),
            socket: deps.socket,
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
            last_active: None,
            app: deps.app_settings,
            launch,
            monitors,
            prompt: PromptState::new(),
            prompt_wish: WindowWish::None,
        })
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
        [self.model.next_deadline(now), launch]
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

    /// Applies `msg` and runs its effects; never blocks (the Quit question is modal).
    pub fn handle(&mut self, msg: UiMsg, now: Instant, wall_now: u64) -> Control {
        let _ = Self::launch_decided(self.launch.on_tick(now));
        let effects = match msg {
            UiMsg::Menu(id) => match MenuId::parse(&id) {
                Some(id) => self.model.on_click(id, now),
                None => Vec::new(),
            },
            UiMsg::State(state) => {
                let first = !self.seen_state;
                self.seen_state = true;
                if first {
                    let _ = Self::launch_decided(self.launch.on_first_state(&state, now));
                }
                self.drive(DriverMsg::State {
                    state: state.clone(),
                    first,
                });
                let fx = self.prompt.on_state(&state);
                self.run_prompt(fx);
                self.model.on_state(state, now, wall_now)
            }
            UiMsg::Reconnect(view) => self.model.on_reconnect(view),
            UiMsg::HelperDown => {
                self.model.on_helper_down();
                let fx = self.prompt.on_helper_down();
                self.run_prompt(fx);
                Vec::new()
            }
            UiMsg::ConnectOutcome(click, outcome) => {
                let effects = self.model.on_connect_outcome(click, outcome);
                let fx = self.prompt.on_connect_outcome(click, outcome);
                self.run_prompt(fx);
                effects
            }
            UiMsg::DisconnectDone(click) => {
                self.model.on_disconnect_done(click);
                Vec::new()
            }
            UiMsg::Tick => self.model.on_tick(now),
            UiMsg::Settings(msg) => {
                self.settings_update(msg);
                Vec::new()
            }
            UiMsg::SettingsDone(result) => {
                self.on_settings_done(*result);
                Vec::new()
            }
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
            UiMsg::FirstStateTaken { policy_active } => {
                match Self::launch_decided(self.launch.on_policy(policy_active)) {
                    Some(p) => self.launch_connect(p, now),
                    None => Vec::new(),
                }
            }
            UiMsg::AppSettingsDone(snapshot) => {
                self.model.set_default(snapshot.settings.default_profile());
                self.app = (*snapshot).clone();
                self.settings_update(SettingsMsg::App(snapshot));
                Vec::new()
            }
        };
        let control = self.run(effects, now);
        if control == Control::Continue {
            self.sync_active();
        }
        self.model.set_prompt_open(self.prompt.profile());
        control
    }

    /// The password prompt's window could not be opened (task 012): the prompt closes, nothing
    /// is sent or stored, and the menu's Profile items are enabled again.
    pub fn prompt_window_failed(&mut self) {
        let fx = self.prompt.on_window_failed();
        self.run_prompt(fx);
        self.prompt_wish = WindowWish::None;
        self.model.set_prompt_open(self.prompt.profile());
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
        self.drive(DriverMsg::UserConnect);
        if !self.spawn_connect(id, click, PasswordSource::Typed(password)) {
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

    /// What the tray should do with the window since the last call.
    pub const fn take_window_wish(&mut self) -> WindowWish {
        std::mem::replace(&mut self.window_wish, WindowWish::None)
    }

    fn open_settings(&mut self) {
        if self.settings.is_none() {
            let active = self.model.active_profile();
            let (state, effects) = SettingsState::new(self.profiles.clone(), active);
            self.last_active = active;
            self.settings = Some(state);
            self.settings_update(SettingsMsg::App(Box::new(self.app.clone())));
            self.run_settings(effects);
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
                    self.window_wish = WindowWish::Close;
                }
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
            }
        }
    }

    /// A job's result: the menu's Profiles first, then the password prompt, then the window.
    fn on_settings_done(&mut self, result: JobResult) {
        let entries = result.list.iter().map(ProfileEntry::of).collect();
        self.model.set_profiles(entries, result.read_only.is_some());
        self.profiles.clone_from(&result.list);
        self.drive(DriverMsg::Profiles(result.list.clone()));
        let fx = self.prompt.on_profiles(&result.list);
        self.run_prompt(fx);
        self.settings_update(SettingsMsg::Worker(result));
    }

    fn sync_active(&mut self) {
        let active = self.model.active_profile();
        if active != self.last_active {
            self.last_active = active;
            self.settings_update(SettingsMsg::Active(active));
        }
    }

    fn run(&mut self, effects: Vec<Effect>, now: Instant) -> Control {
        let mut queue = std::collections::VecDeque::from(effects);
        while let Some(effect) = queue.pop_front() {
            match effect {
                Effect::Connect(id, click) => {
                    self.drive(DriverMsg::UserConnect);
                    let source = PasswordSource::Keychain(Arc::clone(&self.store));
                    if !self.spawn_connect(id, click, source) {
                        queue.extend(self.model.on_connect_outcome(click, ConnectOutcome::Failed));
                    }
                }
                Effect::AskPassword(id, cause) => self.ask_password(id, cause),
                Effect::Disconnect(id, click) => {
                    self.drive(DriverMsg::UserDisconnect);
                    if !self.disconnect(id, click) {
                        self.model.on_disconnect_done(click);
                    }
                }
                Effect::OpenLogs => self.open_logs(),
                Effect::AskQuit => {
                    let choice = self.desktop.ask_quit();
                    // Leaving drops the password prompt (and any password it holds) at once.
                    if choice != QuitChoice::Cancel && self.prompt.profile().is_some() {
                        self.prompt.on_quit();
                        self.prompt_wish = WindowWish::Close;
                    }
                    queue.extend(self.model.on_quit_answer(choice, now));
                }
                Effect::WarnQuitTimeout => tracing::warn!(event = "quit_wait_timeout"),
                Effect::CancelReconnect(id) => {
                    tracing::info!(event = "reconnect_cancel_requested", profile_id = %id);
                    self.drive(DriverMsg::Cancel);
                }
                Effect::OpenSettings => self.open_settings(),
                Effect::Exit(code) => {
                    self.drive(DriverMsg::Quit);
                    // Quit discards unsaved Settings edits without a prompt.
                    if let Some(mut state) = self.settings.take() {
                        let _ = state.on_agent_quit();
                        self.window_wish = WindowWish::Close;
                    }
                    // Quit drops the password prompt (and any password it holds).
                    if self.prompt.profile().is_some() {
                        self.prompt.on_quit();
                        self.prompt_wish = WindowWish::Close;
                    }
                    return Control::Exit(code);
                }
            }
        }
        Control::Continue
    }

    /// Sends `msg` to the Reconnect policy driver (never waits; a gone driver drops it).
    fn drive(&self, msg: DriverMsg) {
        let _ = self.driver_tx.send(msg);
    }

    /// Spawns the Connect task of click `click` with the password from `source`; `false` when
    /// none was spawned (no runtime, or `id` is not a known Profile), so the caller applies the
    /// click's `Failed` itself.
    fn spawn_connect(&self, id: ProfileId, click: ClickId, source: PasswordSource) -> bool {
        let (Some(runtime), Some(keeper)) = (&self.runtime, &self.keeper_tx) else {
            return false;
        };
        let Some(profile) = self.profiles.iter().find(|p| p.id() == id).cloned() else {
            return false;
        };
        tracing::info!(event = "connect_requested", profile_id = %id);
        spawn_traced(
            runtime.handle(),
            connect_task(
                self.socket.clone(),
                profile,
                source,
                keeper.clone(),
                ClickResult::new(Arc::clone(&self.sink), click, ResultKind::Connect),
            ),
        );
        true
    }

    /// Queues the keeper's `UserDisconnect` and spawns the Disconnect task of click `click`;
    /// `false` when no task was spawned (no runtime), so the caller applies the click's
    /// `DisconnectDone` itself.
    fn disconnect(&self, id: ocui_core::profile::ProfileId, click: ClickId) -> bool {
        tracing::info!(event = "disconnect_requested", profile_id = %id);
        if let Some(keeper) = &self.keeper_tx {
            let _ = keeper.send(KeeperMsg::UserDisconnect { profile_id: id });
        }
        let Some(runtime) = &self.runtime else {
            return false;
        };
        spawn_traced(
            runtime.handle(),
            disconnect_task(
                self.socket.clone(),
                ClickResult::new(Arc::clone(&self.sink), click, ResultKind::Disconnect),
            ),
        );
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

    /// Stops the workers: stops the system monitors (task 014), ends the subscription, drops the
    /// Settings state and the password prompt (task 012), joins the Settings worker and then the
    /// login-item worker (their queued jobs run first), shuts the runtime down (its tasks are
    /// dropped, with their keeper senders), then drains and joins the cookie keeper, so every queued
    /// cookie delete (the `UserDisconnect` of `Disconnect and Quit`) runs before this returns.
    /// Runs on the main thread at exit; a Keychain prompt raised by a queued delete holds it.
    /// Returns the keeper's state (`None` when its thread panicked).
    pub fn shutdown(mut self) -> Option<KeeperCore> {
        self.monitors.clear();
        let _ = self.shutdown_tx.send(true);
        self.settings = None;
        self.prompt.on_quit();
        if let Some(worker) = self.worker.take() {
            let _ = worker.finish();
        }
        if let Some(worker) = self.login_worker.take() {
            let _ = worker.finish();
        }
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
        }
        drop(self.keeper_tx.take());
        self.keeper.take().and_then(CookieKeeper::finish)
    }
}
