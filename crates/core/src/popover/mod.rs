//! The menu-bar popover (task 043, ADR 0017): what it shows ([`PopoverModel`], built from the
//! menu's [`View`]), its size ([`PopoverModel::height`], [`PopoverModel::list_height`]), when it
//! opens and closes ([`PopoverState`]), its keys ([`key_command`]) and where it goes on screen
//! ([`place`]) and where a normal window opens ([`centre`]). No egui, no winit, no OS call: the Agent's `ui/` draws it and feeds it events.
//!
//! Items, by this closed table over the menu's items (an exhaustive match on [`MenuId`]):
//!
//! | item | popover |
//! | --- | --- |
//! | separator | dropped |
//! | `Status` | the card: title, subtitle ([`Card::subtitle`]), fields, traffic line ([`Card::traffic`]), then the action button ([`Card::action`], task 045.02) or the switch |
//! | `Traffic` | dropped (the card draws [`Card::traffic`], task 045.02) |
//! | `HelperAction` | action row, dropped while [`Card::action`] targets it (task 045.02) |
//! | `CancelSignIn`, `KillSwitchOff` | action row |
//! | `EditProfile(_)` | dropped (the card's action, task 045.02) |
//! | `HelperNote`, `Note`, `HotkeyNote` | note |
//! | `NoProfiles` | [`EmptyKind::NoProfiles`]: action row `Add Profile…` sending `Settings`; [`EmptyKind::Unreadable`]: note |
//! | `Profile(id)`, `Disconnect` | Profile row (dot from the card, the hotkey's label on the [`View::hint`] row; its plain label, Default flag and second line from [`View::profiles`], task 045.01) |
//! | `Settings`, `ViewLogs`, `Quit` | footer (`⌘,` on `Settings…`, `⌘Q` on `Quit`) |
//!
//! Open and close, by this closed table ([`PopoverState::on`]):
//!
//! | state | input | next | output |
//! | --- | --- | --- | --- |
//! | closed by focus loss at `t` | `TrayClick` before `t + REOPEN_GRACE` | closed | `Nothing` |
//! | closed | `TrayClick` otherwise, `Activate` | open | `Open` |
//! | closed | `Escape`, `FocusLost`, `Chosen`, `SleepWake`, `DisplayChanged`, `WindowFailed` | closed | `Nothing` |
//! | open | `TrayClick`, `Escape`, `Chosen`, `SleepWake`, `DisplayChanged`, `WindowFailed` | closed | `Close` |
//! | open | `FocusLost` | closed by focus loss at `now` | `Close` |
//! | open | `Activate` | open | `Focus` |

use std::time::{Duration, Instant};

use crate::traffic::{card_traffic_label, card_traffic_text};
#[cfg(doc)]
use crate::ui_model::Card;
use crate::ui_model::{
    CardAction, CardField, Dot, EmptyKind, IconKind, ItemSpec, MenuId, Switch, View,
};

#[cfg(test)]
mod tests;

/// How long after a focus-loss close a tray click is taken as the click that caused it
/// (unverified against `AppKit`'s event order; task 043 Known limit).
pub const REOPEN_GRACE: Duration = Duration::from_millis(300);
/// How often the monitor list is compared while the popover is open (task 043 Known limit).
pub const DISPLAY_POLL: Duration = Duration::from_millis(500);

