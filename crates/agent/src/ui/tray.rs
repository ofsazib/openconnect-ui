//! The menu-bar item. Runs on the main thread: the event loop starts first; the tray item is
//! created the first time the controller says it is due (the Helper's first answer, or
//! `TRAY_DEADLINE`, 800 ms, after start; logged `tray_created`; a failed build is logged
//! `tray_failed` and ends the app with exit status 1; built with the fixed autosave name
//! `ocui_core::status_item::AUTOSAVE_NAME` and logged `tray_created` with the name `AppKit`
//! holds; 500 ms after it is made its rect is checked once and a rect outside every monitor's
//! menu-bar band is logged `tray_hidden_suspected`, task 043.02), then re-rendered from the controller's view after every message: an icon change
//! replaces the icon; the tray item has no menu. A left or right mouse-down on it, an `Activate`
//! (task 037) and the popover's own events drive `ocui_core::popover`'s state table; the popover
//! window (task 043, ADR 0017) is made on open, redrawn when its `PopoverModel` changes and
//! dropped on close; its rows send `UiMsg::Menu`. A sleep, a wake (`UiMsg::Power`) or a change of
//! the monitor list closes it.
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
//! The uninstall confirmation (task 029.01) is another egui window (one instance), opened,
//! focused and dropped by the controller's uninstall wish; its close button sends
//! `ConfirmMsg::Cancel`. When the uninstall script succeeded, [`run`] returns the plan in
//! [`RunEnd`] (taken from the controller before its `shutdown`), and `main` runs its steps.
//!
//! The global hotkey (task 024): `run` installs the hotkey handler next to the menu event
//! handler; its closure ([`hotkey_forwarder`]) only sends `UiMsg::HotkeyPressed` through the
//! proxy. While the controller's Settings recorder records, the Settings window's
//! `KeyboardInput` events are not passed to egui: each press (not a repeat) becomes
//! `Hotkey(Key(_))` through `keys::record_input`, with the modifiers tracked from
//! `ModifiersChanged`. The Default Profile's popover row shows the shortcut's label.
//!
//! The Dock presence (task 046): after each loop iteration's `Tick`, the Dock driver
//! (`ocui_core::dock::DockDriver` over the platform's activation-policy adapter) syncs with the
//! five Agent windows open now (Settings, password prompt, code dialog, trust, uninstall; not
//! the popover) and the controller's `show_in_dock`. A `UiMsg::Reopen` becomes
//! [`reopen_msg`]'s `Activate`. In the five windows a pressed ⌘W sends that window's
//! close-button message and ⌘Q the popover's Quit ([`key_command`], [`window_command_msg`]);
//! while the recorder records, the Settings window's keys stay the recorder's.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::runtime::link::HelperEndpoint;
use anyhow::{Context, Result};
use ocui_core::popover::{
    DISPLAY_POLL, MENU_BAR_H, Monitor, Placement, PopoverInput, PopoverModel, PopoverOutput,
    PopoverState, Rect, WIDTH, inside_visible_area, place, window_at,
};
use ocui_core::profile::Profile;
use ocui_core::status_item::{AUTOSAVE_NAME, HiddenCheck, ItemPlace, verdict};
use ocui_core::ui_model::{MenuId, View};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::monitor::MonitorHandle;
use winit::window::WindowId;

use super::controller::{Control, Controller, ControllerDeps, WindowWish, wall_now};
use super::icon::icon_rgba;
use super::popover_view::{self, PopoverAction};
use super::{otp_view, prompt_view, settings_view, trust_view, uninstall_view};
use crate::keys::{WindowCommand, window_command};
use crate::platform::egui_window::EguiWindow;
use crate::runtime::helper_client::FIRST_EVENT_DEADLINE;
use crate::runtime::{UiMsg, UiSink};
use crate::ui::theme;
use ocui_core::control::ActivateTarget;
use ocui_core::dock::{DockDriver, DockMenuItem, DockPresence, DockWindow, OpenWindows, QuitKind};
use ocui_core::otp_prompt::OtpMsg;
use ocui_core::password_prompt::PromptMsg;
use ocui_core::settings_model::live::LiveCard;
use ocui_core::settings_model::{HotkeyMsg, SettingsMsg};
use ocui_core::trust_model::TrustMsg;
use ocui_core::uninstall::{ConfirmMsg, UninstallPlan};

/// Events forwarded into the event loop (closed list).
#[derive(Debug)]
pub enum UserEvent {
    /// A menu item with this id was chosen (the self-test's and `--perf-quit-after-secs`'
    /// Quit; popover rows dispatch `UiMsg::Menu` themselves).
    Menu(String),
    /// A left or right mouse-down on the menu-bar item, with the item's rect (physical pixels;
    /// task 043).
    TrayClick(Rect),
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
#[allow(
    clippy::struct_excessive_bools,
    reason = "each bool mirrors one independent command-line flag"
)]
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
    /// Test-only (`--self-test-popover`, task 043.01): once the item exists, open the popover by
    /// `Activate`, report after [`POPOVER_HOLD`] whether it is still open, then quit.
    pub self_test_popover: bool,
    /// Test-only (`--self-test-tray-place`, task 043.02): once the item exists print
    /// `tray-ready`; at the item's place check print `tray-place on-bar=<yes|no|unknown>`, then
    /// quit.
    pub self_test_tray_place: bool,
    /// Test-only (`--test-tray-fail`, `test-connector` builds; task 043.01): the item's build
    /// returns an error.
    pub test_tray_fail: bool,
    /// `make perf` (`--perf-quit-after-secs`): quit through the menu-event path this long after
    /// start.
    pub quit_after: Option<std::time::Duration>,
    /// `--settings` (task 037): brought forward at start through `UiMsg::Activate`.
    pub start_activation: Option<ocui_core::control::ActivateTarget>,
}

/// How long after the item exists `--self-test-popover` checks the popover (two
/// `DISPLAY_POLL`s, past the events winit sends when it makes the window).
pub const POPOVER_HOLD: std::time::Duration = std::time::Duration::from_secs(1);

/// What [`ensure_item`] did (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// The item isn't due yet; nothing was built.
    NotDue,
    /// The item was built now.
    New,
    /// The item already existed; nothing was built.
    Existing,
}

/// Makes the menu-bar item once it is due (task 043.01): not due → `NotDue`, `slot` untouched;
/// due and empty → `build()`, whose item fills `slot` (`New`) or whose error is returned with
/// `slot` left empty; due and full → `Existing`, `build` not called.
///
/// # Errors
/// `build`'s error.
pub fn ensure_item<T>(
    slot: &mut Option<T>,
    due: bool,
    build: impl FnOnce() -> Result<T>,
) -> Result<Made> {
    if !due {
        return Ok(Made::NotDue);
    }
    if slot.is_some() {
        return Ok(Made::Existing);
    }
    *slot = Some(build()?);
    Ok(Made::New)
}

/// Logs a failed menu-bar item build or update as `tray_failed` with its error chain and
/// returns the app's exit status for it, 1 (task 043.01: never a window-less app).
pub fn tray_failed(e: &anyhow::Error) -> u8 {
    tracing::error!(event = "tray_failed", error = %format!("{e:#}"));
    1
}

/// Whether the controller's menu wish is taken now (task 037, 043.01): only once the item
/// exists; before that `take` isn't called, so the wish stays with the controller.
pub fn wish_to_apply(item_exists: bool, take: impl FnOnce() -> bool) -> bool {
    item_exists && take()
}

/// The `visible-area` word of `--self-test-popover` (closed list): `yes` when the window's rect
/// lies inside the primary screen's visible area (both in points), `no` when it doesn't,
/// `unknown` when either is missing.
#[must_use]
pub fn visible_area_word(window: Option<Rect>, area: Option<Rect>) -> &'static str {
    match (window, area) {
        (Some(w), Some(a)) => {
            let inside =
                w.x >= a.x && w.y >= a.y && w.x + w.w <= a.x + a.w && w.y + w.h <= a.y + a.h;
            if inside { "yes" } else { "no" }
        }
        _ => "unknown",
    }
}

/// `true` when the `--perf-quit-after-secs` deadline is set and `now` has reached it.
#[must_use]
pub fn quit_due(quit_at: Option<Instant>, now: Instant) -> bool {
    quit_at.is_some_and(|at| now >= at)
}

/// The rect of a tray event that opens or closes the popover (task 043): a `Click` with the
/// left or right button going down; every other event (button up, middle button, enter, move,
/// leave, double-click) → `None`.
#[must_use]
pub fn tray_click_of(event: &TrayIconEvent) -> Option<Rect> {
    match event {
        TrayIconEvent::Click {
            rect,
            button: MouseButton::Left | MouseButton::Right,
            button_state: MouseButtonState::Down,
            ..
        } => Some(Rect {
            x: rect.position.x,
            y: rect.position.y,
            w: f64::from(rect.size.width),
            h: f64::from(rect.size.height),
        }),
        _ => None,
    }
}

/// Runs the popover's state table for a `UiMsg` (task 043): `Power(_)` → `SleepWake`; every
/// other message gives no input and `Nothing`.
pub fn popover_on_msg(state: &mut PopoverState, msg: &UiMsg, now: Instant) -> PopoverOutput {
    match msg {
        UiMsg::Power(_) => state.on(PopoverInput::SleepWake, now),
        _ => PopoverOutput::Nothing,
    }
}

