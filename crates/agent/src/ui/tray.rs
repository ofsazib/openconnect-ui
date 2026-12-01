//! The menu-bar item. Runs on the main thread: the event loop starts first; the tray item is
//! created the first time the controller says it is due (the Helper's first answer, or 5 s after
//! start), then re-rendered from the controller's view after every message: a status-only change
//! sets the status item's text, any other change replaces the menu, an icon change replaces the
//! icon.
//!
//! The Settings window (task 011) is an egui window on this same loop: made when the controller
//! asks for it (`Settings…`), focused when asked again, dropped when the controller closes it or
//! the app quits; its window events are fed to egui and each frame's messages go back to the
//! controller.
//!
//! The password prompt (task 012) is a second egui window on the same loop, in one slot (so at
//! most one exists), made, focused and dropped the same way; its title follows the view.
//!
//! The one-time code dialog (task 018) is a third egui window in its own slot, handled like the
//! password prompt; it is redrawn when its countdown text changes.
//!
//! The trust window (task 013) is another egui window (one instance), opened, focused and
//! dropped by the controller's trust wish; its title is the view's (`Trust this server?` /
//! `Server identity changed`), its close button sends `TrustMsg::CloseRequested`. Window and
//! AccessKit events are routed to the window whose id they carry.
//!
//! The global hotkey (task 024): `run` installs the hotkey handler next to the menu event
//! handler; its closure ([`hotkey_forwarder`]) only sends `UiMsg::HotkeyPressed` through the
//! proxy. While the controller's Settings recorder records, the Settings window's
//! `KeyboardInput` events are not passed to egui: each press (not a repeat) becomes
//! `Hotkey(Key(_))` through `keys::record_input`, with the modifiers tracked from
//! `ModifiersChanged`. The menu item the view's `hint` names gets the shortcut as its muda
//! accelerator.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::runtime::link::HelperEndpoint;
use anyhow::{Context, Result};
use ocui_core::profile::Profile;
use ocui_core::ui_model::{ItemSpec, MenuId, View};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::WindowId;

use super::controller::{Control, Controller, ControllerDeps, WindowWish, wall_now};
use super::icon::icon_rgba;
use super::{otp_view, prompt_view, settings_view, trust_view};
use crate::platform::egui_window::EguiWindow;
use crate::runtime::helper_client::FIRST_EVENT_DEADLINE;
use crate::runtime::{UiMsg, UiSink};
use crate::ui::theme;
use ocui_core::otp_prompt::OtpMsg;
use ocui_core::password_prompt::PromptMsg;
use ocui_core::settings_model::{HotkeyMsg, SettingsMsg};
use ocui_core::trust_model::TrustMsg;

/// Events forwarded into the event loop (closed list).
#[derive(Debug)]
pub enum UserEvent {
    /// A menu item with this id was chosen.
    Menu(String),
    /// A worker's message.
    Ui(UiMsg),
    /// An AccessKit event of the Settings window (task 011), the password prompt (task 012) or
    /// the trust window (task 013).
    AccessKit(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        Self::AccessKit(e)
    }
}

/// What [`run`] needs.
pub struct TrayOptions {
    /// The Helper endpoint.
    pub helper: HelperEndpoint,
    /// The Profiles read at start.
    pub profiles: Vec<Profile>,
    /// `true` when they could not be read.
    pub profiles_unreadable: bool,
    /// The Profile store for the Settings window's worker.
    pub profile_repo: Box<dyn crate::runtime::settings_worker::ProfileRepo>,
    /// The app settings read at start (task 022).
    pub app_settings: ocui_core::settings_model::AppSnapshot,
    /// The app settings store for the Settings window's worker (task 022).
    pub settings_repo: Box<dyn crate::runtime::settings_worker::SettingsRepo>,
    /// The log folder `View logs` opens.
    pub log_dir: Option<PathBuf>,
    /// The directory of the Reconnect policy's cancelled-drop marker (the Profile directory);
    /// `None` without a usable home.
    pub marker_dir: Option<PathBuf>,
    /// Test-only: quit through the menu-event path once the item exists.
    pub self_test_quit: bool,
    /// `make perf` (`--perf-quit-after-secs`): quit through the menu-event path this long after
    /// start.
    pub quit_after: Option<std::time::Duration>,
    /// `--settings` (task 037): brought forward at start through `UiMsg::Activate`.
    pub start_activation: Option<ocui_core::control::ActivateTarget>,
}