/// The popover's width, in points (task 045: the redesign canvas).
pub const WIDTH: f32 = 380.0;
/// The outer margin, in points.
pub const PAD: f32 = 14.0;
/// The card without the connected fields: its padding, the state row, the subtitle line
/// ([`SUBTITLE_H`], left out when the card has none) and the Connect/Disconnect button, in
/// points (task 045).
pub const CARD_H: f32 = 142.0;
/// The card's subtitle line and the gap above it, in points (task 045.01).
pub const SUBTITLE_H: f32 = 30.0;
/// What the connected fields (the Profile name and the IP line) add to the card, in points.
pub const FIELDS_H: f32 = 26.0;
/// The card's traffic line under the IP field, in points (task 045.02).
pub const TRAFFIC_H: f32 = 20.0;
/// Each row of a Failed card's reason after the first, in points (task 045.02).
pub const REASON_ROW_H: f32 = 18.0;
/// The most rows a Failed card's reason wraps to before it is cut with `…` (task 045.02).
pub const REASON_MAX_ROWS: u8 = 3;
/// The characters one reason row holds at the card's width (task 045.02; checked for every
/// Failed subtitle by the Agent's render test, Known limit: other texts are not).
pub const REASON_CHARS_PER_ROW: usize = 44;
/// The `PROFILES` caption above the Profile rows, in points (task 045).
pub const LABEL_H: f32 = 28.0;
/// One row, in points.
pub const ROW_H: f32 = 48.0;
/// One note, in points.
pub const NOTE_H: f32 = 22.0;
/// The footer: its line, its padding and its 44-point buttons, in points (task 045).
pub const FOOTER_H: f32 = 68.0;
/// The space between sections, in points.
pub const GAP: f32 = 10.0;
/// The Kill switch row's second line (task 045): what the kill switch does.
pub const KILL_SWITCH_HINT: &str = "Block traffic if the Tunnel drops";
/// The Kill switch row's label (task 045).
pub const KILL_SWITCH: &str = "Kill switch";
/// The Profile rows shown before the list scrolls.
pub const MAX_PROFILE_ROWS: usize = 8;

/// The empty state's row label.
pub const ADD_PROFILE: &str = "Add Profile…";
/// The `Settings…` row's shortcut label.
pub const SETTINGS_SHORTCUT: &str = "⌘,";
/// The `Quit` row's shortcut label.
pub const QUIT_SHORTCUT: &str = "⌘Q";

/// One clickable row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The menu id its click sends.
    pub id: MenuId,
    /// Its label (the menu item's).
    pub label: String,
    /// Whether it can be clicked.
    pub enabled: bool,
    /// The shortcut label drawn on its right.
    pub shortcut: Option<String>,
}

/// A Profile row: the row, its status dot and what it shows besides its label (task 045.01).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    /// The row (its `label` is the AccessKit label).
    pub row: Row,
    /// The dot.
    pub dot: Dot,
    /// The visible label: the row's label written without `★`, and without the `Disconnect`
    /// verb on the active row (task 045.04).
    pub shown: String,
    /// The text drawn at the row's trailing edge (`ProfileInfo::trailing`, task 045.04).
    pub trailing: Option<&'static str>,
    /// Whether it is the Default Profile (the `Default` pill).
    pub default: bool,
    /// The second line, `host · user`.
    pub line: Option<String>,
}

/// Everything the popover draws. It holds the Profile names and the assigned IP: it is drawn,
/// never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverModel {
    /// The card's title.
    pub title: &'static str,
    /// The icon kind (the title's colour).
    pub icon: IconKind,
    /// The status line (today's wording).
    pub status: String,
    /// The card's subtitle ([`Card::subtitle`], task 045.01).
    pub subtitle: Option<String>,
    /// The card's fields.
    pub fields: Vec<(CardField, String)>,
    /// The card's switch.
    pub switch: Switch,
    /// The switch's visible text (`Connect`, `Disconnect` or `Cancel`; task 045.02).
    pub switch_text: &'static str,
    /// The traffic line and its AccessKit label (task 045.02): `Some` only while connected
    /// with a counter reading.
    pub traffic: Option<(String, String)>,
    /// The subtitle's AccessKit label when it differs from the subtitle (task 045.02).
    pub subtitle_label: Option<String>,
    /// The rows the subtitle wraps to: 1, or for a Failed card [`reason_rows`] (task 045.02).
    pub subtitle_rows: u8,
    /// The Failed card's action button, drawn in the switch's place (task 045.02).
    pub action: Option<CardAction>,
    /// The action rows, then the empty state's row.
    pub actions: Vec<Row>,
    /// The notes.
    pub notes: Vec<String>,
    /// The Profile rows and the `Disconnect` row.
    pub profiles: Vec<ProfileRow>,
    /// `Settings…`, `View logs`, `Quit`.
    pub footer: Vec<Row>,
}

#[allow(
    clippy::cast_precision_loss,
    reason = "row counts are tiny (< 2^24), exact in an f32"
)]
const fn rows(n: usize) -> f32 {
    n as f32
}

