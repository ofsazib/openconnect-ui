//! The menu-bar item. Runs on the main thread: the event loop starts first; the tray item is
//! created the first time the controller says it is due (the Helper's first answer, or 5 s after
//! start), then re-rendered from the controller's view after every message: a status-only change
//! sets the status item's text, any other change replaces the menu, an icon change replaces the
//! icon.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result};
use ocui_core::ipc::SocketPath;
use ocui_core::profile::Profile;
use ocui_core::ui_model::{ItemSpec, MenuId, View};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::WindowId;

use super::controller::{Control, Controller, ControllerDeps, wall_now};
use super::icon::icon_rgba;
use crate::runtime::helper_client::FIRST_EVENT_DEADLINE;
use crate::runtime::{UiMsg, UiSink};

/// Events forwarded into the event loop (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEvent {
    /// A menu item with this id was chosen.
    Menu(String),
    /// A worker's message.
    Ui(UiMsg),
}

/// What [`run`] needs.
pub struct TrayOptions {
    /// The Helper socket.
    pub socket: SocketPath,
    /// The Profiles read at start.
    pub profiles: Vec<Profile>,
    /// `true` when they could not be read.
    pub profiles_unreadable: bool,
    /// The log folder `View logs` opens.
    pub log_dir: Option<PathBuf>,
    /// The directory of the Reconnect policy's cancelled-drop marker (the Profile directory);
    /// `None` without a usable home.
    pub marker_dir: Option<PathBuf>,
    /// Test-only: quit through the menu-event path once the item exists.
    pub self_test_quit: bool,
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
}

struct TrayApp {
    controller: Option<Controller>,
    tray: Option<TrayIcon>,
    shown: Option<Shown>,
    proxy: EventLoopProxy<UserEvent>,
    self_test_quit: bool,
    exit_code: u8,
}

fn build_menu(view: &View) -> Result<(Menu, Option<MenuItem>)> {
    let menu = Menu::new();
    let mut status = None;
    for item in &view.items {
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
                None,
            )),
            ItemSpec::Item {
                id,
                label,
                enabled,
                checked: false,
            } => {
                let mi = MenuItem::with_id(id.to_string(), muda_text(label), *enabled, None);
                let r = menu.append(&mi);
                if *id == MenuId::Status {
                    status = Some(mi);
                }
                r
            }
        }
        .context("cannot add a menu item")?;
    }
    Ok((menu, status))
}

fn icon_of(view: &View) -> Result<Icon> {
    let (rgba, width, height) = icon_rgba(view.icon, view.frame);
    Icon::from_rgba(rgba, width, height).context("cannot build the tray icon")
}

impl TrayApp {
    fn finish(&mut self, event_loop: &ActiveEventLoop, code: u8) {
        self.exit_code = code;
        self.tray = None;
        self.shown = None;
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
        match controller.handle(msg, now, wall_now()) {
            Control::Exit(code) => self.finish(event_loop, code),
            Control::Continue => {
                if let Err(e) = self.render(now) {
                    tracing::error!(event = "tray_failed", error = %e);
                    self.finish(event_loop, 1);
                }
            }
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
            let (menu, status) = build_menu(&view)?;
            let tray = TrayIconBuilder::new()
                .with_icon_templated(icon_of(&view)?)
                .with_tooltip("OpenConnect UI")
                .with_menu(Box::new(menu))
                .build()
                .context("cannot create the menu-bar item")?;
            self.tray = Some(tray);
            self.shown = Some(Shown { view, status });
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
        } else {
            let (menu, status) = build_menu(&view)?;
            tray.set_menu(Some(Box::new(menu)));
            shown.status = status;
        }
        shown.view = view;
        Ok(())
    }
}

impl ApplicationHandler<UserEvent> for TrayApp {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, _event: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let msg = match event {
            UserEvent::Menu(id) => UiMsg::Menu(id),
            UserEvent::Ui(msg) => msg,
        };
        self.dispatch(event_loop, msg);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.dispatch(event_loop, UiMsg::Tick);
        if let Some(controller) = &self.controller {
            event_loop.set_control_flow(
                controller
                    .next_deadline(Instant::now())
                    .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
            );
        }
    }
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
    let store = Arc::new(crate::runtime::lazy_store::LazyStore::new(
        crate::KeychainStore::login,
    ));
    let controller = Controller::new(ControllerDeps {
        socket: opts.socket,
        profiles: opts.profiles,
        profiles_unreadable: opts.profiles_unreadable,
        store,
        desktop: Box::new(desktop),
        sink: Arc::new(ProxySink(Mutex::new(proxy.clone()))),
        log_dir: opts.log_dir,
        now: Instant::now(),
        first_event_deadline: FIRST_EVENT_DEADLINE,
        backoff_unit: std::time::Duration::from_secs(1),
        clock: crate::runtime::reconnect::SystemClock,
        random: Box::new(crate::runtime::reconnect::StdRandom::new()),
        marker_dir: opts.marker_dir,
    })?;
    let mut app = TrayApp {
        controller: Some(controller),
        tray: None,
        shown: None,
        proxy,
        self_test_quit: opts.self_test_quit,
        exit_code: 0,
    };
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

    /// T21: every `&` is doubled.
    #[test]
    fn muda_text_escapes_ampersand() {
        assert_eq!(muda_text("R&D"), "R&&D");
        assert_eq!(muda_text("a&&b"), "a&&&&b");
        assert_eq!(muda_text("Work"), "Work");
    }
}