/// `true` when the `--perf-quit-after-secs` deadline is set and `now` has reached it.
#[must_use]
pub fn quit_due(quit_at: Option<Instant>, now: Instant) -> bool {
    quit_at.is_some_and(|at| now >= at)
}

/// `label` as muda's text: muda strips a single `&` (a mnemonic marker) on macOS and writes `&&`
/// as `&`, so every `&` is doubled.
#[must_use]
pub fn muda_text(label: &str) -> String {
    label.replace('&', "&&")
}

struct ProxySink(Mutex<EventLoopProxy<UserEvent>>);

impl UiSink for ProxySink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0
            .lock()
            .is_ok_and(|p| p.send_event(UserEvent::Ui(msg)).is_ok())
    }
}

struct Shown {
    view: View,
    status: Option<MenuItem>,
    traffic: Option<MenuItem>,
}

struct TrayApp {
    controller: Option<Controller>,
    tray: Option<TrayIcon>,
    shown: Option<Shown>,
    proxy: EventLoopProxy<UserEvent>,
    self_test_quit: bool,
    quit_at: Option<Instant>,
    exit_code: u8,
    settings_window: Option<EguiWindow>,
    prompt_window: Option<(EguiWindow, String)>,
    trust_window: Option<EguiWindow>,
    otp_window: Option<(EguiWindow, String)>,
    otp_countdown: String,
    key_mods: ModifiersState,
    reopen: Option<crate::platform::ReopenGuard>,
}

/// The message a Settings window event makes for the controller, besides egui's own input
/// (task 042): `ThemeChanged` → `UiMsg::Appearance`; every other event → none.
#[must_use]
pub fn settings_event_msg(event: &WindowEvent) -> Option<UiMsg> {
    crate::platform::egui_window::appearance_change(event).map(UiMsg::Appearance)
}

/// Whether a message may change what the windows show, so the open windows are redrawn: every
/// message except `Tick` (a tick changes nothing the window shows).
#[must_use]
pub fn redraws(msg: &UiMsg) -> bool {
    msg != &UiMsg::Tick
}

/// The Settings window's attributes: title, about 780×520, resizable, with a minimum size.
#[must_use]
pub fn settings_window_attributes() -> winit::window::WindowAttributes {
    let [w, h] = settings_view::SIZE;
    let [mw, mh] = settings_view::MIN_SIZE;
    winit::window::WindowAttributes::default()
        .with_title(settings_view::TITLE)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_min_inner_size(winit::dpi::LogicalSize::new(f64::from(mw), f64::from(mh)))
        .with_resizable(true)
}

/// The password prompt's attributes: `title`, 380×200, not resizable, always on top (task 012).
#[must_use]
pub fn prompt_window_attributes(title: &str) -> winit::window::WindowAttributes {
    let [w, h] = prompt_view::SIZE;
    winit::window::WindowAttributes::default()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false)
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
}

/// The trust window's attributes: the view's title, about 560×280, not resizable (task 013).
#[must_use]
pub fn trust_window_attributes(title: &str) -> winit::window::WindowAttributes {
    let [w, h] = trust_view::SIZE;
    winit::window::WindowAttributes::default()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false)
}

/// The code dialog's attributes: `title`, 380×200, not resizable, always on top (task 018).
#[must_use]
pub fn otp_window_attributes(title: &str) -> winit::window::WindowAttributes {
    let [w, h] = otp_view::SIZE;
    winit::window::WindowAttributes::default()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false)
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
}

/// The hotkey handler's closure (task 024): sends one `UiMsg::HotkeyPressed` to `sink` and
/// returns; it runs on the main thread (Carbon's callback) and does nothing else.
pub fn hotkey_forwarder(sink: Arc<dyn UiSink>) -> impl Fn() + Send + Sync + 'static {
    move || {
        let _ = sink.send(UiMsg::HotkeyPressed);
    }
}

/// The reopen handler's body (task 037): sends one `UiMsg::Activate(Menu)` to `sink` and
/// returns; it runs on the main thread (`AppKit` delivers the Apple event there).
pub fn reopen_forwarded(sink: &dyn UiSink) {
    let _ = sink.send(UiMsg::Activate(ocui_core::control::ActivateTarget::Menu));
}