impl PopoverModel {
    /// The popover of `view` (module table).
    #[must_use]
    pub fn of(view: &View) -> Self {
        let mut actions = Vec::new();
        let mut empty_row = None;
        let mut notes = Vec::new();
        let mut profiles = Vec::new();
        let mut footer = Vec::new();
        for item in &view.items {
            let ItemSpec::Item {
                id, label, enabled, ..
            } = item
            else {
                continue;
            };
            let row = |shortcut: Option<&str>| Row {
                id: *id,
                label: label.clone(),
                enabled: *enabled,
                shortcut: shortcut.map(str::to_owned),
            };
            match id {
                MenuId::Status | MenuId::Traffic | MenuId::EditProfile(_) => {}
                MenuId::HelperAction
                    if view
                        .card
                        .action
                        .as_ref()
                        .is_some_and(|a| a.target == Some(MenuId::HelperAction)) => {}
                MenuId::HelperAction | MenuId::CancelSignIn | MenuId::KillSwitchOff => {
                    actions.push(row(None));
                }
                MenuId::HelperNote | MenuId::Note | MenuId::HotkeyNote => {
                    notes.push(label.clone());
                }
                MenuId::NoProfiles => match view.empty {
                    Some(EmptyKind::NoProfiles) => {
                        let settings = view.item(MenuId::Settings).is_some_and(|(e, _, _)| e);
                        empty_row = Some(Row {
                            id: MenuId::Settings,
                            label: ADD_PROFILE.to_owned(),
                            enabled: settings,
                            shortcut: None,
                        });
                    }
                    Some(EmptyKind::Unreadable) | None => notes.push(label.clone()),
                },
                MenuId::Profile(p) => {
                    let dot = view
                        .card
                        .marked
                        .filter(|(m, _)| m == p)
                        .map_or(Dot::Off, |(_, d)| d);
                    let hint = view.hint.filter(|(h, _)| h == id).map(|(_, s)| s.label());
                    let info = view.profiles.iter().find(|i| i.id == *p);
                    profiles.push(ProfileRow {
                        row: row(hint.as_deref()),
                        dot,
                        shown: info.map_or_else(|| label.clone(), |i| i.shown.clone()),
                        trailing: info.and_then(|i| i.trailing),
                        default: info.is_some_and(|i| i.default),
                        line: info.and_then(|i| i.line.clone()),
                    });
                }
                MenuId::Disconnect => profiles.push(ProfileRow {
                    row: row(None),
                    dot: view.card.marked.map_or(Dot::Off, |(_, d)| d),
                    shown: label.clone(),
                    trailing: None,
                    default: false,
                    line: None,
                }),
                MenuId::Settings => footer.push(row(Some(SETTINGS_SHORTCUT))),
                MenuId::ViewLogs => footer.push(row(None)),
                MenuId::Quit => footer.push(row(Some(QUIT_SHORTCUT))),
            }
        }
        actions.extend(empty_row);
        let subtitle_rows = match (&view.card.action, &view.card.subtitle) {
            (Some(_), Some(sub)) => reason_rows(sub),
            _ => 1,
        };
        Self {
            title: view.card.title,
            icon: view.icon,
            status: view.status.clone(),
            subtitle: view.card.subtitle.clone(),
            fields: view.card.fields.clone(),
            switch: view.card.switch,
            switch_text: view.card.switch.verb.text(),
            traffic: view
                .card
                .traffic
                .map(|t| (card_traffic_text(t), card_traffic_label(t))),
            subtitle_label: view.card.subtitle_label.clone(),
            subtitle_rows,
            action: view.card.action.clone(),
            actions,
            notes,
            profiles,
            footer,
        }
    }

    /// The Profile list's height when nothing is clamped: at most [`MAX_PROFILE_ROWS`] rows.
    fn full_list(&self) -> f32 {
        rows(self.profiles.len().min(MAX_PROFILE_ROWS)) * ROW_H
    }

