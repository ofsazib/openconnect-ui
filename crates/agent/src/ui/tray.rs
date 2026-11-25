//! The menu-bar item. Runs on the main thread: the event loop starts first, and the tray icon
//! and its menu are created at `StartCause::Init`.

use std::io::Write as _;
use std::sync::Mutex;

use anyhow::{Context, Result};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::WindowId;

use super::icon::template_icon_rgba;
use super::state::{Effect, QUIT_ID, TrayModel};

/// Events forwarded into the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEvent {
    /// A menu item with this id was chosen.
    Menu(String),
}

struct TrayApp {
    model: TrayModel,
    tray: Option<TrayIcon>,
    proxy: EventLoopProxy<UserEvent>,
    self_test_quit: bool,
    exit_code: u8,
}

impl TrayApp {
    fn build_tray(&self) -> Result<TrayIcon> {
        let menu = Menu::new();
        for item in self.model.items() {
            menu.append(&MenuItem::with_id(item.id, item.label, true, None))
                .context("cannot add a menu item")?;
        }
        let (rgba, width, height) = template_icon_rgba();
        let icon = Icon::from_rgba(rgba, width, height).context("cannot build the tray icon")?;
        TrayIconBuilder::new()
            .with_icon_templated(icon)
            .with_tooltip("OpenConnect UI")
            .with_menu(Box::new(menu))
            .build()
            .context("cannot create the menu-bar item")
    }
}

impl ApplicationHandler<UserEvent> for TrayApp {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if cause != StartCause::Init {
            return;
        }
        match self.build_tray() {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => {
                tracing::error!(event = "tray_failed", error = %e);
                self.exit_code = 1;
                event_loop.exit();
                return;
            }
        }
        if self.self_test_quit {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "tray-ready").and_then(|()| out.flush());
            // Through the same path a click on "Quit" takes.
            let _ = self.proxy.send_event(UserEvent::Menu(QUIT_ID.to_owned()));
        }
    }

    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, _event: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let UserEvent::Menu(id) = event;
        match self.model.on_menu_event(&id) {
            Effect::Exit(code) => {
                self.exit_code = code;
                self.tray = None;
                event_loop.exit();
            }
            Effect::None => {}
        }
    }
}

/// Runs the menu-bar app on the current (main) thread until Quit; returns the exit status.
/// With `self_test_quit` it prints `tray-ready` once the item exists, then quits through the
/// menu-event path.
///
/// # Errors
/// When the event loop can't be created or run.
pub fn run(self_test_quit: bool) -> Result<u8> {
    let event_loop = crate::platform::event_loop().context("cannot create the event loop")?;
    let proxy = event_loop.create_proxy();
    let menu_proxy = Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Ok(proxy) = menu_proxy.lock() {
            let _ = proxy.send_event(UserEvent::Menu(event.id.0));
        }
    }));
    let mut app = TrayApp {
        model: TrayModel,
        tray: None,
        proxy,
        self_test_quit,
        exit_code: 0,
    };
    event_loop
        .run_app(&mut app)
        .context("the event loop failed")?;
    Ok(app.exit_code)
}