/// Runs the popover's state table for the controller's menu wish (task 037's `Activate`):
/// taken → `Activate`; not taken → `Nothing`.
pub fn popover_on_wish(state: &mut PopoverState, taken: bool, now: Instant) -> PopoverOutput {
    if taken {
        state.on(PopoverInput::Activate, now)
    } else {
        PopoverOutput::Nothing
    }
}

/// `DisplayChanged` when the monitor list differs from the one the popover was placed on
/// (compared sorted by position, so a reordered list is the same): a monitor added, removed,
/// moved, resized or rescaled.
#[must_use]
pub fn display_input(shown: &[Monitor], current: &[Monitor]) -> Option<PopoverInput> {
    let sorted = |list: &[Monitor]| {
        let mut v = list.to_vec();
        v.sort_by(|a, b| {
            a.rect
                .x
                .total_cmp(&b.rect.x)
                .then(a.rect.y.total_cmp(&b.rect.y))
        });
        v
    };
    (sorted(shown) != sorted(current)).then_some(PopoverInput::DisplayChanged)
}

/// The popover input of one of its window's events, given whether the window has had focus:
/// `Focused(false)` after it had focus → `FocusLost`; every other event → `None` (it goes to
/// egui). Two of those are events winit sends while it makes the window (task 043.01): a
/// `Focused(false)` before any `Focused(true)`, and `ScaleFactorChanged` (mapping it closed
/// every popover on a Retina display; a rescaled monitor is caught by the `DISPLAY_POLL` compare,
/// [`display_input`]).
#[must_use]
pub const fn popover_event_input(event: &WindowEvent, had_focus: bool) -> Option<PopoverInput> {
    match event {
        WindowEvent::Focused(false) if had_focus => Some(PopoverInput::FocusLost),
        _ => None,
    }
}

/// `p` kept inside the primary screen's visible area ([`inside_visible_area`], task 043.01):
/// the primary monitor's logical rect from winit, the visible area (less the menu bar and the
/// Dock) from `AppKit`, else the monitor less a `MENU_BAR_H` bar.
fn keep_inside_visible(event_loop: &ActiveEventLoop, p: Placement) -> Placement {
    let Some(m) = event_loop.primary_monitor() else {
        return p;
    };
    let (pos, size, scale) = (m.position(), m.size(), m.scale_factor());
    let area = Rect {
        x: f64::from(pos.x) / scale,
        y: f64::from(pos.y) / scale,
        w: f64::from(size.width) / scale,
        h: f64::from(size.height) / scale,
    };
    let visible = crate::platform::primary_visible_area().unwrap_or(Rect {
        x: area.x,
        y: area.y + MENU_BAR_H,
        w: area.w,
        h: area.h - MENU_BAR_H,
    });
    inside_visible_area(p, f64::from(WIDTH), area, visible)
}

/// The tray item's rect as `tray-icon` gives it (physical pixels, top-left origin).
fn icon_rect(tray: &TrayIcon) -> Option<Rect> {
    tray.rect().map(|r| Rect {
        x: r.position.x,
        y: r.position.y,
        w: f64::from(r.size.width),
        h: f64::from(r.size.height),
    })
}

/// The item's one place check (task 043.02 AC 3): not due → `None`, `read` not called; due →
/// `read` once (the item's rect and the monitors) and the [`verdict`]. `Hidden` logs one
/// `tray_hidden_suspected` warning with the rect's `x`, `y`, `w`, `h` (pixels) and the
/// monitor count; `Unknown` logs `tray_place_unknown`; `OnBar` logs nothing.
pub fn hidden_check(
    check: &mut HiddenCheck,
    now: Instant,
    read: impl FnOnce() -> (Option<Rect>, Vec<Monitor>),
) -> Option<ItemPlace> {
    if !check.due(now) {
        return None;
    }
    let (rect, monitors) = read();
    let place = verdict(rect, &monitors);
    match (place, rect) {
        (ItemPlace::Hidden, Some(r)) => tracing::warn!(
            event = "tray_hidden_suspected",
            x = %r.x,
            y = %r.y,
            w = %r.w,
            h = %r.h,
            monitors = monitors.len()
        ),
        (ItemPlace::Unknown, _) => tracing::info!(event = "tray_place_unknown"),
        (ItemPlace::OnBar | ItemPlace::Hidden, _) => {}
    }
    Some(place)
}

/// The monitors as the popover's placement takes them.
fn monitors_of(handles: impl Iterator<Item = MonitorHandle>) -> Vec<Monitor> {
    handles
        .map(|m| {
            let (pos, size) = (m.position(), m.size());
            Monitor {
                rect: Rect {
                    x: f64::from(pos.x),
                    y: f64::from(pos.y),
                    w: f64::from(size.width),
                    h: f64::from(size.height),
                },
                scale: m.scale_factor(),
            }
        })
        .collect()
}

/// The popover's attributes (task 043): titled `OpenConnect UI` for the screen reader, no title bar or
/// border, not resizable, always on top, at `at` with `size`.
#[must_use]
pub fn popover_window_attributes(
    at: LogicalPosition<f64>,
    size: LogicalSize<f64>,
) -> winit::window::WindowAttributes {
    winit::window::WindowAttributes::default()
        .with_title(popover_view::TITLE)
        .with_decorations(false)
        .with_resizable(false)
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
        .with_position(at)
        .with_inner_size(size)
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
}

/// The open popover window, the model it last drew, the monitors it was placed on, its height
/// (task 043) and whether it has had focus (task 043.01).
struct PopoverWin {
    window: EguiWindow,
    shown: Option<PopoverModel>,
    monitors: Vec<Monitor>,
    height: f64,
    had_focus: bool,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "each self-test bool mirrors one independent command-line flag"
)]
struct TrayApp {
    controller: Option<Controller>,
    tray: Option<TrayIcon>,
    shown: Option<Shown>,
    proxy: EventLoopProxy<UserEvent>,
    self_test_quit: bool,
    self_test_popover: bool,
    self_test_tray_place: bool,
    hidden_check: HiddenCheck,
    popover_check_at: Option<Instant>,
    test_tray_fail: bool,
    quit_at: Option<Instant>,
    exit_code: u8,
    settings_window: Option<EguiWindow>,
    /// The live card the Settings window last drew (task 045): a different one redraws it.
    settings_live: Option<LiveCard>,
    prompt_window: Option<(EguiWindow, String)>,
    trust_window: Option<EguiWindow>,
    otp_window: Option<(EguiWindow, String)>,
    /// The uninstall confirmation (task 029.01).
    uninstall_window: Option<EguiWindow>,
    /// The confirmed uninstall's plan, taken from the controller before its `shutdown`.
    finish_plan: Option<UninstallPlan>,
    otp_countdown: String,
    key_mods: ModifiersState,
    reopen: Option<crate::platform::ReopenGuard>,
    /// The Dock presence (task 046), built in `resumed` on the main thread.
    dock: Option<DockDriver<crate::platform::MacDockPresence>>,
    /// The Dock menu, the last-window answer and the quit handler (task 046).
    dock_guard: Option<crate::platform::DockGuard>,
    popover: PopoverState,
    popover_window: Option<PopoverWin>,
    last_icon_rect: Option<Rect>,
}

/// The message a Settings window event makes for the controller, besides egui's own input
/// (task 042): `ThemeChanged` → `UiMsg::Appearance`; every other event → none.
#[must_use]
pub fn settings_event_msg(event: &WindowEvent) -> Option<UiMsg> {
    crate::platform::egui_window::appearance_change(event).map(UiMsg::Appearance)
}

/// The message an event of window `id` makes for the dialogs' theme (task 045): `UiMsg::
/// Appearance` for a `ThemeChanged` of the password prompt, the code dialog or the trust window
/// (the open ones' ids in `dialogs`); `None` for another window (the Settings window and the
/// popover send their own) or another event.
#[must_use]
pub fn dialog_theme_msg(
    id: WindowId,
    dialogs: [Option<WindowId>; 3],
    event: &WindowEvent,
) -> Option<UiMsg> {
    if dialogs.contains(&Some(id)) {
        settings_event_msg(event)
    } else {
        None
    }
}

/// Whether the Settings window's live card changed since it was last drawn (task 045): `true`
/// before the first draw and for any other card.
#[must_use]
pub fn settings_live_changed(shown: Option<&LiveCard>, current: &LiveCard) -> bool {
    shown != Some(current)
}

/// Whether a message may change what the windows show, so the open windows are redrawn: every
/// message except `Tick` (a tick changes nothing the window shows).
#[must_use]
pub fn redraws(msg: &UiMsg) -> bool {
    msg != &UiMsg::Tick
}

/// Where a window of `size` points opens (task 043.02 D9, task 043.03): centred by
/// [`window_at`] on the monitor holding the menu-bar icon's rect `icon` (the monitor the
/// popover's [`place`] picks), else on the first monitor `available_monitors()` lists; the
/// primary screen's visible area (`AppKit`) when that monitor is the primary one; `None` without
/// monitors (macOS then picks the spot).
fn centred(
    event_loop: &ActiveEventLoop,
    icon: Option<Rect>,
    size: [f32; 2],
) -> Option<LogicalPosition<f64>> {
    let monitors = monitors_of(event_loop.available_monitors());
    let (x, y) = window_at(
        f64::from(size[0]),
        f64::from(size[1]),
        icon,
        &monitors,
        crate::platform::primary_visible_area(),
    )?;
    Some(LogicalPosition::new(x, y))
}