    /// The popover's height, in points: margins, the card (with [`FIELDS_H`] when it has
    /// connected fields, without [`SUBTITLE_H`] when it has neither fields nor a subtitle, with
    /// [`TRAFFIC_H`] with a traffic line and [`REASON_ROW_H`] per subtitle row after the first;
    /// task 045.02), the action rows, the notes, the `PROFILES` caption and the Profile
    /// list (at most 8 rows; neither without a Profile row), the footer and the two gaps.
    #[must_use]
    pub fn height(&self) -> f32 {
        let fields = match (self.fields.is_empty(), &self.subtitle) {
            (false, _) => FIELDS_H,
            (true, Some(_)) => rows(usize::from(self.subtitle_rows.max(1)) - 1) * REASON_ROW_H,
            (true, None) => -SUBTITLE_H,
        };
        let traffic = if self.traffic.is_some() {
            TRAFFIC_H
        } else {
            0.0
        };
        let list = if self.profiles.is_empty() {
            0.0
        } else {
            LABEL_H + self.full_list()
        };
        2.0 * PAD
            + CARD_H
            + fields
            + traffic
            + rows(self.actions.len()) * ROW_H
            + rows(self.notes.len()) * NOTE_H
            + list
            + FOOTER_H
            + 2.0 * GAP
    }

    /// The Profile list's height in a window `window_h` tall: the full list less what the
    /// window lacks, at least one row; 0 with no Profile row.
    #[must_use]
    pub fn list_height(&self, window_h: f32) -> f32 {
        if self.profiles.is_empty() {
            return 0.0;
        }
        let lack = (self.height() - window_h).max(0.0);
        (self.full_list() - lack).max(ROW_H)
    }
}

/// The rows a Failed card's reason `text` wraps to (task 045.02): its characters over
/// [`REASON_CHARS_PER_ROW`], rounded up, from 1 to [`REASON_MAX_ROWS`].
#[must_use]
pub fn reason_rows(text: &str) -> u8 {
    let n = text.chars().count().div_ceil(REASON_CHARS_PER_ROW);
    u8::try_from(n.clamp(1, usize::from(REASON_MAX_ROWS))).unwrap_or(REASON_MAX_ROWS)
}

/// What may open or close the popover (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverInput {
    /// A click on the menu-bar item.
    TrayClick,
    /// A second launch's `Activate { Menu }` or a reopen of the app (task 037).
    Activate,
    /// Esc in the popover.
    Escape,
    /// The popover window lost focus.
    FocusLost,
    /// A row was chosen (its click is sent after the close).
    Chosen,
    /// The Mac goes to sleep or woke.
    SleepWake,
    /// The monitor list or a scale factor changed.
    DisplayChanged,
    /// The popover window could not be made.
    WindowFailed,
}

/// What the Agent does after an input (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverOutput {
    /// Make and show the popover window.
    Open,
    /// Drop the popover window.
    Close,
    /// Bring the open popover forward.
    Focus,
    /// Nothing.
    Nothing,
}

/// Whether the popover is open (module table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverState {
    /// Closed; `focus_closed_at` is the instant a focus loss closed it, until the next click.
    Closed {
        /// When a focus loss closed it.
        focus_closed_at: Option<Instant>,
    },
    /// Open.
    Open,
}

impl Default for PopoverState {
    fn default() -> Self {
        Self::Closed {
            focus_closed_at: None,
        }
    }
}

impl PopoverState {
    /// Applies `input` at `now` (module table) and returns what to do.
    pub fn on(&mut self, input: PopoverInput, now: Instant) -> PopoverOutput {
        use PopoverInput as I;
        let (next, out) = match (*self, input) {
            (Self::Closed { focus_closed_at }, I::TrayClick) => {
                if focus_closed_at.is_some_and(|at| now < at + REOPEN_GRACE) {
                    (Self::default(), PopoverOutput::Nothing)
                } else {
                    (Self::Open, PopoverOutput::Open)
                }
            }
            (Self::Closed { .. }, I::Activate) => (Self::Open, PopoverOutput::Open),
            (
                s @ Self::Closed { .. },
                I::Escape
                | I::FocusLost
                | I::Chosen
                | I::SleepWake
                | I::DisplayChanged
                | I::WindowFailed,
            ) => (s, PopoverOutput::Nothing),
            (
                Self::Open,
                I::TrayClick
                | I::Escape
                | I::Chosen
                | I::SleepWake
                | I::DisplayChanged
                | I::WindowFailed,
            ) => (Self::default(), PopoverOutput::Close),
            (Self::Open, I::FocusLost) => (
                Self::Closed {
                    focus_closed_at: Some(now),
                },
                PopoverOutput::Close,
            ),
            (Self::Open, I::Activate) => (Self::Open, PopoverOutput::Focus),
        };
        *self = next;
        out
    }

    /// Whether it is open.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self, Self::Open)
    }
}