/// The menu of `view`, with the handles of its status and traffic items (their labels change in
/// place). The item [`View::hint`] names gets the shortcut as its key equivalent (task 024).
fn build_menu(view: &View) -> Result<(Menu, Option<MenuItem>, Option<MenuItem>)> {
    let menu = Menu::new();
    let mut status = None;
    let mut traffic = None;
    for item in &view.items {
        let accel = |id: &MenuId| {
            view.hint
                .filter(|(hint_id, _)| hint_id == id)
                .map(|(_, s)| crate::keys::accelerator_of(s))
        };
        match item {
            ItemSpec::Separator => menu.append(&PredefinedMenuItem::separator()),
            ItemSpec::Item {
                id,
                label,
                enabled,
                checked: true,
            } => menu.append(&CheckMenuItem::with_id(
                id.to_string(),
                muda_text(label),
                *enabled,
                true,
                accel(id),
            )),
            ItemSpec::Item {
                id,
                label,
                enabled,
                checked: false,
            } => {
                let mi = MenuItem::with_id(id.to_string(), muda_text(label), *enabled, accel(id));
                let r = menu.append(&mi);
                if *id == MenuId::Status {
                    status = Some(mi);
                } else if *id == MenuId::Traffic {
                    traffic = Some(mi);
                }
                r
            }
        }
        .context("cannot add a menu item")?;
    }
    Ok((menu, status, traffic))
}

fn icon_of(view: &View) -> Result<Icon> {
    let (rgba, width, height) = icon_rgba(view.icon, view.frame);
    Icon::from_rgba(rgba, width, height).context("cannot build the tray icon")
}

impl TrayApp {
    fn finish(&mut self, event_loop: &ActiveEventLoop, code: u8) {
        self.exit_code = code;
        self.settings_window = None;
        self.prompt_window = None;
        self.trust_window = None;
        self.otp_window = None;
        self.tray = None;
        self.shown = None;
        self.reopen = None;
        if let Some(controller) = self.controller.take() {
            let _ = controller.shutdown();
        }
        event_loop.exit();
    }

    fn dispatch(&mut self, event_loop: &ActiveEventLoop, msg: UiMsg) {
        let now = Instant::now();
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        let redraw = redraws(&msg);
        match controller.handle(msg, now, wall_now()) {
            Control::Exit(code) => self.finish(event_loop, code),
            Control::Continue => {
                self.apply_window_wish(event_loop, redraw);
                if let Err(e) = self.render(now) {
                    tracing::error!(event = "tray_failed", error = %e);
                    self.finish(event_loop, 1);
                    return;
                }
                self.apply_menu_wish();
            }
        }
    }