/// The menu-bar icon's rect a window opening now is centred by (task 043.03): the tray item's
/// rect read now, else the last one read (the popover's), else `None`.
fn window_icon(tray: Option<&TrayIcon>, last: Option<Rect>) -> Option<Rect> {
    tray.and_then(icon_rect).or(last)
}

/// `attrs` at `at` when it is given (task 043.02 D9), else unchanged.
fn at_position(
    attrs: winit::window::WindowAttributes,
    at: Option<LogicalPosition<f64>>,
) -> winit::window::WindowAttributes {
    match at {
        Some(p) => attrs.with_position(p),
        None => attrs,
    }
}

/// The Settings window's attributes: title, about 1120×720, resizable, with a minimum size, at
/// `at` when given (task 043.02).
#[must_use]
pub fn settings_window_attributes(
    at: Option<LogicalPosition<f64>>,
) -> winit::window::WindowAttributes {
    let [w, h] = settings_view::SIZE;
    let [mw, mh] = settings_view::MIN_SIZE;
    let attrs = winit::window::WindowAttributes::default()
        .with_title(settings_view::TITLE)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_min_inner_size(winit::dpi::LogicalSize::new(f64::from(mw), f64::from(mh)))
        .with_resizable(true);
    at_position(attrs, at)
}

/// The password prompt's attributes: `title`, 380×200, not resizable, always on top (task 012),
/// at `at` when given (task 043.02).
#[must_use]
pub fn prompt_window_attributes(
    title: &str,
    at: Option<LogicalPosition<f64>>,
) -> winit::window::WindowAttributes {
    let [w, h] = prompt_view::SIZE;
    let attrs = winit::window::WindowAttributes::default()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false)
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop);
    at_position(attrs, at)
}

/// The trust window's attributes: the view's title, about 560×280, not resizable (task 013), at
/// `at` when given (task 043.02).
#[must_use]
pub fn trust_window_attributes(
    title: &str,
    at: Option<LogicalPosition<f64>>,
) -> winit::window::WindowAttributes {
    let [w, h] = trust_view::SIZE;
    let attrs = winit::window::WindowAttributes::default()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false);
    at_position(attrs, at)
}

/// The uninstall confirmation's attributes (task 029.01): its title, about 460×300, not
/// resizable, always on top, at `at` when given.
#[must_use]
pub fn uninstall_window_attributes(
    at: Option<LogicalPosition<f64>>,
) -> winit::window::WindowAttributes {
    let [w, h] = uninstall_view::SIZE;
    let attrs = winit::window::WindowAttributes::default()
        .with_title(ocui_core::uninstall::text::TITLE)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false)
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop);
    at_position(attrs, at)
}

/// The code dialog's attributes: `title`, 380×200, not resizable, always on top (task 018), at
/// `at` when given (task 043.02).
#[must_use]
pub fn otp_window_attributes(
    title: &str,
    at: Option<LogicalPosition<f64>>,
) -> winit::window::WindowAttributes {
    let [w, h] = otp_view::SIZE;
    let attrs = winit::window::WindowAttributes::default()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(f64::from(w), f64::from(h)))
        .with_resizable(false)
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop);
    at_position(attrs, at)
}

/// The hotkey handler's closure (task 024): sends one `UiMsg::HotkeyPressed` to `sink` and
/// returns; it runs on the main thread (Carbon's callback) and does nothing else.
pub fn hotkey_forwarder(sink: Arc<dyn UiSink>) -> impl Fn() + Send + Sync + 'static {
    move || {
        let _ = sink.send(UiMsg::HotkeyPressed);
    }
}

/// The reopen handler's body (task 037, task 046): sends one `UiMsg::Reopen` to `sink` and
/// returns; it runs on the main thread (`AppKit` delivers the Apple event there).
pub fn reopen_forwarded(sink: &dyn UiSink) {
    let _ = sink.send(UiMsg::Reopen);
}

/// What a `UiMsg::Reopen` becomes (task 046): `Activate` of the Dock driver's reopen target
/// (Settings while `Regular`, the popover while `Accessory`); the popover without a driver.
pub fn reopen_msg<P: DockPresence>(dock: Option<&DockDriver<P>>) -> UiMsg {
    UiMsg::Activate(dock.map_or(ActivateTarget::Menu, DockDriver::reopen_target))
}

/// The message of a Dock menu item (task 046): `Open` → `Activate(Settings)`; `Quit` → the
/// popover's Quit (`Menu("quit")`).
#[must_use]
pub fn dock_menu_msg(item: DockMenuItem) -> UiMsg {
    match item {
        DockMenuItem::Open => UiMsg::Activate(ActivateTarget::Settings),
        DockMenuItem::Quit => UiMsg::Menu(MenuId::Quit.to_string()),
    }
}

/// What a `kAEQuitApplication` event does (closed list, task 046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuitAction {
    /// Send this message to the main thread.
    Send(UiMsg),
    /// `NSApplication terminate:` (`AppKit`'s own handling).
    Terminate,
}

/// A user quit → the popover's Quit (`Menu("quit")`); a system quit → `Terminate`.
#[must_use]
pub fn quit_event_action(kind: QuitKind) -> QuitAction {
    match kind {
        QuitKind::User => QuitAction::Send(UiMsg::Menu(MenuId::Quit.to_string())),
        QuitKind::System => QuitAction::Terminate,
    }
}

/// The message a window command makes in `window` (task 046): `Quit` → the popover's Quit;
/// `Close` → that window's close-button message.
#[must_use]
pub fn window_command_msg(window: DockWindow, cmd: WindowCommand) -> UiMsg {
    match (cmd, window) {
        (WindowCommand::Quit, _) => UiMsg::Menu(MenuId::Quit.to_string()),
        (WindowCommand::Close, DockWindow::Settings) => {
            UiMsg::Settings(SettingsMsg::CloseRequested)
        }
        (WindowCommand::Close, DockWindow::PasswordPrompt) => {
            UiMsg::Prompt(PromptMsg::CloseRequested)
        }
        (WindowCommand::Close, DockWindow::CodeDialog) => UiMsg::Otp(OtpMsg::CloseRequested),
        (WindowCommand::Close, DockWindow::Trust) => UiMsg::Trust(TrustMsg::CloseRequested),
        (WindowCommand::Close, DockWindow::Uninstall) => UiMsg::Uninstall(ConfirmMsg::Cancel),
    }
}

/// The window command of a pressed, non-repeated key in an Agent window with `mods` held
/// (task 046); the Settings window's keys go to the shortcut recorder while it records.
#[must_use]
pub fn key_command(
    key: &winit::keyboard::Key,
    pressed: bool,
    repeat: bool,
    mods: ModifiersState,
    recording: bool,
) -> Option<WindowCommand> {
    if !pressed || repeat || recording {
        return None;
    }
    window_command(key, mods)
}

fn icon_of(view: &View) -> Result<Icon> {
    let (rgba, width, height) = icon_rgba(view.icon, view.frame);
    Icon::from_rgba(rgba, width, height).context("cannot build the tray icon")
}

impl TrayApp {
    /// The open Agent windows (task 046; the popover is not one).
    fn open_windows(&self) -> OpenWindows {
        OpenWindows::of([
            self.settings_window.is_some(),
            self.prompt_window.is_some(),
            self.otp_window.is_some(),
            self.trust_window.is_some(),
            self.uninstall_window.is_some(),
        ])
    }

    /// The Agent window with id `id` and the command `event` gives in it (task 046); the
    /// Settings window gives none while the recorder records.
    fn command_of(
        &self,
        id: WindowId,
        event: &WindowEvent,
        recording: bool,
    ) -> Option<(DockWindow, WindowCommand)> {
        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;
        let WindowEvent::KeyboardInput { event: key, .. } = event else {
            return None;
        };
        let window = if self.settings_window.as_ref().is_some_and(|w| w.id() == id) {
            DockWindow::Settings
        } else if self
            .prompt_window
            .as_ref()
            .is_some_and(|(w, _)| w.id() == id)
        {
            DockWindow::PasswordPrompt
        } else if self.otp_window.as_ref().is_some_and(|(w, _)| w.id() == id) {
            DockWindow::CodeDialog
        } else if self.trust_window.as_ref().is_some_and(|w| w.id() == id) {
            DockWindow::Trust
        } else if self.uninstall_window.as_ref().is_some_and(|w| w.id() == id) {
            DockWindow::Uninstall
        } else {
            return None;
        };
        let recording = recording && window == DockWindow::Settings;
        let cmd = key_command(
            &key.key_without_modifiers(),
            key.state == ElementState::Pressed,
            key.repeat,
            self.key_mods,
            recording,
        )?;
        Some((window, cmd))
    }

    /// Whether the Settings window's shortcut recorder records (task 024).
    fn recording(&self) -> bool {
        self.controller
            .as_ref()
            .is_some_and(Controller::hotkey_recording)
    }

    /// Keeps the modifiers of `event` and runs its window command, if it gives one (task 046);
    /// `true` when it did.
    fn window_key_command(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        event: &WindowEvent,
    ) -> bool {
        if let WindowEvent::ModifiersChanged(m) = event {
            self.key_mods = m.state();
        }
        let recording = self.recording();
        let Some((window, cmd)) = self.command_of(id, event, recording) else {
            return false;
        };
        self.dispatch(event_loop, window_command_msg(window, cmd));
        true
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop, code: u8) {
        self.exit_code = code;
        self.settings_window = None;
        self.prompt_window = None;
        self.trust_window = None;
        self.otp_window = None;
        self.uninstall_window = None;
        self.popover_window = None;
        self.tray = None;
        self.shown = None;
        self.reopen = None;
        self.dock_guard = None;
        if let Some(mut controller) = self.controller.take() {
            // Task 029.01 (D6): the plan is taken before `shutdown`, its steps run after it.
            self.finish_plan = self.finish_plan.or(controller.take_finish_plan());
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
                    let code = tray_failed(&e);
                    self.finish(event_loop, code);
                    return;
                }
                self.apply_menu_wish(event_loop);
                self.refresh_popover(event_loop);
                self.refresh_settings();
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
                        settings_window_attributes(centred(
                            event_loop,
                            window_icon(self.tray.as_ref(), self.last_icon_rect),
                            settings_view::SIZE,
                        )),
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
        self.apply_uninstall_wish(event_loop, redraw);
    }