/// The keys the popover acts on itself (closed list); arrows, Tab, Space and Enter are egui's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopKey {
    /// Esc.
    Escape,
    /// `,`.
    Comma,
    /// `Q`.
    Q,
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCommand {
    /// Close the popover.
    Close,
    /// Choose this row.
    Choose(MenuId),
}

/// The command of `key` with ⌘ held (`command`) or not: Esc → close; ⌘, → `Settings…`;
/// ⌘Q → `Quit`; `,` and `Q` without ⌘ → nothing.
#[must_use]
pub const fn key_command(key: PopKey, command: bool) -> Option<KeyCommand> {
    match (key, command) {
        (PopKey::Escape, _) => Some(KeyCommand::Close),
        (PopKey::Comma, true) => Some(KeyCommand::Choose(MenuId::Settings)),
        (PopKey::Q, true) => Some(KeyCommand::Choose(MenuId::Quit)),
        (PopKey::Comma | PopKey::Q, false) => None,
    }
}

/// A rectangle (physical pixels or logical points, as each use says), top-left origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Rect {
    fn scaled(self, by: f64) -> Self {
        Self {
            x: self.x / by,
            y: self.y / by,
            w: self.w / by,
            h: self.h / by,
        }
    }

    fn holds(self, (px, py): (f64, f64)) -> bool {
        (self.x..self.x + self.w).contains(&px) && (self.y..self.y + self.h).contains(&py)
    }

    fn distance(self, (px, py): (f64, f64)) -> f64 {
        let dx = (self.x - px).max(px - (self.x + self.w)).max(0.0);
        let dy = (self.y - py).max(py - (self.y + self.h)).max(0.0);
        dx.hypot(dy)
    }

    fn centre(self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// A monitor as winit reports it: its rect in physical pixels and its scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// Its rect, physical pixels.
    pub rect: Rect,
    /// Its scale factor (physical pixels per point).
    pub scale: f64,
}

/// Where the popover goes: top-left corner and height, logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Height (the asked height, at most the monitor's height less two margins).
    pub h: f64,
}

/// The space kept to the monitor's edges, in points.
pub const MARGIN: f64 = 8.0;
/// The menu bar's height used when the icon's rect is unknown or outside every menu-bar band, in
/// points.
pub const MENU_BAR_H: f64 = 24.0;
/// The space between the icon and the popover, in points.
pub const ICON_GAP: f64 = 4.0;
/// The menu bar heights a tray item's logical height may have, in points (22 on a plain menu
/// bar, up to about 37 beside a camera notch; unverified bounds, task 043 round 2): a reading of
/// the item's physical height over a monitor's scale outside them is not that item's screen.
pub const BAR_H: std::ops::RangeInclusive<f64> = 20.0..=44.0;

/// The tolerance of the menu-bar band's edges, in points (unverified; task 043.02 Known limit K3).
pub const BAND_TOL: f64 = 1.0;

/// Whether the tray item's rect `icon` (physical pixels, as `TrayIcon::rect` gives it) lies in
/// a menu-bar band (task 043.02 D3). `true` only when one monitor `m` of a finite scale above 0,
/// with `icon` and `m`'s rect each read over `m`'s scale, has all six: a width above 0, a height
/// above 0, the left edge at most [`BAND_TOL`] left of the monitor's, the right edge more than
/// [`BAND_TOL`] left of the monitor's (an item flush with the right edge is macOS's parking
/// spot, task 043.02 R3), the top at most [`BAND_TOL`] above the monitor's, the bottom at most
/// the tallest bar ([`BAR_H`]'s end) plus [`BAND_TOL`] below the monitor's top. Everything else
/// is `false`: no monitor, a NaN anywhere (every comparison with it is false), a rect below the
/// band, flush right or off every monitor.
#[must_use]
pub fn in_menu_bar(icon: Rect, monitors: &[Monitor]) -> bool {
    monitors.iter().any(|m| {
        if !(m.scale.is_finite() && m.scale > 0.0) {
            return false;
        }
        let area = m.rect.scaled(m.scale);
        let shown = icon.scaled(m.scale);
        shown.w > 0.0
            && shown.h > 0.0
            && shown.x >= area.x - BAND_TOL
            && shown.x + shown.w < area.x + area.w - BAND_TOL
            && shown.y >= area.y - BAND_TOL
            && shown.y + shown.h <= area.y + *BAR_H.end() + BAND_TOL
    })
}