    /// Opens, focuses or drops the Settings window as the controller asked; with `redraw`, a
    /// window still open is redrawn (the state may have changed).
    fn apply_window_wish(&mut self, event_loop: &ActiveEventLoop, redraw: bool) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        match controller.take_window_wish() {
            WindowWish::None => {}
            WindowWish::Close => self.settings_window = None,
            WindowWish::Show => match &self.settings_window {
                Some(w) => w.focus(),
                None => {
                    match EguiWindow::open(
                        event_loop,
                        settings_window_attributes(),
                        self.proxy.clone(),
                    ) {
                        Ok(w) => {
                            // Task 042: the theme, and the appearance the window opens in.
                            theme::install(w.egui_ctx());
                            controller.on_appearance(w.appearance());
                            self.settings_window = Some(w);
                        }
                        Err(e) => {
                            tracing::error!(event = "settings_window_failed", reason = %e);
                        }
                    }
                }
            },
        }
        if redraw && let Some(w) = &self.settings_window {
            w.request_redraw();
        }
        self.apply_prompt_wish(event_loop, redraw);
        self.apply_trust_wish(event_loop, redraw);
        self.apply_otp_wish(event_loop, redraw);
    }

    /// Opens, focuses or drops the password prompt's window as the controller asked; keeps its
    /// title in step with the view; with `redraw`, an open window is redrawn.
    fn apply_prompt_wish(&mut self, event_loop: &ActiveEventLoop, redraw: bool) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        let title = controller.prompt_view().map(|v| v.title);
        match controller.take_prompt_wish() {
            WindowWish::None => {}
            WindowWish::Close => self.prompt_window = None,
            WindowWish::Show => match (&self.prompt_window, &title) {
                (Some((w, _)), _) => w.focus(),
                (None, Some(t)) => {
                    match EguiWindow::open(
                        event_loop,
                        prompt_window_attributes(t),
                        self.proxy.clone(),
                    ) {
                        Ok(w) => self.prompt_window = Some((w, t.clone())),
                        Err(e) => {
                            tracing::error!(event = "password_prompt_window_failed", reason = %e);
                            // No window to answer: close the prompt so the menu is usable again.
                            controller.prompt_window_failed();
                        }
                    }
                }
                (None, None) => {}
            },
        }
        if let (Some((w, shown)), Some(t)) = (&mut self.prompt_window, title)
            && *shown != t
        {
            w.set_title(&t);
            *shown = t;
        }
        if redraw && let Some((w, _)) = &self.prompt_window {
            w.request_redraw();
        }
    }

    /// Opens, focuses or drops the code dialog's window as the controller asked (task 018); keeps
    /// its title in step with the view; with `redraw`, an open window is redrawn.
    fn apply_otp_wish(&mut self, event_loop: &ActiveEventLoop, redraw: bool) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        let now = Instant::now();
        let view = controller.otp_view(now);
        // The countdown changes on a Tick too: redraw when its text changed.
        let countdown = view
            .as_ref()
            .map_or_else(String::new, |v| v.countdown.clone());
        let redraw = redraw || countdown != self.otp_countdown;
        self.otp_countdown = countdown;
        let title = view.map(|v| v.title);
        match controller.take_otp_wish() {
            WindowWish::None => {}
            WindowWish::Close => self.otp_window = None,
            WindowWish::Show => match (&self.otp_window, &title) {
                (Some((w, _)), _) => w.focus(),
                (None, Some(t)) => {
                    match EguiWindow::open(event_loop, otp_window_attributes(t), self.proxy.clone())
                    {
                        Ok(w) => self.otp_window = Some((w, t.clone())),
                        Err(e) => {
                            tracing::error!(event = "otp_prompt_window_failed", reason = %e);
                            // No window to answer: cancel the code, so nothing waits on it.
                            controller.otp_window_failed(now);
                        }
                    }
                }
                (None, None) => {}
            },
        }
        if let (Some((w, shown)), Some(t)) = (&mut self.otp_window, title)
            && *shown != t
        {
            w.set_title(&t);
            *shown = t;
        }
        if redraw && let Some((w, _)) = &self.otp_window {
            w.request_redraw();
        }
    }

    /// Draws one code dialog frame and sends its messages to the controller (task 018).
    fn draw_otp(&mut self, event_loop: &ActiveEventLoop) {
        let (Some((window, _)), Some(controller)) = (&mut self.otp_window, &mut self.controller)
        else {
            return;
        };
        let Some(view) = controller.otp_view(Instant::now()) else {
            self.otp_window = None;
            return;
        };
        let mut msgs = Vec::new();
        window.frame(|ui| {
            msgs = otp_view::draw(ui, &view, controller.otp_edit());
        });
        for msg in msgs {
            self.dispatch(event_loop, UiMsg::Otp(msg));
        }
    }

    /// Opens, focuses or drops the trust window as the controller asked (task 013).
    fn apply_trust_wish(&mut self, event_loop: &ActiveEventLoop, redraw: bool) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        let title = controller.trust_view().map(|v| v.title());
        match (controller.take_trust_wish(), title) {
            (WindowWish::None, _) => {}
            (WindowWish::Close, _) | (WindowWish::Show, None) => self.trust_window = None,
            (WindowWish::Show, Some(title)) => {
                // A new view (first use, or the replace view after the alert): a fresh window.
                self.trust_window = None;
                match EguiWindow::open(
                    event_loop,
                    trust_window_attributes(title),
                    self.proxy.clone(),
                ) {
                    Ok(w) => self.trust_window = Some(w),
                    Err(e) => tracing::error!(event = "trust_window_failed", reason = %e),
                }
            }
        }
        if redraw && let Some(w) = &self.trust_window {
            w.request_redraw();
        }
    }

    /// Draws one password prompt frame and sends its messages to the controller.
    fn draw_prompt(&mut self, event_loop: &ActiveEventLoop) {
        let (Some((window, _)), Some(controller)) = (&mut self.prompt_window, &mut self.controller)
        else {
            return;
        };
        let Some(view) = controller.prompt_view() else {
            self.prompt_window = None;
            return;
        };
        let mut msgs = Vec::new();
        window.frame(|ui| {
            msgs = prompt_view::draw(ui, &view, controller.prompt_edit());
        });
        for msg in msgs {
            self.dispatch(event_loop, UiMsg::Prompt(msg));
        }
    }

    /// Draws one trust window frame and sends its messages to the controller.
    fn draw_trust(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(controller)) = (&mut self.trust_window, &mut self.controller)
        else {
            return;
        };
        let Some(view) = controller.trust_view() else {
            self.trust_window = None;
            return;
        };
        let mut msgs = Vec::new();
        window.frame(|ui| msgs = trust_view::draw(ui, &view));
        for msg in msgs {
            self.dispatch(event_loop, UiMsg::Trust(msg));
        }
    }

    /// Draws one Settings frame and sends its messages to the controller.
    fn draw_settings(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(controller)) = (&mut self.settings_window, &mut self.controller)
        else {
            return;
        };
        let Some(view) = controller.settings_view() else {
            self.settings_window = None;
            return;
        };
        let helper_row = controller.helper_row();
        let mut msgs = Vec::new();
        let mut helper_op = None;
        // Task 042: the last appearance received, before the frame starts (egui copies the
        // style into the frame's root `Ui`).
        let _ = theme::apply(window.egui_ctx(), controller.appearance());
        window.frame(|ui| {
            if let Some(row) = &helper_row {
                helper_op = settings_view::helper_row(ui, row);
            }
            if let Some(form) = controller.settings_form() {
                msgs = settings_view::draw(ui, &view, form);
            }
        });
        if let Some(op) = helper_op {
            self.dispatch(event_loop, UiMsg::HelperRequest(op));
        }
        for msg in msgs {
            self.dispatch(event_loop, UiMsg::Settings(msg));
        }
    }

    /// Opens the tray menu when the controller asked (task 037) and the item exists; a wish made
    /// before the item exists stays with the controller until then.
    fn apply_menu_wish(&mut self) {
        let (Some(tray), Some(controller)) = (&self.tray, self.controller.as_mut()) else {
            return;
        };
        if controller.take_menu_wish() {
            tray.show_menu();
        }
    }

    fn render(&mut self, now: Instant) -> Result<()> {
        let Some(controller) = &self.controller else {
            return Ok(());
        };
        if !controller.tray_due(now) {
            return Ok(());
        }
        let view = controller.view(now);
        let Some(tray) = &self.tray else {
            let (menu, status, traffic) = build_menu(&view)?;
            let tray = TrayIconBuilder::new()
                .with_icon_templated(icon_of(&view)?)
                .with_tooltip("OpenConnect UI")
                .with_menu(Box::new(menu))
                .build()
                .context("cannot create the menu-bar item")?;
            self.tray = Some(tray);
            self.shown = Some(Shown {
                view,
                status,
                traffic,
            });
            if self.self_test_quit {
                let mut out = std::io::stdout().lock();
                let _ = writeln!(out, "tray-ready").and_then(|()| out.flush());
                // Through the same path a click on "Quit" takes.
                let _ = self
                    .proxy
                    .send_event(UserEvent::Menu(MenuId::Quit.to_string()));
            }
            return Ok(());
        };
        let Some(shown) = &mut self.shown else {
            return Ok(());
        };
        if (shown.view.icon, shown.view.frame) != (view.icon, view.frame) {
            tray.set_icon_templated(Some(icon_of(&view)?))
                .context("cannot set the tray icon")?;
        }
        if shown.view.same_structure(&view) {
            if shown.view.status != view.status
                && let Some(status) = &shown.status
            {
                status.set_text(muda_text(&view.status));
            }
            if let (Some(item), Some((_, _, label))) = (&shown.traffic, view.item(MenuId::Traffic))
                && shown.view.item(MenuId::Traffic).map(|(_, _, l)| l) != Some(label)
            {
                item.set_text(muda_text(label));
            }
        } else {
            let (menu, status, traffic) = build_menu(&view)?;
            tray.set_menu(Some(Box::new(menu)));
            shown.status = status;
            shown.traffic = traffic;
        }
        shown.view = view;
        Ok(())
    }
}