    /// Opens, focuses or drops the uninstall confirmation as the controller asked (task
    /// 029.01); a window that fails to open drops the confirmation (nothing runs).
    fn apply_uninstall_wish(&mut self, event_loop: &ActiveEventLoop, redraw: bool) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        match controller.take_uninstall_wish() {
            WindowWish::None => {}
            WindowWish::Close => self.uninstall_window = None,
            WindowWish::Show => match &self.uninstall_window {
                Some(w) => w.focus(),
                None => match EguiWindow::open(
                    event_loop,
                    uninstall_window_attributes(centred(
                        event_loop,
                        window_icon(self.tray.as_ref(), self.last_icon_rect),
                        uninstall_view::SIZE,
                    )),
                    self.proxy.clone(),
                ) {
                    Ok(w) => {
                        theme::install(w.egui_ctx());
                        self.uninstall_window = Some(w);
                    }
                    Err(e) => {
                        tracing::error!(event = "uninstall_window_failed", reason = %e);
                        controller.uninstall_window_failed();
                    }
                },
            },
        }
        if redraw && let Some(w) = &self.uninstall_window {
            w.request_redraw();
        }
    }

    /// An event of the confirmation window (task 029.01): its close button is `Cancel`.
    fn uninstall_window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.dispatch(event_loop, UiMsg::Uninstall(ConfirmMsg::Cancel));
            }
            WindowEvent::RedrawRequested => self.draw_uninstall(event_loop),
            other => {
                if let Some(w) = &mut self.uninstall_window {
                    w.on_event(&other);
                }
            }
        }
    }

    /// The app's end after the loop: the controller still here is shut down (its uninstall
    /// plan taken first, task 029.01).
    fn end(mut self) -> RunEnd {
        if let Some(mut controller) = self.controller.take() {
            self.finish_plan = self.finish_plan.or(controller.take_finish_plan());
            let _ = controller.shutdown();
        }
        RunEnd {
            code: self.exit_code,
            uninstall: self.finish_plan,
        }
    }

    /// Draws one confirmation frame and sends its messages to the controller (task 029.01).
    fn draw_uninstall(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(controller)) = (&mut self.uninstall_window, &mut self.controller)
        else {
            return;
        };
        let Some(view) = controller.uninstall_view() else {
            self.uninstall_window = None;
            return;
        };
        let _ = theme::apply(window.egui_ctx(), controller.appearance());
        let mut msgs = Vec::new();
        window.frame(|ui| msgs = uninstall_view::draw(ui, &view));
        for msg in msgs {
            self.dispatch(event_loop, UiMsg::Uninstall(msg));
        }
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
                        prompt_window_attributes(
                            t,
                            centred(
                                event_loop,
                                window_icon(self.tray.as_ref(), self.last_icon_rect),
                                prompt_view::SIZE,
                            ),
                        ),
                        self.proxy.clone(),
                    ) {
                        Ok(w) => {
                            // Task 045: the prompts take the theme too.
                            theme::install(w.egui_ctx());
                            self.prompt_window = Some((w, t.clone()));
                        }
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
                    match EguiWindow::open(
                        event_loop,
                        otp_window_attributes(
                            t,
                            centred(
                                event_loop,
                                window_icon(self.tray.as_ref(), self.last_icon_rect),
                                otp_view::SIZE,
                            ),
                        ),
                        self.proxy.clone(),
                    ) {
                        Ok(w) => {
                            theme::install(w.egui_ctx());
                            self.otp_window = Some((w, t.clone()));
                        }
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
        let _ = theme::apply(window.egui_ctx(), controller.appearance());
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
                    trust_window_attributes(
                        title,
                        centred(
                            event_loop,
                            window_icon(self.tray.as_ref(), self.last_icon_rect),
                            trust_view::SIZE,
                        ),
                    ),
                    self.proxy.clone(),
                ) {
                    Ok(w) => {
                        theme::install(w.egui_ctx());
                        self.trust_window = Some(w);
                    }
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
        let _ = theme::apply(window.egui_ctx(), controller.appearance());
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
        let _ = theme::apply(window.egui_ctx(), controller.appearance());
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
        let uninstall = helper_row.as_ref().map(|r| r.uninstall_enabled);
        // Task 045: the live connection data, from the same view the popover draws.
        let live = LiveCard::of(&controller.view(Instant::now()));
        let mut frame = settings_view::SettingsFrame::default();
        let mut helper_op = None;
        // Task 042: the last appearance received, before the frame starts (egui copies the
        // style into the frame's root `Ui`).
        let _ = theme::apply(window.egui_ctx(), controller.appearance());
        window.frame(|ui| {
            if let Some(row) = &helper_row {
                helper_op = settings_view::helper_row(ui, row);
            }
            if let Some(form) = controller.settings_form() {
                frame = settings_view::draw_window(ui, &view, form, uninstall, &live);
            }
        });
        self.settings_live = Some(live);
        if let Some(op) = helper_op {
            self.dispatch(event_loop, UiMsg::HelperRequest(op));
        }
        if frame.uninstall {
            self.dispatch(event_loop, UiMsg::UninstallOpen);
        }
        for msg in frame.msgs {
            self.dispatch(event_loop, UiMsg::Settings(msg));
        }
        // Task 045: the detail pane's Connect/Disconnect, through the menu item's path.
        if let Some(id) = frame.menu {
            self.dispatch(event_loop, UiMsg::Menu(id.to_string()));
        }
    }

    /// Opens the popover when the controller asked (task 037) and the item exists; a wish made
    /// before the item exists stays with the controller until then. The icon's rect comes from
    /// the tray item, else the last click's.
    fn apply_menu_wish(&mut self, event_loop: &ActiveEventLoop) {
        let Some(controller) = self.controller.as_mut() else {
            return;
        };
        let taken = wish_to_apply(self.tray.is_some(), || controller.take_menu_wish());
        let Some(tray) = &self.tray else {
            return;
        };
        let rect = icon_rect(tray);
        if rect.is_some() {
            self.last_icon_rect = rect;
        }
        let out = popover_on_wish(&mut self.popover, taken, Instant::now());
        self.apply_popover(event_loop, out);
    }

    /// Feeds `input` to the popover's state table and applies the output.
    fn popover_input(&mut self, event_loop: &ActiveEventLoop, input: PopoverInput) {
        let out = self.popover.on(input, Instant::now());
        self.apply_popover(event_loop, out);
    }

    /// Applies a state-table output: open (place and make the window), close (drop it), focus.
    fn apply_popover(&mut self, event_loop: &ActiveEventLoop, out: PopoverOutput) {
        match out {
            PopoverOutput::Nothing => {}
            PopoverOutput::Close => self.popover_window = None,
            PopoverOutput::Focus => {
                if let Some(w) = &self.popover_window {
                    w.window.focus();
                }
            }
            PopoverOutput::Open => {
                let Some(controller) = &self.controller else {
                    return;
                };
                let model = PopoverModel::of(&controller.view(Instant::now()));
                let monitors = monitors_of(event_loop.available_monitors());
                let p = keep_inside_visible(
                    event_loop,
                    place(
                        self.last_icon_rect,
                        f64::from(WIDTH),
                        f64::from(model.height()),
                        &monitors,
                    ),
                );
                let attrs = popover_window_attributes(
                    LogicalPosition::new(p.x, p.y),
                    LogicalSize::new(f64::from(WIDTH), p.h),
                );
                match EguiWindow::open(event_loop, attrs, self.proxy.clone()) {
                    Ok(window) => {
                        theme::install(window.egui_ctx());
                        window.request_redraw();
                        self.popover_window = Some(PopoverWin {
                            window,
                            shown: None,
                            monitors,
                            height: p.h,
                            had_focus: false,
                        });
                    }
                    Err(e) => {
                        tracing::error!(event = "popover_window_failed", reason = %e);
                        self.popover_input(event_loop, PopoverInput::WindowFailed);
                    }
                }
            }
        }
    }

    /// Task 045: an appearance change (`ThemeChanged`) in the password prompt, the code dialog
    /// or the trust window becomes `UiMsg::Appearance`, as in the Settings window and the
    /// popover (which send their own); other events and other windows: nothing.
    fn dialog_theme_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        event: &WindowEvent,
    ) {
        let dialogs = [
            self.prompt_window.as_ref().map(|(w, _)| w.id()),
            self.otp_window.as_ref().map(|(w, _)| w.id()),
            self.trust_window.as_ref().map(EguiWindow::id),
        ];
        if let Some(msg) = dialog_theme_msg(id, dialogs, event) {
            self.dispatch(event_loop, msg);
        }
    }

    /// Redraws the open Settings window when its live card changed (task 045: the uptime step,
    /// a state change), as the popover does with its model.
    fn refresh_settings(&mut self) {
        let (Some(window), Some(controller)) = (&self.settings_window, &self.controller) else {
            return;
        };
        let live = LiveCard::of(&controller.view(Instant::now()));
        if settings_live_changed(self.settings_live.as_ref(), &live) {
            window.request_redraw();
        }
    }

    /// Re-places and redraws the open popover when its model changed (live card).
    fn refresh_popover(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(win), Some(controller)) = (&mut self.popover_window, &self.controller) else {
            return;
        };
        let mut model = PopoverModel::of(&controller.view(Instant::now()));
        let Some(shown) = &win.shown else {
            return;
        };
        // Task 045.02: a shown popover has had a frame, so its context has fonts.
        popover_view::fit_subtitle_rows(win.window.egui_ctx(), &mut model);
        if *shown == model {
            return;
        }
        if (shown.height() - model.height()).abs() > f32::EPSILON {
            let monitors = monitors_of(event_loop.available_monitors());
            let p = keep_inside_visible(
                event_loop,
                place(
                    self.last_icon_rect,
                    f64::from(WIDTH),
                    f64::from(model.height()),
                    &monitors,
                ),
            );
            win.window
                .set_outer_position(LogicalPosition::new(p.x, p.y));
            win.window
                .request_inner_size(LogicalSize::new(f64::from(WIDTH), p.h));
            win.height = p.h;
        }
        win.window.request_redraw();
    }

    /// Draws one popover frame and acts on what the user did: a chosen row closes the popover,
    /// then sends its click; a switch flip sends its click; Esc closes.
    fn draw_popover(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(win), Some(controller)) = (&mut self.popover_window, &self.controller) else {
            return;
        };
        let mut model = PopoverModel::of(&controller.view(Instant::now()));
        let _ = theme::apply(win.window.egui_ctx(), controller.appearance());
        // Task 045.02: a Failed card's reason rows as the last frame drew them; after this
        // frame, a change re-places the window (`refresh_popover`).
        popover_view::fit_subtitle_rows(win.window.egui_ctx(), &mut model);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a window height in points fits an f32"
        )]
        let list_h = model.list_height(win.height as f32);
        let mut actions = Vec::new();
        win.window
            .frame(|ui| actions = popover_view::draw(ui, &model, list_h));
        let mut drawn = model.clone();
        popover_view::fit_subtitle_rows(win.window.egui_ctx(), &mut drawn);
        let refit = (drawn.height() - model.height()).abs() > f32::EPSILON;
        win.shown = Some(model);
        for action in actions {
            match action {
                PopoverAction::Choose(id) => {
                    self.popover_input(event_loop, PopoverInput::Chosen);
                    self.dispatch(event_loop, UiMsg::Menu(id.to_string()));
                }
                PopoverAction::Toggle(id) => {
                    self.dispatch(event_loop, UiMsg::Menu(id.to_string()));
                }
                PopoverAction::Close => self.popover_input(event_loop, PopoverInput::Escape),
            }
        }
        if refit {
            self.refresh_popover(event_loop);
        }
    }

    fn render(&mut self, now: Instant) -> Result<()> {
        let Some(controller) = &self.controller else {
            return Ok(());
        };
        let view = controller.view(now);
        let fail = self.test_tray_fail;
        let made = ensure_item(&mut self.tray, controller.tray_due(now), || {
            if fail {
                anyhow::bail!("cannot create the menu-bar item: test failure");
            }
            TrayIconBuilder::new()
                .with_icon_templated(icon_of(&view)?)
                .with_tooltip("OpenConnect UI")
                .with_autosave_name(AUTOSAVE_NAME)
                .build()
                .context("cannot create the menu-bar item")
        })?;
        match made {
            Made::NotDue => Ok(()),
            Made::New => {
                let name = self
                    .tray
                    .as_ref()
                    .and_then(crate::platform::status_item_autosave_name);
                if let Some(name) = name {
                    tracing::info!(event = "tray_created", autosave = %name);
                } else {
                    tracing::info!(event = "tray_created");
                }
                self.hidden_check.arm(now);
                self.shown = Some(Shown { view });
                self.on_item_made(now);
                Ok(())
            }
            Made::Existing => {
                let (Some(tray), Some(shown)) = (&self.tray, &mut self.shown) else {
                    return Ok(());
                };
                if (shown.view.icon, shown.view.frame) != (view.icon, view.frame) {
                    tray.set_icon_templated(Some(icon_of(&view)?))
                        .context("cannot set the tray icon")?;
                }
                shown.view = view;
                Ok(())
            }
        }
    }

    /// The self-tests' step once the item exists: print `tray-ready`; `--self-test-popover`
    /// sends two `Activate { Menu }` (a second launch's message) and checks the popover
    /// [`POPOVER_HOLD`] later; `--self-test-tray-place` waits for the place check
    /// ([`TrayApp::place_check`]); `--self-test-quit` quits now, through the same path a click on
    /// "Quit" takes.
    fn on_item_made(&mut self, now: Instant) {
        if !self.self_test_quit && !self.self_test_popover && !self.self_test_tray_place {
            return;
        }
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "tray-ready").and_then(|()| out.flush());
        if self.self_test_tray_place {
            return;
        }
        if self.self_test_popover {
            for _ in 0..2 {
                let _ = self.proxy.send_event(UserEvent::Ui(UiMsg::Activate(
                    ocui_core::control::ActivateTarget::Menu,
                )));
            }
            self.popover_check_at = Some(now + POPOVER_HOLD);
        } else {
            let _ = self
                .proxy
                .send_event(UserEvent::Menu(MenuId::Quit.to_string()));
        }
    }

    /// The item's one place check ([`hidden_check`]) once it is due, on the item's rect and the
    /// monitors read now; `--self-test-tray-place` prints its word, then quits through the
    /// menu-event path.
    fn place_check(&mut self, event_loop: &ActiveEventLoop, now: Instant) {
        let tray = self.tray.as_ref();
        let place = hidden_check(&mut self.hidden_check, now, || {
            (
                tray.and_then(icon_rect),
                monitors_of(event_loop.available_monitors()),
            )
        });
        if let (Some(place), true) = (place, self.self_test_tray_place) {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "tray-place on-bar={}", place.word()).and_then(|()| out.flush());
            let _ = self
                .proxy
                .send_event(UserEvent::Menu(MenuId::Quit.to_string()));
        }
    }

    /// `--self-test-popover`'s report at its deadline: one line, `popover-closed` or
    /// `popover-open visible-area=<word>` ([`visible_area_word`]), then Quit.
    fn popover_check(&mut self, now: Instant) {
        if self.popover_check_at.is_none_or(|at| now < at) {
            return;
        }
        self.popover_check_at = None;
        let line = match &self.popover_window {
            None => "popover-closed".to_string(),
            Some(win) => format!(
                "popover-open visible-area={}",
                visible_area_word(
                    win.window.outer_frame(),
                    crate::platform::primary_visible_area()
                )
            ),
        };
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
        let _ = self
            .proxy
            .send_event(UserEvent::Menu(MenuId::Quit.to_string()));
    }
}