/// How well monitor `m` (logical rect `area`) explains the icon's physical rect: lower is
/// better, by this order: the converted centre lies on it, the converted height is a menu bar's
/// ([`BAR_H`]), the distance of the converted top from its top edge (its menu bar band), then
/// the distance of the converted centre from it.
fn rank(icon: Rect, m: &Monitor, area: &Rect) -> (bool, bool, f64, f64) {
    let shown = icon.scaled(m.scale);
    (
        !area.holds(shown.centre()),
        !BAR_H.contains(&shown.h),
        (shown.y - area.y).abs(),
        area.distance(shown.centre()),
    )
}

/// The index in `monitors` of the first monitor of the best [`rank`] for the icon's physical
/// rect `icon` (`logical[i]` is `monitors[i]`'s logical rect); `None` without monitors.
fn best_ranked(icon: Rect, monitors: &[Monitor], logical: &[Rect]) -> Option<usize> {
    // The first monitor of the best rank (task 043 round 2 F1: with mixed scales an icon can
    // fall on several monitors, each read with its own scale).
    monitors
        .iter()
        .zip(logical)
        .enumerate()
        .min_by(|(_, (ma, la)), (_, (mb, lb))| {
            let (a, b) = (rank(icon, ma, la), rank(icon, mb, lb));
            a.0.cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
                .then(a.3.total_cmp(&b.3))
        })
        .map(|(i, _)| i)
}

/// The index in `monitors` of the monitor [`place`] targets for the icon's physical rect
/// `icon` (task 043.03): an icon rect in a menu-bar band ([`in_menu_bar`]) → the monitor that
/// explains it best (the order [`place`] lists, the first on a tie); no icon rect, or one
/// outside every band → the first monitor (index 0); no monitors → `None`.
#[must_use]
pub fn target_monitor(icon: Option<Rect>, monitors: &[Monitor]) -> Option<usize> {
    match icon.filter(|i| in_menu_bar(*i, monitors)) {
        Some(icon) => {
            let logical: Vec<Rect> = monitors.iter().map(|m| m.rect.scaled(m.scale)).collect();
            best_ranked(icon, monitors, &logical)
        }
        None => (!monitors.is_empty()).then_some(0),
    }
}

/// Where a window of `w` × `h` points opens (task 043.03), top-left in logical points: centred
/// by [`centre`] on the monitor [`target_monitor`] picks for `icon`. `visible` (the primary
/// screen's visible area, points) is used only when that monitor's logical origin is `(0, 0)`
/// (the primary screen in winit's frame); any other monitor's area is its logical rect less a
/// [`MENU_BAR_H`] bar. `None` without monitors (macOS then picks the spot).
#[must_use]
pub fn window_at(
    w: f64,
    h: f64,
    icon: Option<Rect>,
    monitors: &[Monitor],
    visible: Option<Rect>,
) -> Option<(f64, f64)> {
    let m = monitors.get(target_monitor(icon, monitors)?)?;
    let scale = if m.scale.is_finite() && m.scale > 0.0 {
        m.scale
    } else {
        1.0
    };
    let origin = m.rect.scaled(scale);
    let on_primary = origin.x == 0.0 && origin.y == 0.0;
    Some(centre(w, h, m, visible.filter(|_| on_primary)))
}