impl ApplicationHandler<UserEvent> for TrayApp {
    /// Task 037: once the loop runs (after `AppKit`'s `finishLaunching`), the reopen Apple
    /// event handler is installed, so a reopen of the running app opens the menu.
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        if self.reopen.is_some() {
            return;
        }
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            self.reopen = Some(crate::platform::install_reopen_handler(
                mtm,
                Arc::new(ProxySink(Mutex::new(self.proxy.clone()))),
            ));
        } else {
            tracing::warn!(event = "reopen_handler_unavailable");
        }
    }

    /// The loop ends (task 027). At logout, restart or shutdown `AppKit` asks the app to quit;
    /// winit runs this from `applicationWillTerminate:`, after which `AppKit` ends the process.
    /// So the controller shuts down here when it is still there, writing the open session.
    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        if self.controller.is_some() {
            tracing::info!(event = "app_terminating");
            self.finish(event_loop, self.exit_code);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some((window, _)) = self.otp_window.as_mut().filter(|(w, _)| w.id() == id) {
            match event {
                WindowEvent::CloseRequested => {
                    self.dispatch(event_loop, UiMsg::Otp(OtpMsg::CloseRequested));
                }
                WindowEvent::RedrawRequested => self.draw_otp(event_loop),
                other => window.on_event(&other),
            }
            return;
        }
        if let Some((window, _)) = self.prompt_window.as_mut().filter(|(w, _)| w.id() == id) {
            match event {
                WindowEvent::CloseRequested => {
                    self.dispatch(event_loop, UiMsg::Prompt(PromptMsg::CloseRequested));
                }
                WindowEvent::RedrawRequested => self.draw_prompt(event_loop),
                other => window.on_event(&other),
            }
            return;
        }
        if let Some(window) = self.trust_window.as_mut().filter(|w| w.id() == id) {
            match event {
                WindowEvent::CloseRequested => {
                    self.dispatch(event_loop, UiMsg::Trust(TrustMsg::CloseRequested));
                }
                WindowEvent::RedrawRequested => self.draw_trust(event_loop),
                other => window.on_event(&other),
            }
            return;
        }
        let Some(window) = self.settings_window.as_mut().filter(|w| w.id() == id) else {
            return;
        };
        let recording = self
            .controller
            .as_ref()
            .is_some_and(Controller::hotkey_recording);
        match event {
            WindowEvent::CloseRequested => {
                self.dispatch(event_loop, UiMsg::Settings(SettingsMsg::CloseRequested));
            }
            WindowEvent::ModifiersChanged(m) => {
                self.key_mods = m.state();
                window.on_event(&WindowEvent::ModifiersChanged(m));
            }
            // Task 024: while the recorder records, its key presses go to it, not to egui.
            WindowEvent::KeyboardInput { event, .. } if recording => {
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && let Some(input) =
                        crate::keys::record_input(event.physical_key, self.key_mods)
                {
                    self.dispatch(
                        event_loop,
                        UiMsg::Settings(SettingsMsg::Hotkey(HotkeyMsg::Key(input))),
                    );
                }
            }
            WindowEvent::RedrawRequested => self.draw_settings(event_loop),
            other => {
                let msg = settings_event_msg(&other);
                window.on_event(&other);
                if let Some(msg) = msg {
                    self.dispatch(event_loop, msg);
                }
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let msg = match event {
            UserEvent::Menu(id) => UiMsg::Menu(id),
            UserEvent::Ui(msg) => msg,
            UserEvent::AccessKit(e) => {
                if let Some(w) = self
                    .settings_window
                    .as_mut()
                    .filter(|w| w.id() == e.window_id)
                {
                    w.on_accesskit(&e.window_event);
                } else if let Some((w, _)) = self
                    .prompt_window
                    .as_mut()
                    .filter(|(w, _)| w.id() == e.window_id)
                {
                    w.on_accesskit(&e.window_event);
                } else if let Some(w) = self.trust_window.as_mut().filter(|w| w.id() == e.window_id)
                {
                    w.on_accesskit(&e.window_event);
                } else if let Some((w, _)) = self
                    .otp_window
                    .as_mut()
                    .filter(|(w, _)| w.id() == e.window_id)
                {
                    w.on_accesskit(&e.window_event);
                }
                return;
            }
        };
        self.dispatch(event_loop, msg);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.dispatch(event_loop, UiMsg::Tick);
        let now = Instant::now();
        if quit_due(self.quit_at, now) {
            self.quit_at = None;
            // Through the same path a click on "Quit" takes.
            let _ = self
                .proxy
                .send_event(UserEvent::Menu(MenuId::Quit.to_string()));
        }
        let window_at = self.settings_window.as_ref().and_then(|w| {
            w.poll_repaint(now);
            w.repaint_at().filter(|at| *at > now)
        });
        let prompt_at = self.prompt_window.as_ref().and_then(|(w, _)| {
            w.poll_repaint(now);
            w.repaint_at().filter(|at| *at > now)
        });
        let trust_at = self.trust_window.as_ref().and_then(|w| {
            w.poll_repaint(now);
            w.repaint_at().filter(|at| *at > now)
        });
        let otp_at = self.otp_window.as_ref().and_then(|(w, _)| {
            w.poll_repaint(now);
            w.repaint_at().filter(|at| *at > now)
        });
        if let Some(controller) = &self.controller {
            let next = [
                controller.next_deadline(now),
                window_at,
                prompt_at,
                trust_at,
                otp_at,
                self.quit_at,
            ]
            .into_iter()
            .flatten()
            .min();
            event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }
    }
}

/// The Agent's own version (task 029: a Helper of another version is outdated).
///
/// # Errors
/// When the crate version is not `major.minor.patch` (it is: the workspace version).
pub fn agent_version() -> Result<ocui_core::ipc::Version> {
    env!("CARGO_PKG_VERSION")
        .parse()
        .map_err(|_| anyhow::anyhow!("the agent version is not major.minor.patch"))
}

/// Runs the menu-bar app on the current (main) thread until Quit; returns the exit status.
/// With `self_test_quit` it prints `tray-ready` once the item exists, then quits through the
/// menu-event path.
///
/// # Errors
/// When it is not on the main thread, or the event loop, runtime or keeper can't start.
pub fn run(opts: TrayOptions) -> Result<u8> {
    let event_loop = crate::platform::event_loop().context("cannot create the event loop")?;
    let desktop = crate::platform::main_desktop().context("not on the main thread")?;
    let proxy = event_loop.create_proxy();
    let menu_proxy = Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Ok(proxy) = menu_proxy.lock() {
            let _ = proxy.send_event(UserEvent::Menu(event.id.0));
        }
    }));
    // Task 024: the toggle shortcut's presses, forwarded like menu events.
    crate::platform::install_hotkey_handler(hotkey_forwarder(Arc::new(ProxySink(Mutex::new(
        proxy.clone(),
    )))));
    let hotkeys = crate::platform::main_hotkeys().context("not on the main thread")?;
    let store = Arc::new(crate::runtime::lazy_store::LazyStore::new(
        crate::KeychainStore::login,
    ));
    let control_dir = opts.marker_dir.clone();
    let controller = Controller::new(ControllerDeps {
        helper: opts.helper,
        profiles: opts.profiles,
        profiles_unreadable: opts.profiles_unreadable,
        store,
        profile_repo: opts.profile_repo,
        app_settings: opts.app_settings,
        settings_repo: opts.settings_repo,
        login_item: Arc::new(crate::MacLoginItem),
        desktop: Box::new(desktop),
        sink: Arc::new(ProxySink(Mutex::new(proxy.clone()))),
        log_dir: opts.log_dir,
        now: Instant::now(),
        first_event_deadline: FIRST_EVENT_DEADLINE,
        backoff_unit: std::time::Duration::from_secs(1),
        clock: crate::runtime::reconnect::SystemClock,
        random: Box::new(crate::runtime::reconnect::StdRandom::new()),
        marker_dir: opts.marker_dir.clone(),
        monitors: vec![
            Box::new(crate::MacPowerMonitor),
            Box::new(crate::MacNetworkMonitor),
            Box::new(crate::MacWifiMonitor),
        ],
        suspend_wait: crate::runtime::reconnect::SUSPEND_WAIT,
        notifier: Box::new(crate::MacNotifier::new()),
        launcher: Arc::new(crate::PinnedLauncher::production()),
        sso_deadline: ocui_core::openconnect::sso::SSO_DEADLINE,
        totp_clock: Arc::new(crate::runtime::totp::SystemTotpClock),
        wifi: Arc::new(crate::MacWifiInfo),
        wifi_timeout: crate::runtime::reconnect::WIFI_READ_TIMEOUT,
        location: Box::new(crate::MacLocationAccess::default()),
        history: crate::runtime::history_worker::HistoryDeps {
            table: Arc::new(crate::MacInterfaceTable),
            zone: Arc::new(crate::MacLocalZone),
            dir: opts.marker_dir,
        },
        hotkeys: Box::new(hotkeys),
        helper_setup: Some(crate::ui::controller::HelperSetupDeps {
            installer: Arc::new(crate::MacHelperInstaller::production()),
            app_version: agent_version()?,
        }),
    })?;
    // Task 036: the `ocui` control socket in the same data directory.
    let mut controller = controller;
    controller.start_control_socket(control_dir.as_deref());
    let mut app = TrayApp {
        controller: Some(controller),
        tray: None,
        shown: None,
        proxy,
        self_test_quit: opts.self_test_quit,
        quit_at: opts.quit_after.map(|d| Instant::now() + d),
        exit_code: 0,
        settings_window: None,
        prompt_window: None,
        trust_window: None,
        otp_window: None,
        otp_countdown: String::new(),
        key_mods: ModifiersState::empty(),
        reopen: None,
    };
    if let Some(what) = opts.start_activation {
        let _ = app.proxy.send_event(UserEvent::Ui(UiMsg::Activate(what)));
    }
    event_loop
        .run_app(&mut app)
        .context("the event loop failed")?;
    if let Some(controller) = app.controller.take() {
        let _ = controller.shutdown();
    }
    Ok(app.exit_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 017 D1: the `--perf-quit-after-secs` deadline fires at or after its instant only.
    #[test]
    fn quit_due_only_at_or_after_the_deadline() {
        let now = Instant::now();
        let ms = std::time::Duration::from_millis(1);
        assert!(!quit_due(None, now));
        assert!(!quit_due(Some(now + ms), now));
        assert!(quit_due(Some(now), now));
        assert!(quit_due(Some(now), now + ms));
    }

    /// Task 042 (AC 5, F1): a Settings `ThemeChanged` becomes `UiMsg::Appearance`, which
    /// redraws the open windows; other events make no message; a tick doesn't redraw.
    #[test]
    fn appearance_event_reaches_dispatch_and_redraws() {
        use ocui_core::theme::Appearance;
        use winit::window::Theme;
        for (theme, appearance) in [
            (Theme::Dark, Appearance::Dark),
            (Theme::Light, Appearance::Light),
        ] {
            let msg = settings_event_msg(&WindowEvent::ThemeChanged(theme));
            assert_eq!(msg, Some(UiMsg::Appearance(appearance)));
            assert!(redraws(&UiMsg::Appearance(appearance)));
        }
        for other in [WindowEvent::Focused(true), WindowEvent::CloseRequested] {
            assert_eq!(settings_event_msg(&other), None, "{other:?}");
        }
        assert!(!redraws(&UiMsg::Tick));
    }

    /// Task 011 (r1 note N3): the Settings window's title, size and resizability.
    #[test]
    fn settings_window_attributes_match_the_task() {
        let a = settings_window_attributes();
        assert_eq!(a.title, "OpenConnect UI Settings");
        assert!(a.resizable);
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                780.0, 520.0
            )))
        );
        assert_eq!(
            a.min_inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                640.0, 420.0
            )))
        );
    }

    /// T31 (task 012 D12): the password prompt's title, size, fixed size and level.
    #[test]
    fn prompt_window_attributes_match_the_task() {
        let a = prompt_window_attributes("Connect to Work");
        assert_eq!(a.title, "Connect to Work");
        assert!(!a.resizable);
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                380.0, 200.0
            )))
        );
        assert_eq!(a.window_level, winit::window::WindowLevel::AlwaysOnTop);
    }

    /// Task 018: the code dialog's title, size, fixed size and level.
    #[test]
    fn otp_window_attributes_match_the_task() {
        let a = otp_window_attributes("Code for Work");
        assert_eq!(a.title, "Code for Work");
        assert!(!a.resizable);
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                380.0, 200.0
            )))
        );
        assert_eq!(a.window_level, winit::window::WindowLevel::AlwaysOnTop);
    }

    /// T26: the hotkey handler's closure sends exactly one `HotkeyPressed` and returns.
    #[test]
    fn hotkey_forwarder_sends_one_message() {
        struct Chan(Mutex<std::sync::mpsc::Sender<UiMsg>>);
        impl UiSink for Chan {
            fn send(&self, msg: UiMsg) -> bool {
                self.0.lock().is_ok_and(|tx| tx.send(msg).is_ok())
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let f = hotkey_forwarder(Arc::new(Chan(Mutex::new(tx))));
        f();
        assert_eq!(rx.try_recv().ok(), Some(UiMsg::HotkeyPressed));
        assert!(rx.try_recv().is_err());
        // With the receiver gone it still returns (the app is quitting).
        drop(rx);
        f();
    }

    /// T21: every `&` is doubled.
    #[test]
    fn muda_text_escapes_ampersand() {
        assert_eq!(muda_text("R&D"), "R&&D");
        assert_eq!(muda_text("a&&b"), "a&&&&b");
        assert_eq!(muda_text("Work"), "Work");
    }
    struct Chan(Mutex<std::sync::mpsc::Sender<UiMsg>>);

    impl UiSink for Chan {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().unwrap().send(msg).is_ok()
        }
    }

    /// Task 037 T-F1a: the reopen handler's body sends exactly one `Activate(Menu)`.
    #[test]
    fn reopen_forwards_activate_menu() {
        let (tx, rx) = std::sync::mpsc::channel();
        reopen_forwarded(&Chan(Mutex::new(tx)));
        assert_eq!(
            rx.try_recv().unwrap(),
            UiMsg::Activate(ocui_core::control::ActivateTarget::Menu)
        );
        assert!(rx.try_recv().is_err());
    }
}