impl ApplicationHandler<UserEvent> for TrayApp {
    /// Task 037: once the loop runs (after `AppKit`'s `finishLaunching`), the reopen Apple
    /// event handler is installed, so a reopen of the running app reaches the controller (task
    /// 046: the popover, or the Settings window while the Dock icon shows). Task 046: with it,
    /// the Dock driver, the Dock menu and the quit handler.
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        if self.reopen.is_some() {
            return;
        }
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            self.reopen = Some(crate::platform::install_reopen_handler(
                mtm,
                Arc::new(ProxySink(Mutex::new(self.proxy.clone()))),
            ));
            // Task 046: the Dock presence, its menu and the quit handler.
            self.dock = Some(DockDriver::new(crate::platform::MacDockPresence::new(mtm)));
            self.dock_guard = Some(crate::platform::install_dock(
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
        if self
            .popover_window
            .as_ref()
            .is_some_and(|w| w.window.id() == id)
        {
            match event {
                WindowEvent::RedrawRequested => self.draw_popover(event_loop),
                other => {
                    let msg = settings_event_msg(&other);
                    let had_focus = self.popover_window.as_mut().is_some_and(|w| {
                        w.had_focus |= other == WindowEvent::Focused(true);
                        w.had_focus
                    });
                    match popover_event_input(&other, had_focus) {
                        Some(input) => self.popover_input(event_loop, input),
                        None => {
                            if let Some(win) = &mut self.popover_window {
                                win.window.on_event(&other);
                            }
                        }
                    }
                    if let Some(msg) = msg {
                        self.dispatch(event_loop, msg);
                    }
                }
            }
            return;
        }
        if self.window_key_command(event_loop, id, &event) {
            return;
        }
        self.dialog_theme_event(event_loop, id, &event);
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
        if self.uninstall_window.as_ref().is_some_and(|w| w.id() == id) {
            self.uninstall_window_event(event_loop, event);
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
        let recording = self.recording();
        let Some(window) = self.settings_window.as_mut().filter(|w| w.id() == id) else {
            return;
        };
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
            UserEvent::TrayClick(rect) => {
                self.last_icon_rect = Some(rect);
                self.popover_input(event_loop, PopoverInput::TrayClick);
                return;
            }
            UserEvent::Ui(UiMsg::Reopen) => reopen_msg(self.dock.as_ref()),
            UserEvent::Ui(msg) => {
                let out = popover_on_msg(&mut self.popover, &msg, Instant::now());
                self.apply_popover(event_loop, out);
                msg
            }
            UserEvent::AccessKit(e) => {
                if let Some(w) = self
                    .popover_window
                    .as_mut()
                    .filter(|w| w.window.id() == e.window_id)
                {
                    w.window.on_accesskit(&e.window_event);
                } else if let Some(w) = self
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
                } else if let Some(w) = self
                    .uninstall_window
                    .as_mut()
                    .filter(|w| w.id() == e.window_id)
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
        // Task 046: once per loop iteration, the Dock presence follows the open windows.
        let open = self.open_windows();
        if let (Some(dock), Some(controller)) = (self.dock.as_mut(), self.controller.as_ref()) {
            dock.sync(open, controller.show_in_dock());
        }
        let now = Instant::now();
        self.popover_check(now);
        self.place_check(event_loop, now);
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
        // Task 043: while the popover is open, the monitor list is compared every
        // `DISPLAY_POLL`.
        let display_change = self.popover_window.as_ref().and_then(|win| {
            display_input(&win.monitors, &monitors_of(event_loop.available_monitors()))
        });
        if let Some(input) = display_change {
            self.popover_input(event_loop, input);
        }
        let popover_at = self.popover_window.as_ref().and_then(|w| {
            w.window.poll_repaint(now);
            w.window.repaint_at().filter(|at| *at > now)
        });
        let display_at = self.popover_window.as_ref().map(|_| now + DISPLAY_POLL);
        if let Some(controller) = &self.controller {
            let next = [
                controller.next_deadline(now),
                window_at,
                prompt_at,
                trust_at,
                otp_at,
                popover_at,
                display_at,
                self.quit_at,
                self.popover_check_at,
                self.hidden_check.due_at(),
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
/// menu-event path; with `self_test_popover` it prints `tray-ready`, opens the popover and
/// reports it [`POPOVER_HOLD`] later, then quits the same way; with `self_test_tray_place` it
/// prints `tray-ready`, then the item's place at its check, then quits the same way.
///
/// # Errors
/// When it is not on the main thread, or the event loop, runtime or keeper can't start.
pub fn run(opts: TrayOptions) -> Result<RunEnd> {
    let event_loop = crate::platform::event_loop().context("cannot create the event loop")?;
    let desktop = crate::platform::main_desktop().context("not on the main thread")?;
    let proxy = event_loop.create_proxy();
    // Task 043: a click on the item opens or closes the popover (the item has no menu).
    let click_proxy = Mutex::new(proxy.clone());
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let (Some(rect), Ok(proxy)) = (tray_click_of(&event), click_proxy.lock()) {
            let _ = proxy.send_event(UserEvent::TrayClick(rect));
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
            translocated: crate::platform::uninstall::running_app_translocated(),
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
        self_test_popover: opts.self_test_popover,
        self_test_tray_place: opts.self_test_tray_place,
        hidden_check: HiddenCheck::default(),
        popover_check_at: None,
        test_tray_fail: opts.test_tray_fail,
        quit_at: opts.quit_after.map(|d| Instant::now() + d),
        exit_code: 0,
        settings_window: None,
        settings_live: None,
        prompt_window: None,
        trust_window: None,
        otp_window: None,
        uninstall_window: None,
        finish_plan: None,
        otp_countdown: String::new(),
        key_mods: ModifiersState::empty(),
        reopen: None,
        dock: None,
        dock_guard: None,
        popover: PopoverState::default(),
        popover_window: None,
        last_icon_rect: None,
    };
    if let Some(what) = opts.start_activation {
        let _ = app.proxy.send_event(UserEvent::Ui(UiMsg::Activate(what)));
    }
    event_loop
        .run_app(&mut app)
        .context("the event loop failed")?;
    Ok(app.end())
}

/// How the menu-bar app ended (task 029.01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunEnd {
    /// The exit status.
    pub code: u8,
    /// A confirmed uninstall whose script succeeded: `main` runs its post-quit steps.
    pub uninstall: Option<UninstallPlan>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocui_core::status_item::HIDDEN_CHECK_AFTER;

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

    /// Task 045 AC5 (r2 F2e): a `ThemeChanged` of the prompt, the code dialog or the trust
    /// window becomes `UiMsg::Appearance`; another window (Settings, popover, a closed dialog's
    /// old id, an unknown id defined here) or another event makes nothing.
    #[test]
    fn dialog_theme_msg_table() {
        use ocui_core::theme::Appearance;
        use winit::window::Theme;
        let (prompt, otp, trust) = (WindowId::from(1), WindowId::from(2), WindowId::from(3));
        let settings = WindowId::from(4);
        let unknown = WindowId::from(99);
        let open = [Some(prompt), Some(otp), Some(trust)];
        let dark = WindowEvent::ThemeChanged(Theme::Dark);
        let light = WindowEvent::ThemeChanged(Theme::Light);
        for id in [prompt, otp, trust] {
            assert_eq!(
                dialog_theme_msg(id, open, &dark),
                Some(UiMsg::Appearance(Appearance::Dark)),
                "{id:?}"
            );
            assert_eq!(
                dialog_theme_msg(id, open, &light),
                Some(UiMsg::Appearance(Appearance::Light)),
                "{id:?}"
            );
            for other in [WindowEvent::Focused(true), WindowEvent::CloseRequested] {
                assert_eq!(dialog_theme_msg(id, open, &other), None, "{id:?} {other:?}");
            }
        }
        for id in [settings, unknown] {
            assert_eq!(dialog_theme_msg(id, open, &dark), None, "{id:?}");
        }
        // Only the code dialog is open: the prompt's old id makes nothing.
        assert_eq!(
            dialog_theme_msg(prompt, [None, Some(otp), None], &dark),
            None
        );
        assert_eq!(
            dialog_theme_msg(otp, [None, Some(otp), None], &dark),
            Some(UiMsg::Appearance(Appearance::Dark))
        );
    }

    /// Task 045: the Settings window redraws when its live card changed (the uptime step, a
    /// state change) and not for the same card again; before the first draw it does.
    #[test]
    fn settings_live_card_change_redraws() {
        use ocui_core::ipc::TunnelState;
        use ocui_core::profile::{Auth, ProfileId, ProfileName};
        use ocui_core::ui_model::{ProfileEntry, UiModel};
        let t = Instant::now();
        let id = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap();
        let entries = vec![ProfileEntry {
            id,
            name: ProfileName::try_from("Work").unwrap(),
            auth: Auth::Password,
            address: None,
        }];
        let mut m = UiModel::new(entries, false, t);
        let _ = m.on_state(TunnelState::Idle {}, t, 0);
        let idle = LiveCard::of(&m.view(t));
        assert!(settings_live_changed(None, &idle));
        assert!(!settings_live_changed(Some(&idle), &idle.clone()));
        let _ = m.on_state(
            TunnelState::Connected {
                profile_id: id,
                ip: "10.0.0.7".parse().unwrap(),
                since: 0,
            },
            t,
            0,
        );
        let up = LiveCard::of(&m.view(t));
        assert!(settings_live_changed(Some(&idle), &up));
        // One uptime step later (60 s): the card changed.
        let later = LiveCard::of(&m.view(t + std::time::Duration::from_secs(60)));
        assert!(settings_live_changed(Some(&up), &later));
        assert!(!settings_live_changed(
            Some(&up),
            &LiveCard::of(&m.view(t + std::time::Duration::from_secs(30)))
        ));
    }

    /// Task 043.03: without a tray item the windows are centred by the last icon rect read,
    /// and by none when none was read.
    #[test]
    fn window_icon_falls_back_to_the_last_rect() {
        let last = Rect {
            x: 4500.0,
            y: 0.0,
            w: 30.0,
            h: 24.0,
        };
        assert_eq!(window_icon(None, Some(last)), Some(last));
        assert_eq!(window_icon(None, None), None);
    }

    /// The position the attribute tests pass (task 043.02 D9).
    fn centred_at() -> winit::dpi::Position {
        winit::dpi::Position::Logical(LogicalPosition::new(366.0, 247.5))
    }

    /// Task 043.02 D9 (with task 013's title, size and fixed size): the trust window opens at
    /// the given position.
    #[test]
    fn trust_window_attributes_match_the_task() {
        let a = trust_window_attributes(
            "Trust this server?",
            Some(LogicalPosition::new(366.0, 247.5)),
        );
        assert_eq!(a.position, Some(centred_at()));
        assert_eq!(
            trust_window_attributes("Trust this server?", None).position,
            None
        );
        assert_eq!(a.title, "Trust this server?");
        assert!(!a.resizable);
        let [w, h] = trust_view::SIZE;
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                f64::from(w),
                f64::from(h)
            )))
        );
    }

    /// Task 011 (r1 note N3): the Settings window's title, size and resizability; task 043.02:
    /// its position.
    #[test]
    fn settings_window_attributes_match_the_task() {
        let a = settings_window_attributes(Some(LogicalPosition::new(366.0, 247.5)));
        assert_eq!(a.position, Some(centred_at()));
        assert_eq!(settings_window_attributes(None).position, None);
        assert_eq!(a.title, "OpenConnect UI Settings");
        assert!(a.resizable);
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                1120.0, 720.0
            )))
        );
        assert_eq!(
            a.min_inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                940.0, 560.0
            )))
        );
    }

    /// T31 (task 012 D12): the password prompt's title, size, fixed size and level; task 043.02:
    /// its position.
    #[test]
    fn prompt_window_attributes_match_the_task() {
        let a =
            prompt_window_attributes("Connect to Work", Some(LogicalPosition::new(366.0, 247.5)));
        assert_eq!(a.position, Some(centred_at()));
        assert_eq!(
            prompt_window_attributes("Connect to Work", None).position,
            None
        );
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

    /// Task 018: the code dialog's title, size, fixed size and level; task 043.02: its position.
    #[test]
    fn otp_window_attributes_match_the_task() {
        let a = otp_window_attributes("Code for Work", Some(LogicalPosition::new(366.0, 247.5)));
        assert_eq!(a.position, Some(centred_at()));
        assert_eq!(otp_window_attributes("Code for Work", None).position, None);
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

    struct Chan(Mutex<std::sync::mpsc::Sender<UiMsg>>);

    impl UiSink for Chan {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().unwrap().send(msg).is_ok()
        }
    }

    fn tray_rect() -> tray_icon::Rect {
        tray_icon::Rect {
            size: tray_icon::dpi::PhysicalSize::new(44, 48),
            position: tray_icon::dpi::PhysicalPosition::new(1000.0, 0.0),
        }
    }

    fn click(button: MouseButton, button_state: MouseButtonState) -> TrayIconEvent {
        TrayIconEvent::Click {
            id: tray_icon::TrayIconId::new("t"),
            position: tray_icon::dpi::PhysicalPosition::new(1010.0, 10.0),
            rect: tray_rect(),
            button,
            button_state,
        }
    }

    /// Task 043 T29: only a left or right mouse-down is a click, with the item's rect.
    #[test]
    fn only_left_or_right_down_is_a_click() {
        let want = Some(Rect {
            x: 1000.0,
            y: 0.0,
            w: 44.0,
            h: 48.0,
        });
        for b in [MouseButton::Left, MouseButton::Right] {
            assert_eq!(
                tray_click_of(&click(b, MouseButtonState::Down)),
                want,
                "{b:?}"
            );
            assert_eq!(
                tray_click_of(&click(b, MouseButtonState::Up)),
                None,
                "{b:?}"
            );
        }
        assert_eq!(
            tray_click_of(&click(MouseButton::Middle, MouseButtonState::Down)),
            None
        );
        let id = || tray_icon::TrayIconId::new("t");
        let position = tray_icon::dpi::PhysicalPosition::new(0.0, 0.0);
        for other in [
            TrayIconEvent::Enter {
                id: id(),
                position,
                rect: tray_rect(),
            },
            TrayIconEvent::Move {
                id: id(),
                position,
                rect: tray_rect(),
            },
            TrayIconEvent::Leave {
                id: id(),
                position,
                rect: tray_rect(),
            },
            TrayIconEvent::DoubleClick {
                id: id(),
                position,
                rect: tray_rect(),
                button: MouseButton::Left,
            },
        ] {
            assert_eq!(tray_click_of(&other), None, "{other:?}");
        }
    }

    /// Task 043 T24 (AC 7): a taken menu wish (Activate) opens a closed popover and focuses an
    /// open one; no wish changes nothing.
    #[test]
    fn menu_wish_feeds_activate() {
        let now = Instant::now();
        let mut s = PopoverState::default();
        assert_eq!(popover_on_wish(&mut s, false, now), PopoverOutput::Nothing);
        assert_eq!(s, PopoverState::default());
        assert_eq!(popover_on_wish(&mut s, true, now), PopoverOutput::Open);
        assert_eq!(s, PopoverState::Open);
        assert_eq!(popover_on_wish(&mut s, false, now), PopoverOutput::Nothing);
        assert_eq!(s, PopoverState::Open);
        assert_eq!(popover_on_wish(&mut s, true, now), PopoverOutput::Focus);
        assert_eq!(s, PopoverState::Open);
    }

    /// Task 043 T25 (tray part): a sleep or a wake closes an open popover; other messages
    /// leave it; a closed popover stays closed.
    #[test]
    fn power_message_closes_open_popover() {
        use crate::runtime::PowerEvent;
        let now = Instant::now();
        for p in [PowerEvent::WillSleep, PowerEvent::DidWake] {
            let mut s = PopoverState::Open;
            assert_eq!(
                popover_on_msg(&mut s, &UiMsg::Power(p), now),
                PopoverOutput::Close
            );
            assert_eq!(s, PopoverState::default());
            assert_eq!(
                popover_on_msg(&mut s, &UiMsg::Power(p), now),
                PopoverOutput::Nothing
            );
        }
        for other in [
            UiMsg::Tick,
            UiMsg::Menu("quit".into()),
            UiMsg::State(ocui_core::ipc::TunnelState::Idle {}),
            UiMsg::HotkeyPressed,
        ] {
            let mut s = PopoverState::Open;
            assert_eq!(
                popover_on_msg(&mut s, &other, now),
                PopoverOutput::Nothing,
                "{other:?}"
            );
            assert_eq!(s, PopoverState::Open);
        }
    }

    fn mon(x: f64, w: f64, scale: f64) -> Monitor {
        Monitor {
            rect: Rect {
                x,
                y: 0.0,
                w,
                h: 1000.0,
            },
            scale,
        }
    }

    /// Task 043 T26: the monitor list's changes (added, removed, moved, resized, rescaled) are a
    /// display change; the same list, reordered or not, is none.
    #[test]
    fn monitor_list_change_is_display_changed() {
        let a = mon(0.0, 2880.0, 2.0);
        let b = mon(2880.0, 1920.0, 1.0);
        let shown = [a, b];
        assert_eq!(display_input(&shown, &[a, b]), None);
        assert_eq!(display_input(&shown, &[b, a]), None, "reordered");
        let changed = [
            ("added", vec![a, b, mon(4800.0, 1000.0, 1.0)]),
            ("removed", vec![a]),
            ("moved", vec![a, mon(2900.0, 1920.0, 1.0)]),
            ("resized", vec![a, mon(2880.0, 2560.0, 1.0)]),
            ("rescaled", vec![a, mon(2880.0, 1920.0, 2.0)]),
        ];
        for (what, current) in changed {
            assert_eq!(
                display_input(&shown, &current),
                Some(PopoverInput::DisplayChanged),
                "{what}"
            );
        }
    }

    /// Task 043 T26, 043.01 D1/D7 (window events): `Focused(false)` is `FocusLost` only once
    /// the window has had focus; every other listed event, with or without focus, goes to egui.
    #[test]
    fn window_events_map_to_popover_inputs() {
        assert_eq!(
            popover_event_input(&WindowEvent::Focused(false), true),
            Some(PopoverInput::FocusLost)
        );
        // The creation-time `Focused(false)` (before any `Focused(true)`) is not a focus loss.
        assert_eq!(
            popover_event_input(&WindowEvent::Focused(false), false),
            None
        );
        for had_focus in [false, true] {
            for other in [
                WindowEvent::Focused(true),
                WindowEvent::Moved(winit::dpi::PhysicalPosition::new(1, 2)),
                WindowEvent::Resized(winit::dpi::PhysicalSize::new(640, 472)),
                WindowEvent::RedrawRequested,
                WindowEvent::CloseRequested,
                WindowEvent::ThemeChanged(winit::window::Theme::Dark),
                WindowEvent::Occluded(true),
            ] {
                assert_eq!(popover_event_input(&other, had_focus), None, "{other:?}");
            }
        }
        // `ScaleFactorChanged` can't be built outside winit (its `InnerSizeWriter` is
        // crate-private); the match has no arm for it, and `tray_quit.rs`'s
        // `agent_popover_stays_open_after_activate` shows the popover survives it.
    }

    /// Task 043.01 D4 (AC 4): the item is built once, only when due; a failed build leaves the
    /// slot empty and returns the error.
    #[test]
    fn ensure_item_builds_once_when_due() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let ok = || {
            calls.set(calls.get() + 1);
            Ok(7_u8)
        };
        let mut slot = None;
        assert_eq!(ensure_item(&mut slot, false, ok).unwrap(), Made::NotDue);
        assert_eq!((slot, calls.get()), (None, 0));
        assert_eq!(ensure_item(&mut slot, true, ok).unwrap(), Made::New);
        assert_eq!((slot, calls.get()), (Some(7), 1));
        assert_eq!(ensure_item(&mut slot, true, ok).unwrap(), Made::Existing);
        assert_eq!(ensure_item(&mut slot, false, ok).unwrap(), Made::NotDue);
        assert_eq!((slot, calls.get()), (Some(7), 1));
        let mut empty: Option<u8> = None;
        let err = ensure_item(&mut empty, true, || anyhow::bail!("no item")).unwrap_err();
        assert_eq!(err.to_string(), "no item");
        assert_eq!(empty, None);
    }

    /// Task 043.01 AC 4: `tray_failed` logs the error chain as `tray_failed` and gives exit 1.
    #[test]
    fn tray_failed_logs_and_exits_1() {
        let logs = ocui_test_support::capture_logs();
        let e = anyhow::anyhow!("boom").context("cannot create the menu-bar item");
        assert_eq!(tray_failed(&e), 1);
        let text = logs.text();
        assert!(text.contains("event=\"tray_failed\""), "{text}");
        assert!(
            text.contains("cannot create the menu-bar item: boom"),
            "{text}"
        );
    }

    /// Task 043.01 §13 L2, §8: a menu wish waits (isn't taken) until the item exists.
    #[test]
    fn wish_waits_for_the_item() {
        let taken = std::cell::Cell::new(false);
        assert!(!wish_to_apply(false, || {
            taken.set(true);
            true
        }));
        assert!(!taken.get(), "the wish stays with the controller");
        assert!(wish_to_apply(true, || true));
        assert!(!wish_to_apply(true, || false));
    }

    /// Task 043.01 D6 (F4): the self-test's `visible-area` word, every edge on both sides.
    #[test]
    fn visible_area_word_closed_list() {
        let area = Rect {
            x: 0.0,
            y: 37.0,
            w: 1512.0,
            h: 945.0,
        };
        let win = |x: f64, y: f64| Rect {
            x,
            y,
            w: 320.0,
            h: 242.0,
        };
        assert_eq!(
            visible_area_word(Some(win(1184.0, 41.0)), Some(area)),
            "yes"
        );
        assert_eq!(
            visible_area_word(Some(win(0.0, 37.0)), Some(area)),
            "yes",
            "top-left edge"
        );
        assert_eq!(
            visible_area_word(Some(win(1192.0, 740.0)), Some(area)),
            "yes",
            "bottom-right edge"
        );
        for (what, w) in [
            ("under the bar", win(1184.0, 26.0)),
            ("left", win(-0.5, 41.0)),
            ("right", win(1192.5, 41.0)),
            ("below", win(1184.0, 740.5)),
        ] {
            assert_eq!(visible_area_word(Some(w), Some(area)), "no", "{what}");
        }
        assert_eq!(visible_area_word(None, Some(area)), "unknown");
        assert_eq!(visible_area_word(Some(win(1184.0, 41.0)), None), "unknown");
        assert_eq!(visible_area_word(None, None), "unknown");
    }

    /// Task 043 T30: the popover window's attributes.
    #[test]
    fn popover_window_attributes_match_the_task() {
        let a = popover_window_attributes(
            LogicalPosition::new(351.0, 28.0),
            LogicalSize::new(320.0, 300.0),
        );
        assert_eq!(a.title, "OpenConnect UI");
        assert!(!a.decorations);
        assert!(!a.resizable);
        assert_eq!(a.window_level, winit::window::WindowLevel::AlwaysOnTop);
        assert_eq!(
            a.position,
            Some(winit::dpi::Position::Logical(LogicalPosition::new(
                351.0, 28.0
            )))
        );
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(LogicalSize::new(320.0, 300.0)))
        );
    }

    /// Task 037 T-F1a (task 046 T35): the reopen handler's body sends exactly one `Reopen`; it
    /// becomes `Activate(Settings)` while the Dock driver is `Regular`, `Activate(Menu)` while
    /// `Accessory` or without a driver.
    #[test]
    fn reopen_forwards_reopen() {
        use ocui_core::dock::Policy;
        struct Yes;
        impl DockPresence for Yes {
            fn set(&self, _: Policy) -> bool {
                true
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        reopen_forwarded(&Chan(Mutex::new(tx)));
        assert_eq!(rx.try_recv().unwrap(), UiMsg::Reopen);
        assert!(rx.try_recv().is_err());
        let menu = UiMsg::Activate(ActivateTarget::Menu);
        assert_eq!(reopen_msg::<Yes>(None), menu);
        let mut d = DockDriver::new(Yes);
        assert_eq!(reopen_msg(Some(&d)), menu);
        d.sync(OpenWindows::of([true, false, false, false, false]), true);
        assert_eq!(
            reopen_msg(Some(&d)),
            UiMsg::Activate(ActivateTarget::Settings)
        );
        d.sync(OpenWindows::of([false; 5]), true);
        assert_eq!(reopen_msg(Some(&d)), menu);
    }

    /// Task 046 T34: the Dock menu items' messages.
    #[test]
    fn dock_menu_msgs() {
        assert_eq!(
            dock_menu_msg(DockMenuItem::Open),
            UiMsg::Activate(ActivateTarget::Settings)
        );
        assert_eq!(
            dock_menu_msg(DockMenuItem::Quit),
            UiMsg::Menu("quit".into())
        );
    }

    /// Task 046 T37 (G1): a user quit takes the popover's Quit path, a system quit terminates.
    #[test]
    fn quit_event_action_table() {
        assert_eq!(
            quit_event_action(QuitKind::User),
            QuitAction::Send(UiMsg::Menu("quit".into()))
        );
        assert_eq!(quit_event_action(QuitKind::System), QuitAction::Terminate);
    }

    /// Task 046 T36: ⌘W closes each Agent window through its close-button message, ⌘Q quits
    /// through the popover's Quit; the Settings window's keys go to the recorder while it
    /// records; a released or repeated key gives nothing.
    #[test]
    fn window_commands_route() {
        let q = winit::keyboard::Key::Character("q".into());
        let w = winit::keyboard::Key::Character("w".into());
        let cmd = ModifiersState::SUPER;
        assert_eq!(
            key_command(&q, true, false, cmd, false),
            Some(WindowCommand::Quit)
        );
        assert_eq!(
            key_command(&w, true, false, cmd, false),
            Some(WindowCommand::Close)
        );
        assert_eq!(key_command(&q, true, false, cmd, true), None, "recording");
        assert_eq!(key_command(&q, false, false, cmd, false), None, "released");
        assert_eq!(key_command(&q, true, true, cmd, false), None, "repeat");
        for (window, close) in [
            (
                DockWindow::Settings,
                UiMsg::Settings(SettingsMsg::CloseRequested),
            ),
            (
                DockWindow::PasswordPrompt,
                UiMsg::Prompt(PromptMsg::CloseRequested),
            ),
            (DockWindow::CodeDialog, UiMsg::Otp(OtpMsg::CloseRequested)),
            (DockWindow::Trust, UiMsg::Trust(TrustMsg::CloseRequested)),
            (DockWindow::Uninstall, UiMsg::Uninstall(ConfirmMsg::Cancel)),
        ] {
            assert_eq!(
                window_command_msg(window, WindowCommand::Close),
                close,
                "{window:?}"
            );
            assert_eq!(
                window_command_msg(window, WindowCommand::Quit),
                UiMsg::Menu("quit".into()),
                "{window:?}"
            );
        }
    }

    /// The developer's notch Mac: 3024 × 1964 pixels at 2×.
    fn notch_mac() -> Vec<Monitor> {
        vec![Monitor {
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 3024.0,
                h: 1964.0,
            },
            scale: 2.0,
        }]
    }

    /// The log lines (from the `event=` field on) that name `event`.
    fn events(text: &str, event: &str) -> Vec<String> {
        let key = format!("event=\"{event}\"");
        text.lines()
            .filter_map(|l| l.find(&key).map(|at| l[at..].to_owned()))
            .collect()
    }

    /// Task 043.02 AC 3, §13 L2: an item rect off every menu-bar band 500 ms after the item is
    /// made logs `tray_hidden_suspected` once, with pixels and a count only; the rect and the
    /// monitors are read only when the check is due.
    #[test]
    fn hidden_item_logs_tray_hidden_suspected_once() {
        use std::cell::Cell;
        use std::time::Duration;
        let logs = ocui_test_support::capture_logs();
        let t0 = Instant::now();
        let mut check = HiddenCheck::default();
        check.arm(t0);
        let reads = Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            (
                Some(Rect {
                    x: 0.0,
                    y: 1964.0,
                    w: 76.0,
                    h: 44.0,
                }),
                notch_mac(),
            )
        };
        assert_eq!(
            hidden_check(&mut check, t0 + Duration::from_millis(499), read),
            None
        );
        assert_eq!(reads.get(), 0, "not read before the check is due");
        assert_eq!(
            hidden_check(&mut check, t0 + Duration::from_millis(500), read),
            Some(ItemPlace::Hidden)
        );
        assert_eq!(reads.get(), 1);
        for later in [Duration::from_millis(501), Duration::from_secs(10)] {
            assert_eq!(hidden_check(&mut check, t0 + later, read), None);
        }
        assert_eq!(reads.get(), 1, "read once");
        assert_eq!(
            events(&logs.text(), "tray_hidden_suspected"),
            ["event=\"tray_hidden_suspected\" x=0 y=1964 w=76 h=44 monitors=1"]
        );
    }

    /// Task 043.02 AC 3: an item on the bar logs nothing.
    #[test]
    fn item_on_the_bar_logs_nothing() {
        let logs = ocui_test_support::capture_logs();
        let t0 = Instant::now();
        let mut check = HiddenCheck::default();
        check.arm(t0);
        let shown = Rect {
            x: 1838.0,
            y: 0.0,
            w: 76.0,
            h: 66.0,
        };
        assert_eq!(
            hidden_check(&mut check, t0 + HIDDEN_CHECK_AFTER, || (
                Some(shown),
                notch_mac()
            )),
            Some(ItemPlace::OnBar)
        );
        let text = logs.text();
        assert!(events(&text, "tray_hidden_suspected").is_empty(), "{text}");
        assert!(events(&text, "tray_place_unknown").is_empty(), "{text}");
    }

    /// Task 043.02 AC 3: no rect → `Unknown`, logged `tray_place_unknown`, never hidden.
    #[test]
    fn no_rect_is_unknown_and_logs_tray_place_unknown() {
        let logs = ocui_test_support::capture_logs();
        let t0 = Instant::now();
        let mut check = HiddenCheck::default();
        check.arm(t0);
        assert_eq!(
            hidden_check(&mut check, t0 + HIDDEN_CHECK_AFTER, || (None, notch_mac())),
            Some(ItemPlace::Unknown)
        );
        let text = logs.text();
        assert_eq!(
            events(&text, "tray_place_unknown"),
            ["event=\"tray_place_unknown\""]
        );
        assert!(events(&text, "tray_hidden_suspected").is_empty(), "{text}");
    }
}