/// Where a popover `width` × `height` points goes under the tray icon `icon` (physical pixels) on
/// `monitors`:
/// 0. an icon rect outside every monitor's menu-bar band ([`in_menu_bar`]) counts as no icon rect
///    (task 043.02 D7: macOS's placeholder rect of an item it doesn't show);
/// 1. each monitor's logical rect is its physical rect over its own scale;
/// 2. the icon's logical rect is its physical rect over the scale of the monitor that explains
///    it best, each read with its own scale, in this order: holds the converted centre, gives a
///    menu bar's height ([`BAR_H`]), has its top edge nearest the converted top, is nearest the
///    converted centre; the first in `monitors` on a tie; no monitor → no clamp;
/// 3. no icon rect (or one outside every band) → the first monitor's top-right corner, `MARGIN` in and `MENU_BAR_H` down;
/// 4. centred under the icon, `ICON_GAP` below it, then clamped to the target monitor with
///    `MARGIN` (to its left margin when wider than it), the height at most the monitor's less
///    two margins.
#[must_use]
pub fn place(icon: Option<Rect>, width: f64, height: f64, monitors: &[Monitor]) -> Placement {
    let icon = icon.filter(|i| in_menu_bar(*i, monitors));
    let logical: Vec<Rect> = monitors.iter().map(|m| m.rect.scaled(m.scale)).collect();
    let (anchor_x, anchor_y, target) = match icon {
        Some(icon) => {
            let chosen = best_ranked(icon, monitors, &logical).map(|i| (&monitors[i], &logical[i]));
            let scale = chosen.map_or(1.0, |(m, _)| m.scale);
            let shown = icon.scaled(scale);
            (
                shown.x + shown.w / 2.0,
                shown.y + shown.h + ICON_GAP,
                chosen.map(|(_, area)| *area),
            )
        }
        None => match logical.first() {
            Some(area) => (
                area.x + area.w - MARGIN - width / 2.0,
                area.y + MENU_BAR_H,
                Some(*area),
            ),
            None => (width / 2.0 + MARGIN, MENU_BAR_H, None),
        },
    };
    let x = anchor_x - width / 2.0;
    let Some(area) = target else {
        return Placement {
            x,
            y: anchor_y,
            h: height,
        };
    };
    let h = height.min(area.h - 2.0 * MARGIN).max(0.0);
    let left = area.x + MARGIN;
    let right = area.x + area.w - width - MARGIN;
    let x = if right < left {
        left
    } else {
        x.clamp(left, right)
    };
    let bottom = area.y + area.h - h - MARGIN;
    let y = anchor_y.clamp(area.y, bottom.max(area.y));
    Placement { x, y, h }
}

/// The top-left, in logical points, that centres a `w` × `h` points window on `monitor`'s
/// visible area (task 043.02 D8): `visible` (the menu-bar screen's visible area, points,
/// top-left origin) when given, else `monitor`'s logical rect (its rect over its scale; a scale
/// that isn't finite and above 0 is read as 1) less a [`MENU_BAR_H`] bar. The result is clamped
/// to the area; when the window is larger than the area, its top-left is the area's top-left
/// (task 043.02 Known limit K7).
#[must_use]
pub fn centre(w: f64, h: f64, monitor: &Monitor, visible: Option<Rect>) -> (f64, f64) {
    let area = visible.unwrap_or_else(|| {
        let scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
            monitor.scale
        } else {
            1.0
        };
        let m = monitor.rect.scaled(scale);
        Rect {
            x: m.x,
            y: m.y + MENU_BAR_H,
            w: m.w,
            h: m.h - MENU_BAR_H,
        }
    });
    // `min` then `max` (not `clamp`, which panics on NaN or an empty range): the lower bound
    // wins when the window is larger than the area.
    let x = (area.x + (area.w - w) / 2.0)
        .min(area.x + area.w - w)
        .max(area.x);
    let y = (area.y + (area.h - h) / 2.0)
        .min(area.y + area.h - h)
        .max(area.y);
    (x, y)
}

/// Keeps a placement `width` points wide inside the primary screen's visible area (task
/// 043.01). `primary` is the primary (menu-bar) screen's logical rect, `visible` its visible area
/// (the screen less the menu bar and the Dock, points, top-left origin). When `primary`'s origin
/// is `(0, 0)` and the popover's left edge lies on it: the top moves down to at least
/// `visible`'s top + `ICON_GAP`; the left edge is clamped to `visible` with `MARGIN` on both
/// sides (to its left margin when wider than it); the height is cut so the bottom stays `MARGIN`
/// inside `visible`. Every other placement is returned unchanged.
#[must_use]
pub fn inside_visible_area(p: Placement, width: f64, primary: Rect, visible: Rect) -> Placement {
    let on_primary =
        primary.x == 0.0 && primary.y == 0.0 && (primary.x..primary.x + primary.w).contains(&p.x);
    if !on_primary {
        return p;
    }
    let left = visible.x + MARGIN;
    let right = visible.x + visible.w - width - MARGIN;
    let x = if right < left {
        left
    } else {
        p.x.clamp(left, right)
    };
    let y = p.y.max(visible.y + ICON_GAP);
    let h = p.h.min(visible.y + visible.h - MARGIN - y).max(0.0);
    Placement { x, y, h }
}
