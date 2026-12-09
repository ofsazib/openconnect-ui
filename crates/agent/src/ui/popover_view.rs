//! The menu-bar popover's egui view (task 043, ADR 0017; task 045: the redesign canvas; task
//! 045.01: the polish): it draws an `ocui_core::popover::PopoverModel` and returns what the user
//! did. egui only, no OS call; `ui::tray` owns the window and the open/close state.
//!
//! Layout, top to bottom: the card, tinted by the Connection state (`theme::card_tint`): a
//! status dot, the title and the uptime. The card shows the title, then the subtitle
//! (`Card::subtitle`; hidden with its gap when `None`) or the Connected fields; then
//! the card switch, drawn as a full-width button whose visible text is the model's `switch_text`
//! (`Connect`, `Disconnect`, or `Cancel` while reconnecting; task 045.02), and whose AccessKit
//! node is a `Switch` labelled with the title (`Connected`, `Disconnected`, …), `toggled` the
//! switch's state, with the visible text as its description (task 045 Q4 ruling). Task 045.02:
//! while connected with a counter reading, the line `↑ <sent>  ↓ <received>` (AccessKit label
//! `Sent <x>, received <y>`) follows the IP field; a Failed card's subtitle wraps to its
//! `subtitle_rows` (at most 3) with `…`, and its action button takes the switch's place, look,
//! first-frame focus and Tab slot; a subtitle with a `subtitle_label` has that AccessKit label. Then the action rows (the `Turn Off Kill Switch` item is
//! drawn as the Kill switch row: `Kill switch`, [`KILL_SWITCH_HINT`] and the item as a button
//! with its own label) and the notes; the `PROFILES` caption and the Profile rows in a list
//! that scrolls past 8 rows. Each Profile row shows its status dot, its name, a `Default` pill
//! on the Default Profile and a second line `host · user` in the monospace face, elided with
//! `…`; the row's AccessKit label is the menu label (unchanged) and its description is
//! `host · user`, plus `, default` on the Default Profile. The active row shows its name with
//! no verb and the text `Disconnect` at its right edge, painted inside the one row button
//! (task 045.04). The connected row shows the title as a badge only when it has no trailing
//! text and no toggle shortcut. While the list's rows are taller than the list and it is not
//! scrolled to its end, a [`LIST_FADE_H`]-point fade covers its bottom edge; its scroll bar is
//! egui's floating one, shown while the pointer is over the list (task 045.04). The footer is `Settings…` (`⌘,`
//! hint), `View logs` and `Quit` (power symbol and the text `Quit`, tooltip `Quit ⌘Q`), all
//! `big_button_h` tall. Every text with `★` or `⌘` (the row texts, the shortcuts, the Quit
//! tooltip) is laid out by `text_galley`, which takes those two glyphs from the icon family.
//! Each row is one focusable button whose AccessKit label is the menu item's label. The first
//! frame with nothing focused focuses the card switch when it is enabled, else the first
//! enabled row; egui moves the focus with the arrow keys and Tab and clicks with Space and
//! Enter. The focus look (focus fill and one outside ring) is drawn only after Tab or an arrow
//! key was pressed since the popover opened; the first-frame focus draws neither. Keys read
//! here, by `popover::key_command`: Esc, ⌘, and ⌘Q.

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, FontFamily, FontId, Galley, Key, Modifiers, Response, Role, Sense, Stroke, TextFormat,
    Ui, WidgetInfo,
};
use ocui_core::popover::{
    CARD_H, FIELDS_H, FOOTER_H, GAP, KILL_SWITCH, KILL_SWITCH_HINT, KeyCommand, LABEL_H, NOTE_H,
    PAD, PopKey, PopoverModel, ProfileRow, REASON_MAX_ROWS, REASON_ROW_H, ROW_H, Row, SUBTITLE_H,
    TRAFFIC_H, key_command,
};
use ocui_core::theme::{METRICS, Palette, TYPE, card_tint};
use ocui_core::ui_model::{CardAction, CardField, Dot, IconKind, MenuId};

use super::theme::{self, ICON_FAMILY, Icon, TextSize, color, current};

/// The popover window's title (the screen reader reads it; the window has no title bar).
pub const TITLE: &str = "OpenConnect UI";

/// The caption above the Profile rows (task 045).
pub const PROFILES_CAPTION: &str = "PROFILES";

/// The Default Profile's pill text (task 045.01).
pub const DEFAULT_PILL: &str = "Default";

/// The words added to the Default Profile row's AccessKit description (task 045.01).
pub const DEFAULT_WORD: &str = "default";

/// How far a row's fill (and so its focus ring) sits inside its allocation, in points (task
/// 045.01): the ring, drawn outside the fill, stays inside the row.
pub const ROW_INSET: f32 = theme::FOCUS_RING_W;

/// The context's temp-data key of the keyboard-focus flag (task 045.01).
const KEY_FOCUS: &str = "ocui-popover-key-focus";

/// What the user did in one frame (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverAction {
    /// A row was chosen: the popover closes, then its click is sent.
    Choose(MenuId),
    /// The switch was flipped: its target's click is sent; the popover stays open.
    Toggle(MenuId),
    /// Esc: the popover closes.
    Close,
}

/// The colour of a status dot.
#[must_use]
pub fn dot_color(p: &Palette, dot: Dot) -> Color32 {
    match dot {
        Dot::Off => color(p.dot_off),
        Dot::Busy => color(p.warn),
        Dot::Up => color(p.ok),
    }
}

/// The colour of the card's state dot (closed table over the icon kind).
#[must_use]
pub fn state_dot_color(p: &Palette, icon: IconKind) -> Color32 {
    match icon {
        IconKind::Connected => color(p.ok),
        IconKind::Connecting | IconKind::Reconnecting => color(p.warn),
        IconKind::Error => color(p.error),
        IconKind::Disconnected => color(p.dot_off),
    }
}

/// The card title's colour: the error colour in error, else the text colour.
fn title_color(p: &Palette, icon: IconKind) -> Color32 {
    match icon {
        IconKind::Error => color(p.error),
        IconKind::Disconnected
        | IconKind::Connecting
        | IconKind::Connected
        | IconKind::Reconnecting => color(p.text),
    }
}

/// The keys this view acts on in this frame (module docs).
fn keys(ui: &Ui) -> Option<KeyCommand> {
    ui.input_mut(|i| {
        let escape = i.key_pressed(Key::Escape);
        let comma = i.consume_key(Modifiers::COMMAND, Key::Comma);
        let quit = i.consume_key(Modifiers::COMMAND, Key::Q);
        [
            (escape, PopKey::Escape, false),
            (comma, PopKey::Comma, true),
            (quit, PopKey::Q, true),
        ]
        .into_iter()
        .find(|(hit, _, _)| *hit)
        .and_then(|(_, key, cmd)| key_command(key, cmd))
    })
}

/// Whether `key` moves the keyboard focus (closed list, task 045.01): Tab and the four arrows;
/// every other key `false`.
const fn moves_focus(key: Key) -> bool {
    matches!(
        key,
        Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
    )
}

/// The keyboard-focus flag (task 045.01): `true` once a pressed [`moves_focus`] key arrived
/// since this context was made. It lives in the context's temp data; `ui::tray` makes a new
/// window, and so a new context, on each popover open, so each open starts at `false`.
fn key_focus(ui: &Ui) -> bool {
    let pressed = ui.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { key, pressed: true, .. } if moves_focus(*key)))
    });
    ui.data_mut(|d| {
        let flag = d.get_temp_mut_or_default::<bool>(egui::Id::unique(KEY_FOCUS));
        *flag |= pressed;
        *flag
    })
}

/// `text` laid out in `font`, with `★` and `⌘` (closed list) taken from the icon family:
/// egui's text fonts have neither glyph (task 042 keeps the icon family out of the text
/// fallback chains). With `max_width`, one row elided with `…` at that width (task 045.01).
fn text_galley(
    ui: &Ui,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: Option<f32>,
) -> Arc<Galley> {
    text_galley_rows(ui.ctx(), text, font, color, max_width, 1)
}

/// [`text_galley`] wrapped to at most `max_rows` rows at `max_width`, the last elided with `…`
/// (task 045.02: a Failed card's reason).
fn text_galley_rows(
    ctx: &egui::Context,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: Option<f32>,
    max_rows: usize,
) -> Arc<Galley> {
    let icons = FontId::new(font.size, FontFamily::Name(ICON_FAMILY.into()));
    let special = [Icon::Star.glyph(), Icon::Command.glyph()];
    let mut job = LayoutJob::default();
    let fmt = |font_id: FontId| TextFormat {
        font_id,
        color,
        ..TextFormat::default()
    };
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if special.contains(&c) {
            job.append(&text[start..i], 0.0, fmt(font.clone()));
            job.append(&text[i..i + c.len_utf8()], 0.0, fmt(icons.clone()));
            start = i + c.len_utf8();
        }
    }
    job.append(&text[start..], 0.0, fmt(font.clone()));
    if let Some(w) = max_width {
        job.wrap = TextWrapping {
            max_width: w.max(0.0),
            max_rows: max_rows.max(1),
            break_anywhere: max_rows <= 1,
            overflow_character: Some('…'),
        };
    }
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// The body font.
fn body(ui: &Ui) -> FontId {
    egui::TextStyle::Body.resolve(ui.style())
}

/// Paints the look of a row-like control allocated at `rect` (task 045.01): the fill on
/// `rect` less [`ROW_INSET`] while marked, hovered or keyboard-focused, and the focus ring
/// around it while keyboard-focused (`key_focus`).
fn paint_row_look(ui: &Ui, response: &Response, rect: egui::Rect, marked: bool, key_focus: bool) {
    let p = current(ui);
    let r = f32::from(METRICS.corner_radius);
    let shown = rect.shrink(ROW_INSET);
    let focus = key_focus && response.has_focus();
    if marked || response.hovered() || focus {
        ui.painter().rect_filled(shown, r, color(p.row_selected_bg));
    }
    if focus {
        theme::focus_ring(ui.painter(), shown, r, p);
    }
}

/// One action row: a full-width button of height `ROW_H` with its label; disabled rows can't
/// be focused or clicked.
fn row_ui(ui: &mut Ui, row: &Row, key_focus: bool) -> Response {
    ui.add_enabled_ui(row.enabled, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
        let enabled = ui.is_enabled();
        let label = row.label.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label.clone()));
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            paint_row_look(ui, &response, rect, false, key_focus);
            let text_color = if enabled {
                color(p.text)
            } else {
                color(p.secondary_text)
            };
            let label = text_galley(ui, &row.label, &body(ui), text_color, None);
            let y = rect.center().y - label.size().y / 2.0;
            let clip =
                egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - 12.0, rect.max.y));
            ui.painter()
                .with_clip_rect(clip.intersect(ui.clip_rect()))
                .galley(egui::pos2(rect.left() + 12.0, y), label, text_color);
        }
        response
    })
    .inner
}

/// The AccessKit description of a Profile row (task 045.01): its second line and `default` on
/// the Default Profile, the present parts joined by `, `; `None` with neither.
fn row_description(pr: &ProfileRow) -> Option<String> {
    let parts: Vec<&str> = pr
        .line
        .as_deref()
        .into_iter()
        .chain(pr.default.then_some(DEFAULT_WORD))
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// One Profile row (task 045.01): a full-width button of height `ROW_H`: the dot, the visible
/// label `pr.shown`, the `Default` pill, the trailing text `pr.trailing` at the right edge in
/// the error colour (a `TEXT_PAIRS` pair on the marked row's fill; task 045.04), the right text (the shortcut, else the badge) in its
/// colour left of it, and the second line under the label; the AccessKit label is
/// `pr.row.label`.
fn profile_row_ui(
    ui: &mut Ui,
    pr: &ProfileRow,
    dot: Color32,
    right: Option<(&str, Color32)>,
    marked: bool,
    key_focus: bool,
) -> Response {
    let row = &pr.row;
    ui.add_enabled_ui(row.enabled, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
        let enabled = ui.is_enabled();
        let label = row.label.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label.clone()));
        if let Some(d) = row_description(pr) {
            ui.ctx()
                .accesskit_node_builder(response.id, |b| b.set_description(d));
        }
        // A focused row outside the list's visible part scrolls into it (arrow keys, Tab).
        if response.has_focus() && !ui.clip_rect().contains_rect(rect) {
            response.scroll_to_me(None);
        }
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            paint_row_look(ui, &response, rect, marked, key_focus);
            ui.painter().circle_filled(
                egui::pos2(rect.left() + 12.0 + 4.5, rect.center().y),
                4.5,
                dot,
            );
            let text_x = rect.left() + 12.0 + 21.0;
            let (text_color, second) = if enabled {
                (color(p.text), color(p.secondary_text))
            } else {
                (color(p.secondary_text), color(p.secondary_text))
            };
            let mut right_w = 0.0;
            // Task 045.04: the trailing text (`Disconnect` on the active row) at the right
            // edge, painted only: the row stays one button, one focus stop.
            if let Some(s) = pr.trailing {
                let ink = if enabled {
                    color(p.error)
                } else {
                    color(p.secondary_text)
                };
                let g = text_galley(ui, s, &body(ui), ink, None);
                let at = egui::pos2(
                    rect.right() - 12.0 - g.size().x,
                    rect.center().y - g.size().y / 2.0,
                );
                right_w = g.size().x + 12.0;
                ui.painter().galley(at, g, ink);
            }
            if let Some((s, c)) = right {
                let font = egui::TextStyle::Small.resolve(ui.style());
                let hint = text_galley(ui, s, &font, c, None);
                let at = egui::pos2(
                    rect.right() - 12.0 - right_w - hint.size().x,
                    rect.center().y - hint.size().y / 2.0,
                );
                right_w += hint.size().x + 12.0;
                ui.painter().galley(at, hint, c);
            }
            let right_edge = rect.right() - 12.0 - right_w;
            let name = text_galley(ui, &pr.shown, &body(ui), text_color, None);
            let pill = pr.default.then(|| {
                let font = FontId::new(TYPE.caption, FontFamily::Name(theme::STRONG_FAMILY.into()));
                text_galley(ui, DEFAULT_PILL, &font, second, None)
            });
            let pill_w = pill.as_ref().map_or(0.0, |g| g.size().x + 12.0);
            let line = pr.line.as_deref().map(|l| {
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                text_galley(ui, l, &font, second, Some(right_edge - text_x))
            });
            let total_h = name.size().y + line.as_ref().map_or(0.0, |g| 2.0 + g.size().y);
            let y0 = rect.center().y - total_h / 2.0;
            let gap = if pill.is_some() { 6.0 } else { 0.0 };
            let name_max = (right_edge - text_x - pill_w - gap).max(0.0);
            let name_w = name.size().x.min(name_max);
            let name_h = name.size().y;
            let clip = egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.top()),
                egui::pos2(text_x + name_max, rect.bottom()),
            );
            ui.painter()
                .with_clip_rect(clip.intersect(ui.clip_rect()))
                .galley(egui::pos2(text_x, y0), name, text_color);
            if let Some(g) = pill {
                let size = egui::vec2(pill_w, g.size().y + 4.0);
                let at = egui::pos2(text_x + name_w + gap, y0 + (name_h - size.y) / 2.0);
                let pill_rect = egui::Rect::from_min_size(at, size);
                ui.painter().rect_filled(pill_rect, 6.0, color(p.button_bg));
                ui.painter()
                    .galley(pill_rect.min + egui::vec2(6.0, 2.0), g, second);
            }
            if let Some(g) = line {
                ui.painter()
                    .galley(egui::pos2(text_x, y0 + name_h + 2.0), g, second);
            }
        }
        response
    })
    .inner
}

/// The width of a [`pill_button`] showing `label` (and the power symbol with `power`): the
/// label, 14 points on each side and the symbol's 22 points.
fn pill_width(ui: &Ui, label: &str, power: bool) -> f32 {
    let w = text_galley(ui, label, &body(ui), Color32::WHITE, None)
        .size()
        .x
        + 28.0;
    if power { w + 22.0 } else { w }
}

/// A button `width` × `height` points (task 045.01; the footer and the Kill switch row): the
/// button fill and border, the power symbol and `label` centred, `hint` in the secondary text
/// colour right-aligned at the 12-point inner padding (the label moves left to stay 8 points
/// clear of it), and the one focus ring while keyboard-focused. Its AccessKit node is a
/// `Button` labelled `label`.
#[allow(
    clippy::too_many_arguments,
    reason = "one drawing helper; each argument is a separate look choice"
)]
fn pill_button(
    ui: &mut Ui,
    label: &str,
    enabled: bool,
    size: egui::Vec2,
    power: bool,
    hint: Option<&str>,
    key_focus: bool,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let on = ui.is_enabled();
        let name = label.to_owned();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, on, name.clone()));
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            let r = f32::from(METRICS.corner_radius);
            let focus = key_focus && response.has_focus();
            let fill = if response.hovered() || focus {
                p.nav_selected_bg
            } else {
                p.button_bg
            };
            ui.painter().rect(
                rect,
                r,
                color(fill),
                Stroke::new(1.0, color(p.field_border)),
                egui::StrokeKind::Inside,
            );
            if focus {
                theme::focus_ring(ui.painter(), rect, r, p);
            }
            let text_color = if on {
                color(p.text)
            } else {
                color(p.secondary_text)
            };
            let text = text_galley(ui, label, &body(ui), text_color, None);
            let lead = if power { 22.0 } else { 0.0 };
            let content = lead + text.size().x;
            let mut left = rect.center().x - content / 2.0;
            if let Some(s) = hint {
                let font = egui::TextStyle::Small.resolve(ui.style());
                let h = text_galley(ui, s, &font, color(p.secondary_text), None);
                let at = egui::pos2(
                    rect.right() - 12.0 - h.size().x,
                    rect.center().y - h.size().y / 2.0,
                );
                left = left.min(at.x - 8.0 - content);
                ui.painter().galley(at, h, color(p.secondary_text));
            }
            let x = left.max(rect.left() + 8.0);
            if power {
                theme::paint_power(
                    ui.painter(),
                    egui::pos2(x + 8.0, rect.center().y),
                    Stroke::new(2.0, text_color),
                );
            }
            let y = rect.center().y - text.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(x + lead, y), text, text_color);
        }
        response
    })
    .inner
}

/// The Kill switch row (task 045): `Kill switch` and its hint on the left, `row` (today's
/// `Turn Off Kill Switch` item) as a button with its own label on the right.
fn kill_switch_row(ui: &mut Ui, row: &Row, key_focus: bool) -> Response {
    let p = current(ui);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_height(ROW_H);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new(KILL_SWITCH).color(color(p.text)));
                ui.label(
                    egui::RichText::new(KILL_SWITCH_HINT)
                        .small()
                        .color(color(p.secondary_text)),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(ROW_INSET);
                let w = pill_width(ui, &row.label, false);
                pill_button(
                    ui,
                    &row.label,
                    row.enabled,
                    egui::vec2(w, 36.0),
                    false,
                    None,
                    key_focus,
                )
            })
            .inner
        },
    )
    .inner
}

/// Draws `m` with the Profile list `list_h` points tall (`PopoverModel::list_height` of the
/// window's height) and returns what the user did, in order.
pub fn draw(ui: &mut Ui, m: &PopoverModel, list_h: f32) -> Vec<PopoverAction> {
    let mut out = Vec::new();
    if let Some(cmd) = keys(ui) {
        out.push(match cmd {
            KeyCommand::Close => PopoverAction::Close,
            KeyCommand::Choose(id) => PopoverAction::Choose(id),
        });
    }
    let kf = key_focus(ui);
    let mut want_focus = ui.memory(|mem| mem.focused().is_none());
    let mut focus_first = |r: &Response| {
        if want_focus && r.enabled() {
            r.request_focus();
            want_focus = false;
        }
    };
    let p = current(ui);
    egui::Frame::new()
        .fill(color(p.popover_bg))
        .inner_margin(PAD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let r = card(ui, m, kf);
            focus_first(&r);
            if r.clicked() {
                out.extend(card_click(m));
            }
            ui.add_space(GAP);
            for row in &m.actions {
                let r = if row.id == MenuId::KillSwitchOff {
                    kill_switch_row(ui, row, kf)
                } else {
                    row_ui(ui, row, kf)
                };
                focus_first(&r);
                if r.clicked() {
                    out.push(PopoverAction::Choose(row.id));
                }
            }
            for note in &m.notes {
                ui.allocate_ui(egui::vec2(ui.available_width(), NOTE_H), |ui| {
                    ui.set_min_height(NOTE_H);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(note).color(color(current(ui).secondary_text)),
                        )
                        .truncate(),
                    );
                });
            }
            if !m.profiles.is_empty() {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), LABEL_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_height(LABEL_H);
                        ui.add_space(4.0);
                        theme::section_label(ui, PROFILES_CAPTION);
                    },
                );
                // Task 045.04: egui's floating scroll bar, shown while the pointer is over the
                // list (pinned here, not left to the default style).
                ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
                let list = egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .animated(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for pr in &m.profiles {
                            let p = current(ui);
                            let marked = pr.dot != Dot::Off;
                            // A row with a trailing text shows no badge (task 045.04).
                            let badge = match (&pr.row.shortcut, pr.dot, pr.trailing) {
                                (Some(s), _, _) => Some((s.as_str(), color(p.secondary_text))),
                                (None, Dot::Up, None) => Some((m.title, dot_color(p, pr.dot))),
                                (None, Dot::Up, Some(_)) | (None, Dot::Busy | Dot::Off, _) => None,
                            };
                            let r = profile_row_ui(ui, pr, dot_color(p, pr.dot), badge, marked, kf);
                            focus_first(&r);
                            if r.clicked() {
                                out.push(PopoverAction::Choose(pr.row.id));
                            }
                        }
                    });
                if list_fades(
                    list.content_size.y,
                    list.inner_rect.height(),
                    list.state.clamped_offset().y,
                ) {
                    paint_list_fade(ui, list.inner_rect, color(p.popover_bg));
                }
            }
            ui.add_space(GAP);
            footer(ui, m, &mut out, &mut focus_first, kf);
        });
    out
}

/// What a click on the card's control sends (task 045.02): the Failed card's action (`Choose`
/// when it opens a window, else `Toggle`; nothing without a target), else the switch's
/// `Toggle` of its target.
fn card_click(m: &PopoverModel) -> Option<PopoverAction> {
    match &m.action {
        Some(a) => a.target.map(|target| {
            if a.closes {
                PopoverAction::Choose(target)
            } else {
                PopoverAction::Toggle(target)
            }
        }),
        None => m.switch.target.map(PopoverAction::Toggle),
    }
}

/// The height of the fade over the Profile list's bottom edge, in points (task 045.04).
pub const LIST_FADE_H: f32 = 16.0;

/// Whether the Profile list paints its bottom fade (task 045.04): its content (`content_h`) is
/// taller than its viewport (`view_h`) and the viewport, scrolled down by `offset`, ends above
/// the content's end; half a point of slack on each comparison.
fn list_fades(content_h: f32, view_h: f32, offset: f32) -> bool {
    content_h > view_h + 0.5 && offset + view_h < content_h - 0.5
}

/// Paints the Profile list's fade (task 045.04): a [`LIST_FADE_H`]-tall gradient mesh over the
/// bottom edge of `list`, from transparent at its top to `bg` (the popover's background) at
/// the list's bottom.
fn paint_list_fade(ui: &Ui, list: egui::Rect, bg: Color32) {
    let rect = egui::Rect::from_min_max(
        egui::pos2(list.left(), list.bottom() - LIST_FADE_H),
        list.max,
    );
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), Color32::TRANSPARENT);
    mesh.colored_vertex(rect.right_top(), Color32::TRANSPARENT);
    mesh.colored_vertex(rect.left_bottom(), bg);
    mesh.colored_vertex(rect.right_bottom(), bg);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter().with_clip_rect(list).add(mesh);
}

/// The footer line: a separator, then `Settings…` (the rest of the width), `View logs` and
/// `Quit` (power symbol and text), all `big_button_h` tall; [`FOOTER_H`] tall in all.
fn footer(
    ui: &mut Ui,
    m: &PopoverModel,
    out: &mut Vec<PopoverAction>,
    focus_first: &mut impl FnMut(&Response),
    kf: bool,
) {
    ui.allocate_ui(egui::vec2(ui.available_width(), FOOTER_H), |ui| {
        ui.set_min_height(FOOTER_H);
        theme::row_separator(ui);
        ui.add_space(11.0);
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = |ui: &Ui, r: &Row| pill_width(ui, &r.label, r.id == MenuId::Quit);
            let fixed: f32 = m
                .footer
                .iter()
                .map(|r| match r.id {
                    MenuId::Settings => gap,
                    _ => width(ui, r) + gap,
                })
                .sum::<f32>()
                - gap;
            let grow = (ui.available_width() - fixed).max(80.0);
            for row in &m.footer {
                let h = METRICS.big_button_h;
                let r = match row.id {
                    MenuId::Quit => pill_button(
                        ui,
                        &row.label,
                        row.enabled,
                        egui::vec2(width(ui, row), h),
                        true,
                        None,
                        kf,
                    )
                    .on_hover_ui(|ui| {
                        quit_tip(ui, row);
                    }),
                    MenuId::Settings => pill_button(
                        ui,
                        &row.label,
                        row.enabled,
                        egui::vec2(grow, h),
                        false,
                        row.shortcut.as_deref(),
                        kf,
                    ),
                    _ => pill_button(
                        ui,
                        &row.label,
                        row.enabled,
                        egui::vec2(width(ui, row), h),
                        false,
                        None,
                        kf,
                    ),
                };
                focus_first(&r);
                if r.clicked() {
                    out.push(PopoverAction::Choose(row.id));
                }
            }
        });
    });
}

/// The tooltip of the Quit button: its label and its shortcut (`Quit ⌘Q`), laid out by
/// [`text_galley`] so `⌘` comes from the icon family (no text font has U+2318).
fn quit_tip(ui: &mut Ui, row: &Row) {
    let tip = match &row.shortcut {
        Some(s) => format!("{} {s}", row.label),
        None => row.label.clone(),
    };
    let g = text_galley(ui, &tip, &body(ui), color(current(ui).text), None);
    ui.label(g);
}

/// The card switch (task 045 Q4 ruling, module docs): a full-width button; its response. Its
/// one focus ring shows only while keyboard-focused (task 045.01).
fn card_switch(ui: &mut Ui, m: &PopoverModel, key_focus: bool) -> Response {
    let enabled = m.switch.enabled;
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), METRICS.big_button_h),
            Sense::click(),
        );
        let on = m.switch.on;
        let visible = m.switch_text;
        let title = m.title.to_owned();
        let live = ui.is_enabled();
        response.widget_info(|| WidgetInfo::selected(Role::Switch, live, on, title.clone()));
        ui.ctx()
            .accesskit_node_builder(response.id, |b| b.set_description(visible));
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            let (fill, ink) = match (live, on) {
                (false, _) => (p.button_bg, p.secondary_text),
                (true, true) => (p.danger_bg, p.danger_text),
                (true, false) => (p.accent, p.accent_text),
            };
            let r = f32::from(METRICS.corner_radius);
            ui.painter().rect_filled(rect, r, color(fill));
            if key_focus && response.has_focus() {
                theme::focus_ring(ui.painter(), rect, r, p);
            }
            let font = FontId::new(body(ui).size, FontFamily::Name(theme::STRONG_FAMILY.into()));
            let g = text_galley(ui, visible, &font, color(ink), None);
            let at = rect.center() - g.size() / 2.0;
            ui.painter().galley(at, g, color(ink));
        }
        response
    })
    .inner
}

/// The card (module docs); returns the card switch's response.
fn card(ui: &mut Ui, m: &PopoverModel, key_focus: bool) -> Response {
    let p = current(ui);
    let (fill, border) =
        card_tint(p, m.icon).map_or((p.group_bg, p.separator), |t| (t.bg, t.border));
    theme::card(ui, fill, border, egui::Margin::same(16), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let extra = match (m.fields.is_empty(), &m.subtitle) {
            (false, _) => FIELDS_H,
            (true, Some(_)) => f32::from(m.subtitle_rows.max(1) - 1) * REASON_ROW_H,
            (true, None) => -SUBTITLE_H,
        } + if m.traffic.is_some() { TRAFFIC_H } else { 0.0 };
        ui.set_min_height(CARD_H - 34.0 + extra);
        let secondary = color(p.secondary_text);
        let uptime = m
            .fields
            .iter()
            .find(|(f, _)| *f == CardField::Uptime)
            .map(|(_, v)| v.clone());
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_height(22.0);
                theme::status_dot(ui, state_dot_color(p, m.icon), METRICS.dot);
                ui.add_space(2.0);
                ui.label(theme::sized(m.title, TextSize::Subtitle).color(title_color(p, m.icon)));
                if let Some(u) = uptime {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(theme::mono(u).color(secondary));
                    });
                }
            },
        );
        if m.fields.is_empty() {
            if let Some(sub) = &m.subtitle {
                ui.add_space(SUBTITLE_H - 20.0);
                // Through `text_galley` (task 045.01 r2 F1): a Profile name in it may hold `★`
                // or `⌘`; `subtitle_rows` rows (task 045.02), elided with `…` at the card's
                // width.
                // A Failed card's reason wraps to at most `REASON_MAX_ROWS` rows (task 045.02);
                // the rows drawn are kept for `fit_subtitle_rows`.
                let failed = m.action.is_some();
                let max_rows = if failed {
                    usize::from(REASON_MAX_ROWS)
                } else {
                    1
                };
                let font = egui::TextStyle::Small.resolve(ui.style());
                let g = text_galley_rows(
                    ui.ctx(),
                    sub,
                    &font,
                    secondary,
                    Some(ui.available_width()),
                    max_rows,
                );
                let rows = u8::try_from(g.rows.len().clamp(1, max_rows)).unwrap_or(REASON_MAX_ROWS);
                if failed {
                    ui.data_mut(|d| d.insert_temp(egui::Id::unique(REASON_ROWS), rows));
                }
                let extra = f32::from(rows - 1) * REASON_ROW_H;
                ui.allocate_ui(egui::vec2(ui.available_width(), 20.0 + extra), |ui| {
                    ui.set_min_height(20.0 + extra);
                    let label = m.subtitle_label.as_deref().unwrap_or(sub);
                    labelled_galley(ui, g, secondary, label);
                });
            }
        } else {
            ui.add_space(10.0);
            for (f, value) in &m.fields {
                match f {
                    CardField::Profile => {
                        ui.allocate_ui(egui::vec2(ui.available_width(), 28.0), |ui| {
                            ui.set_min_height(28.0);
                            ui.add(
                                egui::Label::new(
                                    theme::sized(value, TextSize::Value).color(color(p.text)),
                                )
                                .truncate(),
                            );
                        });
                    }
                    CardField::Ip => {
                        ui.allocate_ui(egui::vec2(ui.available_width(), 18.0), |ui| {
                            ui.set_min_height(18.0);
                            ui.label(theme::mono(value).color(secondary));
                        });
                    }
                    CardField::Uptime => {}
                }
            }
            // Task 045.02: the traffic line under the IP field.
            if let Some((line, label)) = &m.traffic {
                ui.allocate_ui(egui::vec2(ui.available_width(), TRAFFIC_H), |ui| {
                    ui.set_min_height(TRAFFIC_H);
                    let font = egui::TextStyle::Small.resolve(ui.style());
                    let g = text_galley(ui, line, &font, secondary, Some(ui.available_width()));
                    labelled_galley(ui, g, secondary, label);
                });
            }
        }
        ui.add_space(12.0);
        match &m.action {
            Some(a) => card_action(ui, a, key_focus),
            None => card_switch(ui, m, key_focus),
        }
    })
}

/// The context's temp-data key of the rows the last frame drew a Failed card's reason in (task
/// 045.02).
const REASON_ROWS: &str = "ocui-popover-reason-rows";

/// The rows the last frame of `ctx` drew a Failed card's reason in (task 045.02): 1 to
/// [`REASON_MAX_ROWS`]; 1 before any such frame.
#[must_use]
pub fn drawn_reason_rows(ctx: &egui::Context) -> u8 {
    ctx.data(|d| d.get_temp::<u8>(egui::Id::unique(REASON_ROWS)))
        .unwrap_or(1)
        .clamp(1, REASON_MAX_ROWS)
}

/// Sets `m.subtitle_rows` (task 045.02): for a Failed card (an action and a subtitle, no
/// fields) the rows the last frame of `ctx` drew its reason in ([`drawn_reason_rows`]); 1 for
/// every other card. The tray runs it before reading [`PopoverModel::height`], and again after
/// each frame: a change re-places the window.
pub fn fit_subtitle_rows(ctx: &egui::Context, m: &mut PopoverModel) {
    m.subtitle_rows = match (&m.action, &m.subtitle) {
        (Some(_), Some(_)) if m.fields.is_empty() => drawn_reason_rows(ctx),
        _ => 1,
    };
}

/// Paints `g` in `color` and gives it an AccessKit `Label` node labelled `label` (task 045.02:
/// the traffic line's `Sent …, received …`; the countdown's label without its seconds).
fn labelled_galley(ui: &mut Ui, g: Arc<Galley>, color: Color32, label: &str) {
    let (rect, response) = ui.allocate_exact_size(g.size(), Sense::hover());
    let name = label.to_owned();
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name.clone()));
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, g, color);
    }
}

/// The Failed card's action button (task 045.02): the switch's place, size and look (accent
/// fill while enabled), an AccessKit `Button` labelled with its label; its response.
fn card_action(ui: &mut Ui, a: &CardAction, key_focus: bool) -> Response {
    ui.add_enabled_ui(a.enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), METRICS.big_button_h),
            Sense::click(),
        );
        let live = ui.is_enabled();
        let name = a.label.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, live, name.clone()));
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            let (fill, ink) = if live {
                (p.accent, p.accent_text)
            } else {
                (p.button_bg, p.secondary_text)
            };
            let r = f32::from(METRICS.corner_radius);
            ui.painter().rect_filled(rect, r, color(fill));
            if key_focus && response.has_focus() {
                theme::focus_ring(ui.painter(), rect, r, p);
            }
            let font = FontId::new(body(ui).size, FontFamily::Name(theme::STRONG_FAMILY.into()));
            let g = text_galley(ui, &a.label, &font, color(ink), None);
            let at = rect.center() - g.size() / 2.0;
            ui.painter().galley(at, g, color(ink));
        }
        response
    })
    .inner
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use ocui_core::settings_model::text::{CONNECT, DISCONNECT};

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::hotkey::Shortcut;
    use ocui_core::ipc::TunnelState;
    use ocui_core::popover::WIDTH;
    use ocui_core::profile::{Auth, ProfileId, ProfileName, ServerUrl, Username};
    use ocui_core::theme::Appearance;
    use ocui_core::ui_model::{ProfileAddress, ProfileEntry, UiModel};

    use super::*;

    struct State {
        model: PopoverModel,
        window_h: f32,
        sent: Vec<PopoverAction>,
    }

    fn pid(n: usize) -> ProfileId {
        ProfileId::parse(&format!("aaaaaaaa-aaaa-4aaa-8aaa-{n:012}")).unwrap()
    }

    fn ui_model(n: usize) -> (UiModel, Instant) {
        let t = Instant::now();
        let entries = (0..n)
            .map(|i| ProfileEntry {
                id: pid(i),
                name: ProfileName::try_from(format!("P{i:02}").as_str()).unwrap(),
                auth: Auth::Password,
                address: None,
            })
            .collect();
        let mut m = UiModel::new(entries, false, t);
        let _ = m.on_state(TunnelState::Idle {}, t, 0);
        (m, t)
    }

    fn harness(model: PopoverModel, window_h: f32) -> Harness<'static, State> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(WIDTH, window_h))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, s: &mut State| {
                    let list_h = s.model.list_height(s.window_h);
                    let acts = draw(ui, &s.model, list_h);
                    s.sent.extend(acts);
                },
                State {
                    model,
                    window_h,
                    sent: Vec::new(),
                },
            );
        h.run();
        h
    }

    fn of(m: &UiModel, t: Instant) -> PopoverModel {
        PopoverModel::of(&m.view(t))
    }

    fn connected_work() -> PopoverModel {
        let (mut m, t) = ui_model(2);
        m.set_default(Some(pid(0)));
        m.set_hotkey(Some(Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap()));
        let _ = m.on_state(
            TunnelState::Connected {
                profile_id: pid(0),
                ip: "10.0.0.2".parse().unwrap(),
                since: 0,
            },
            t,
            0,
        );
        of(&m, t)
    }

    fn focused_label(h: &Harness<'_, State>) -> String {
        h.root()
            .children_recursive()
            .find(|n| n.accesskit_node().is_focused())
            .and_then(|n| n.accesskit_node().label())
            .unwrap_or_default()
    }

    /// Task 043 T20 (§13 a11y): each row is a button with today's label; the switch is
    /// labelled with the title and toggled as the switch (task 045: role `Switch`); a disabled
    /// row can't be clicked.
    #[test]
    fn rows_keep_labels_and_switch_exposes_state() {
        let m = connected_work();
        let h = harness(m.clone(), m.height());
        for label in ["Disconnect ★ P00", "P01", "Settings…", "View logs", "Quit"] {
            let n = h.get_by_label(label);
            assert_eq!(n.accesskit_node().role(), Role::Button, "{label}");
        }
        let sw = switch_node(&h, "Connected");
        assert_eq!(sw.accesskit_node().role(), Role::Switch);
        assert_eq!(
            sw.accesskit_node().toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        // The footer fits the model's height with the card's three fields.
        assert!(h.get_by_label("Quit").rect().bottom() <= m.height() + 0.5);
        // `P01` is disabled while `P00` is connected.
        assert!(h.get_by_label("P01").accesskit_node().is_disabled());

        let (mut u, t) = ui_model(1);
        u.set_default(Some(pid(0)));
        let idle = of(&u, t);
        let mut h = harness(idle.clone(), idle.height());
        let sw = switch_node(&h, "Disconnected");
        assert_eq!(
            sw.accesskit_node().toggled(),
            Some(egui::accesskit::Toggled::False)
        );
        // The kill switch's row keeps its label.
        let _ = u.on_state(TunnelState::Idle {}, t, 0);
        u.on_kill_switch(ocui_core::killswitch::KillSwitchStatus::Active);
        let ks = of(&u, t);
        h.state_mut().model = ks;
        h.run();
        assert!(h.query_by_label("Turn Off Kill Switch").is_some());

        // A disabled row's click sends nothing.
        let mut h = harness(m.clone(), m.height());
        h.get_by_label("P01").click();
        h.run();
        assert_eq!(h.state().sent, []);
    }

    /// Task 043 T21 (§4c arrow keys): the first frame focuses the switch; the down and up arrows
    /// move between rows; Space on a focused row chooses it.
    #[test]
    fn arrow_keys_move_between_rows() {
        let m = connected_work();
        let mut h = harness(m.clone(), m.height());
        h.run();
        assert_eq!(focused_label(&h), "Connected");
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(focused_label(&h), "Disconnect ★ P00");
        h.key_press(Key::ArrowDown);
        h.run();
        // `P01` is disabled: the next focusable control is in the footer line (task 045: one
        // line, so egui picks the nearest of its three buttons below).
        let below = focused_label(&h);
        assert!(
            ["Settings…", "View logs", "Quit"].contains(&below.as_str()),
            "{below}"
        );
        h.key_press(Key::ArrowUp);
        h.run();
        assert_eq!(focused_label(&h), "Disconnect ★ P00");
        h.key_press(Key::Space);
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Choose(MenuId::Profile(pid(0)))]
        );
    }

    /// Task 043 T22 (AC 3 Esc, AC 6 ⌘, ⌘Q): Esc, ⌘, and ⌘Q give their actions; `,` alone none.
    #[test]
    fn keys_give_actions() {
        let m = connected_work();
        for (mods, key, want) in [
            (Modifiers::NONE, Key::Escape, vec![PopoverAction::Close]),
            (
                Modifiers::COMMAND,
                Key::Comma,
                vec![PopoverAction::Choose(MenuId::Settings)],
            ),
            (
                Modifiers::COMMAND,
                Key::Q,
                vec![PopoverAction::Choose(MenuId::Quit)],
            ),
            (Modifiers::NONE, Key::Comma, vec![]),
        ] {
            let mut h = harness(m.clone(), m.height());
            h.key_press_modifiers(mods, key);
            h.run();
            assert_eq!(h.state().sent, want, "{mods:?} {key:?}");
        }
    }

    /// Task 043 T23 (AC 5): a click on the switch sends its target's toggle; a disabled
    /// switch sends nothing.
    #[test]
    fn switch_flip_gives_toggle_of_target() {
        let m = connected_work();
        let mut h = harness(m.clone(), m.height());
        switch_node(&h, "Connected").click();
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Toggle(MenuId::Profile(pid(0)))]
        );
        let (u, t) = ui_model(1);
        let off = of(&u, t);
        assert!(!off.switch.enabled);
        let mut h = harness(off.clone(), off.height());
        switch_node(&h, "Disconnected").click();
        h.run();
        assert_eq!(h.state().sent, []);
    }

    /// The card switch: the one `Switch` (the title is also drawn as text).
    fn switch_node<'h>(h: &'h Harness<'_, State>, label: &'h str) -> egui_kittest::Node<'h> {
        let mut found = h
            .get_all_by_label(label)
            .filter(|n| n.accesskit_node().role() == Role::Switch);
        let node = found.next().expect("no switch");
        assert!(found.next().is_none(), "two switches");
        node
    }

    fn rect_of(h: &Harness<'_, State>, label: &str) -> egui::Rect {
        h.get_by_label(label).rect()
    }

    /// Task 043 T19 (§8 > 8 Profiles): with 12 Profiles the list is at most 8 rows tall; the
    /// 12th row is below it until the arrow keys reach it; the footer stays in the window.
    #[test]
    fn twelve_profiles_scroll_inside_max_height() {
        let (u, t) = ui_model(12);
        let m = of(&u, t);
        let mut h = harness(m.clone(), m.height());
        let first = rect_of(&h, "P00");
        let eighth = rect_of(&h, "P07");
        let list_top = first.top();
        let list_bottom = list_top + 8.0 * ROW_H;
        assert!(eighth.bottom() <= list_bottom + 1.0, "{eighth:?}");
        let last = h.query_by_label("P11").map(|n| n.rect());
        assert!(
            last.is_none_or(|r| r.top() >= list_bottom - 1.0),
            "P11 visible at first: {last:?}"
        );
        let quit = rect_of(&h, "Quit");
        assert!(
            quit.bottom() <= m.height() + 0.5,
            "{quit:?} in {}",
            m.height()
        );
        // Focus P00, then 11 × ArrowDown reaches P11, which scrolls into the list.
        h.get_by_label("P00").focus();
        h.run();
        for _ in 0..11 {
            h.key_press(Key::ArrowDown);
            h.run();
        }
        h.run();
        assert_eq!(focused_label(&h), "P11");
        let last = rect_of(&h, "P11");
        assert!(
            last.top() >= list_top - 1.0 && last.bottom() <= list_bottom + 1.0,
            "{last:?} not in {list_top}..{list_bottom}"
        );
    }

    /// Task 043 T35: in a window 40 points shorter than the model's height the footer stays
    /// inside it (only the list shrinks).
    #[test]
    fn footer_visible_in_clamped_window() {
        let (u, t) = ui_model(12);
        let m = of(&u, t);
        let short = m.height() - 40.0;
        let h = harness(m, short);
        let quit = rect_of(&h, "Quit");
        assert!(quit.bottom() <= short + 0.5, "{quit:?} in {short}");
    }

    /// The empty state: `Add Profile…` is a button that chooses `Settings`.
    #[test]
    fn add_profile_row_chooses_settings() {
        let t = Instant::now();
        let u = UiModel::new(Vec::new(), false, t);
        let m = of(&u, t);
        let mut h = harness(m.clone(), m.height());
        h.get_by_label("Add Profile…").click();
        h.run();
        assert_eq!(h.state().sent, [PopoverAction::Choose(MenuId::Settings)]);
    }

    /// The frame's text shapes: (text, font family, colour).
    fn texts(h: &Harness<'_, State>) -> Vec<(String, egui::FontFamily, Color32, egui::Rect)> {
        let mut out = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Text(t) = shape {
                    for sec in &t.galley.job.sections {
                        let txt = t.galley.job.text[sec.byte_range.start.0..sec.byte_range.end.0]
                            .to_owned();
                        out.push((
                            txt,
                            sec.format.font_id.family.clone(),
                            t.override_text_color.unwrap_or(sec.format.color),
                            t.galley.rect.translate(t.pos.to_vec2()),
                        ));
                    }
                }
            });
        }
        out
    }

    /// The fills of the frame's rectangles, in paint order.
    fn rect_fills(h: &Harness<'_, State>) -> Vec<Color32> {
        let mut out = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Rect(r) = shape {
                    out.push(r.fill);
                }
            });
        }
        out
    }

    /// The fills of the frame's circles (the status dots).
    fn circle_fills(h: &Harness<'_, State>) -> Vec<(egui::Pos2, Color32)> {
        let mut out = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Circle(c) = shape {
                    out.push((c.center, c.fill));
                }
            });
        }
        out
    }

    /// The palette the harness draws with (egui's default theme, no `apply`).
    fn dark() -> &'static Palette {
        let h = harness(connected_work(), 600.0);
        if h.ctx.global_style().visuals.dark_mode {
            &ocui_core::theme::DARK
        } else {
            &ocui_core::theme::LIGHT
        }
    }

    /// Task 045 AC4: the card (tinted while connected: title, Profile, IP in monospace,
    /// uptime), the `PROFILES` caption, a dot on every Profile row (`ok` for the connected one,
    /// `dot_off` for the others), the Kill switch row while the kill switch is active (and none
    /// without it), and the footer (`Settings…`, `View logs`, `Quit` with no visible text).
    #[test]
    #[allow(
        clippy::many_single_char_names,
        reason = "test code: the palette, model, harness, time and texts"
    )]
    fn card_rows_killswitch_footer() {
        let p = dark();
        let m = connected_work();
        let h = harness(m.clone(), m.height());
        let all = texts(&h);
        let has = |t: &str| all.iter().any(|(x, ..)| x == t);
        for t in [
            "Connected",
            "P00",
            "up 0m",
            PROFILES_CAPTION,
            "Settings…",
            "View logs",
        ] {
            assert!(has(t), "{t}: {all:?}");
        }
        let ip = all.iter().find(|(x, ..)| x == "10.0.0.2").expect("ip");
        assert_eq!(ip.1, egui::FontFamily::Monospace);
        assert!(rect_fills(&h).contains(&color(p.tint_ok.bg)));
        // Dots: P00's row `ok`, P01's row `dot_off`.
        let rows = |label: &str| h.get_by_label(label).rect();
        let dots = circle_fills(&h);
        let dot_in = |r: egui::Rect| dots.iter().find(|(c, _)| r.contains(*c)).map(|(_, f)| *f);
        assert_eq!(dot_in(rows("Disconnect ★ P00")), Some(color(p.ok)));
        // P01 is disabled: its dot is faded, so compare the opaque colour within 2 per channel.
        let off = dot_in(rows("P01")).expect("P01 dot").to_opaque();
        let want = color(p.dot_off);
        for (a, b) in [
            (off.r(), want.r()),
            (off.g(), want.g()),
            (off.b(), want.b()),
        ] {
            assert!(a.abs_diff(b) <= 2, "{off:?} vs {want:?}");
        }
        // Quit: a button whose only text is `Quit` (task 045.01 AC4: icon and label).
        let quit = h.get_by_label("Quit");
        assert_eq!(quit.accesskit_node().role(), Role::Button);
        let q = quit.rect();
        let inside: Vec<_> = all.iter().filter(|(_, _, _, r)| q.intersects(*r)).collect();
        assert!(
            !inside.is_empty() && inside.iter().all(|(x, ..)| x == "Quit"),
            "text in Quit: {inside:?}"
        );
        assert!(!has(KILL_SWITCH));
        // With the kill switch active: the row, its hint and the item's button.
        let (mut u, t) = ui_model(1);
        let _ = u.on_state(TunnelState::Idle {}, t, 0);
        u.on_kill_switch(ocui_core::killswitch::KillSwitchStatus::Active);
        let ks = of(&u, t);
        let h = harness(ks.clone(), ks.height());
        let all = texts(&h);
        for t in [KILL_SWITCH, KILL_SWITCH_HINT, "Turn Off Kill Switch"] {
            assert!(all.iter().any(|(x, ..)| x == t), "{t}");
        }
        assert_eq!(
            h.get_by_label("Turn Off Kill Switch")
                .accesskit_node()
                .role(),
            Role::Button
        );
    }

    /// Task 045 AC4: each moved or restyled control sends the command it sent before.
    #[test]
    fn moved_controls_send_same_commands() {
        let m = connected_work();
        let cases: [(&str, PopoverAction); 4] = [
            ("Settings…", PopoverAction::Choose(MenuId::Settings)),
            ("View logs", PopoverAction::Choose(MenuId::ViewLogs)),
            ("Quit", PopoverAction::Choose(MenuId::Quit)),
            (
                "Disconnect ★ P00",
                PopoverAction::Choose(MenuId::Profile(pid(0))),
            ),
        ];
        for (label, want) in cases {
            let mut h = harness(m.clone(), m.height());
            h.get_by_label(label).click();
            h.run();
            assert_eq!(h.state().sent, [want], "{label}");
        }
        // The card switch: on → its checked Profile item; off → the Default Profile's.
        let mut h = harness(m.clone(), m.height());
        switch_node(&h, "Connected").click();
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Toggle(MenuId::Profile(pid(0)))]
        );
        let (mut u, t) = ui_model(2);
        u.set_default(Some(pid(1)));
        let idle = of(&u, t);
        let mut h = harness(idle.clone(), idle.height());
        switch_node(&h, "Disconnected").click();
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Toggle(MenuId::Profile(pid(1)))]
        );
        // The Kill switch row's button.
        let (mut u, t) = ui_model(1);
        u.on_kill_switch(ocui_core::killswitch::KillSwitchStatus::Active);
        let ks = of(&u, t);
        let mut h = harness(ks.clone(), ks.height());
        h.get_by_label("Turn Off Kill Switch").click();
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Choose(MenuId::KillSwitchOff)]
        );
    }

    /// Task 045 AC6 (Q4 ruling; r2 F2b: `Cancel sign-in` and the Helper action): task 043
    /// T20's labels are all there, each with its role, and
    /// the card switch keeps the state title as its name, its state as `toggled` and the
    /// visible text as its description; no node is labelled a bare `Connect` or `Disconnect`.
    #[test]
    fn labels_from_043_present() {
        use egui::accesskit::Toggled;
        let no_bare = |h: &Harness<'_, State>| {
            for bare in [CONNECT, DISCONNECT] {
                assert!(h.query_by_label(bare).is_none(), "bare {bare}");
            }
        };
        let m = connected_work();
        let h = harness(m.clone(), m.height());
        for label in ["Disconnect ★ P00", "P01", "Settings…", "View logs", "Quit"] {
            assert_eq!(
                h.get_by_label(label).accesskit_node().role(),
                Role::Button,
                "{label}"
            );
        }
        let sw = switch_node(&h, "Connected");
        assert_eq!(sw.accesskit_node().toggled(), Some(Toggled::True));
        assert_eq!(
            sw.accesskit_node().description().as_deref(),
            Some(DISCONNECT)
        );
        assert!(!sw.accesskit_node().is_disabled());
        no_bare(&h);

        // Idle with a Default Profile: `★ P00` row; the switch off, `Connect`.
        let (mut u, t) = ui_model(1);
        u.set_default(Some(pid(0)));
        let idle = of(&u, t);
        let h = harness(idle.clone(), idle.height());
        assert_eq!(
            h.get_by_label("★ P00").accesskit_node().role(),
            Role::Button
        );
        let sw = switch_node(&h, "Disconnected");
        assert_eq!(sw.accesskit_node().toggled(), Some(Toggled::False));
        assert_eq!(sw.accesskit_node().description().as_deref(), Some(CONNECT));
        assert!(!sw.accesskit_node().is_disabled());
        no_bare(&h);

        // Disconnected with no Default Profile: the switch disabled.
        let (u, t) = ui_model(1);
        let off = of(&u, t);
        let h = harness(off.clone(), off.height());
        let sw = switch_node(&h, "Disconnected");
        assert!(sw.accesskit_node().is_disabled());
        no_bare(&h);

        // A sign-in running (task 020): the `Cancel sign-in` row, a Button.
        let (mut u, t) = ui_model(1);
        let fx = u.on_click(MenuId::Profile(pid(0)), t);
        let Some(ocui_core::ui_model::Effect::Connect(_, click)) = fx.first().copied() else {
            panic!("{fx:?}")
        };
        u.on_sign_in_started(click);
        let signing = of(&u, t);
        let h = harness(signing.clone(), signing.height());
        assert_eq!(
            h.get_by_label("Cancel sign-in").accesskit_node().role(),
            Role::Button
        );
        no_bare(&h);
        // The Helper missing (task 029): the `Install Helper…` row, a Button.
        let (mut u, t) = ui_model(1);
        u.on_helper_down();
        u.on_helper_check(ocui_core::helper_setup::HelperHealth::Missing);
        let missing = of(&u, t);
        let h = harness(missing.clone(), missing.height());
        assert_eq!(
            h.get_by_label("Install Helper…").accesskit_node().role(),
            Role::Button
        );
        no_bare(&h);
        // Kill switch active: `Turn Off Kill Switch`.
        let (mut u, t) = ui_model(1);
        u.on_kill_switch(ocui_core::killswitch::KillSwitchStatus::Active);
        let ks = of(&u, t);
        let h = harness(ks.clone(), ks.height());
        assert!(h.query_by_label("Turn Off Kill Switch").is_some());
        // No Profile: `Add Profile…`.
        let t = Instant::now();
        let empty = of(&UiModel::new(Vec::new(), false, t), t);
        let h = harness(empty.clone(), empty.height());
        assert!(h.query_by_label("Add Profile…").is_some());
        no_bare(&h);
    }

    /// Task 045 §8: the card's tint per Connection state (closed table), and the busy dot.
    #[test]
    fn card_tint_per_state() {
        let p = dark();
        let (mut u, t) = ui_model(1);
        let idle = of(&u, t);
        let h = harness(idle.clone(), idle.height());
        let fills = rect_fills(&h);
        assert!(fills.contains(&color(p.group_bg)));
        for tint in [p.tint_ok.bg, p.tint_busy.bg, p.tint_error.bg] {
            assert!(!fills.contains(&color(tint)), "{tint:?}");
        }
        let _ = u.on_state(TunnelState::Connecting { profile_id: pid(0) }, t, 0);
        let busy = of(&u, t);
        assert_eq!(busy.icon, IconKind::Connecting);
        let h = harness(busy.clone(), busy.height());
        assert!(rect_fills(&h).contains(&color(p.tint_busy.bg)));
        let dots = circle_fills(&h);
        assert!(dots.iter().any(|(_, c)| *c == color(p.warn)));
        // Error, the card's own colour.
        assert_eq!(
            ocui_core::theme::card_tint(p, IconKind::Error).map(|t| t.bg),
            Some(p.tint_error.bg)
        );
        assert_eq!(state_dot_color(p, IconKind::Error), color(p.error));
        assert_eq!(state_dot_color(p, IconKind::Reconnecting), color(p.warn));
    }

    /// Task 045 r2 F1 (class: a text with `★`/`⌘` laid out outside `text_galley`): each
    /// shape that draws one of those glyphs draws, under `egui_kittest`'s missing-glyph panic, and
    /// takes the glyph from the icon family; the Quit tooltip reads `Quit ⌘Q`. Task 045.01: the
    /// Default row draws a pill, not `★`, so the `★` cases are a Profile name with `★`, the
    /// second line and the Default pill row (T17).
    #[test]
    fn app_glyphs_come_from_icon_family() {
        let (mut u, t) = addressed(2, |i| ("vpn.example.com".into(), format!("u{i}★")));
        u.set_default(Some(pid(0)));
        let idle = of(&u, t);
        let (mut star, t) = ui_model(1);
        star.set_profiles(
            vec![ProfileEntry {
                id: pid(0),
                name: ProfileName::try_from("★ X").unwrap(),
                auth: Auth::Password,
                address: None,
            }],
            false,
        );
        let star = of(&star, t);
        let (line, t) = addressed(1, |_| ("vpn.example.com".into(), "a★b⌘c".into()));
        let line = of(&line, t);
        // (case, model, hovered label, the glyph the frame must draw)
        let cases: [(&str, PopoverModel, Option<&str>, char); 7] = [
            ("Quit tooltip", connected_work(), Some("Quit"), '\u{2318}'),
            (
                "Settings… shortcut",
                connected_work(),
                Some("Settings…"),
                '\u{2318}',
            ),
            (
                "hotkey hint on the active row",
                connected_work(),
                None,
                '\u{2318}',
            ),
            ("★ in a Profile name", star, None, '\u{2605}'),
            ("★ in the second line", line.clone(), None, '\u{2605}'),
            ("⌘ in the second line", line, None, '\u{2318}'),
            ("★ on the Default pill row", idle, Some("★ P00"), '\u{2605}'),
        ];
        let icons = egui::FontFamily::Name(ICON_FAMILY.into());
        for (case, model, hover, glyph) in cases {
            let mut h = harness(model.clone(), model.height());
            if let Some(label) = hover {
                h.get_by_label(label).hover();
                h.run();
                h.run();
            }
            let all = texts(&h);
            let special: Vec<_> = all
                .iter()
                .filter(|(x, ..)| x.contains('\u{2318}') || x.contains('\u{2605}'))
                .collect();
            assert!(
                special.iter().any(|(x, ..)| x.contains(glyph)),
                "{case}: no {glyph} drawn"
            );
            for (x, family, ..) in &special {
                assert_eq!(family, &icons, "{case}: {x:?} in {family:?}");
            }
            if case == "Quit tooltip" {
                assert!(all.iter().any(|(x, ..)| x.contains("Quit")), "{case}");
                assert!(
                    all.iter().any(|(x, f, ..)| x == "\u{2318}" && *f == icons),
                    "{case}: ⌘ of `Quit ⌘Q`"
                );
            }
        }
    }

    /// An idle model of `n` Profiles `P00…`, each with the host and user `f(i)` gives.
    fn addressed(n: usize, f: impl Fn(usize) -> (String, String)) -> (UiModel, Instant) {
        let t = Instant::now();
        let entries = (0..n)
            .map(|i| {
                let (host, user) = f(i);
                ProfileEntry {
                    id: pid(i),
                    name: ProfileName::try_from(format!("P{i:02}").as_str()).unwrap(),
                    auth: Auth::Password,
                    address: Some(ProfileAddress {
                        server: ServerUrl::try_from(format!("https://{host}").as_str()).unwrap(),
                        username: Username::try_from(user.as_str()).unwrap(),
                    }),
                }
            })
            .collect();
        let mut m = UiModel::new(entries, false, t);
        let _ = m.on_state(TunnelState::Idle {}, t, 0);
        (m, t)
    }

    /// One drawn text shape: its whole text, its rect, whether it was elided, its clip rect.
    struct Shown {
        text: String,
        rect: egui::Rect,
        elided: bool,
        clip: egui::Rect,
    }

    fn shown(h: &Harness<'_, State>) -> Vec<Shown> {
        let mut out = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Text(t) = shape {
                    out.push(Shown {
                        text: t.galley.job.text.clone(),
                        rect: t.galley.rect.translate(t.pos.to_vec2()),
                        elided: t.galley.elided,
                        clip: c.clip_rect,
                    });
                }
            });
        }
        out
    }

    /// The palette the harness `h` draws with.
    fn palette_of<S>(h: &Harness<'_, S>) -> &'static Palette {
        if h.ctx.global_style().visuals.dark_mode {
            &ocui_core::theme::DARK
        } else {
            &ocui_core::theme::LIGHT
        }
    }

    /// The stroked rectangles of the frame: (rect, stroke, kind).
    fn strokes(h: &Harness<'_, State>) -> Vec<(egui::Rect, Stroke, egui::StrokeKind)> {
        let mut out = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Rect(r) = shape
                    && r.stroke.width > 0.0
                {
                    out.push((r.rect, r.stroke, r.stroke_kind));
                }
            });
        }
        out
    }

    /// The focus rings painted in the frame (the `theme::focus_ring_stroke` strokes).
    fn rings(h: &Harness<'_, State>) -> Vec<(egui::Rect, egui::StrokeKind)> {
        let ring = theme::focus_ring_stroke(palette_of(h));
        strokes(h)
            .into_iter()
            .filter(|(_, s, _)| *s == ring)
            .map(|(r, _, k)| (r, k))
            .collect()
    }

    /// The strokes in the accent colour at full alpha (task 045's old focus strokes).
    fn accent_strokes(h: &Harness<'_, State>) -> usize {
        let accent = color(palette_of(h).accent);
        strokes(h)
            .iter()
            .filter(|(_, s, _)| s.color == accent)
            .count()
    }

    /// A harness of `model` drawn in `appearance`.
    fn themed(model: &PopoverModel, appearance: Appearance) -> Harness<'static, State> {
        let mut h = harness(model.clone(), model.height());
        let _ = theme::apply(&h.ctx, appearance);
        h.run();
        h
    }

    /// Task 045.01 T2 (AC1, §13 Desktop 1): fresh Disconnected with a Default Profile, the title
    /// is drawn once and the card leaves out the subtitle line and its gap.
    #[test]
    fn disconnected_title_drawn_once() {
        let (mut u, t) = ui_model(1);
        u.set_default(Some(pid(0)));
        let m = of(&u, t);
        assert_eq!(m.subtitle, None);
        let h = harness(m.clone(), m.height());
        let all = shown(&h);
        let titles: Vec<_> = all.iter().filter(|s| s.text == "Disconnected").collect();
        assert_eq!(
            titles.len(),
            1,
            "{:?}",
            all.iter().map(|s| &s.text).collect::<Vec<_>>()
        );
        let switch = switch_node(&h, "Disconnected").rect();
        let gap = switch.top() - titles[0].rect.bottom();
        assert!(gap < SUBTITLE_H, "gap {gap}");
        assert!(rect_of(&h, "Quit").bottom() <= m.height() + 0.5);
    }

    /// Task 045.01 T3 (AC2): after the user's Disconnect the card reads `Last connected just now
    /// · P00` under the title.
    #[test]
    fn last_connected_subtitle_drawn() {
        let (mut u, t) = ui_model(1);
        u.set_default(Some(pid(0)));
        let _ = u.on_state(
            TunnelState::Connected {
                profile_id: pid(0),
                ip: "10.0.0.2".parse().unwrap(),
                since: 0,
            },
            t,
            0,
        );
        let fx = u.on_click(MenuId::Profile(pid(0)), t);
        let Some(ocui_core::ui_model::Effect::Disconnect(_, click)) = fx.first().copied() else {
            panic!("{fx:?}")
        };
        u.on_disconnect_done(click);
        let _ = u.on_state(TunnelState::Idle {}, t, 0);
        let m = of(&u, t);
        let h = harness(m.clone(), m.height());
        let all = shown(&h);
        let title = all
            .iter()
            .find(|s| s.text == "Disconnected")
            .expect("title");
        let sub = all
            .iter()
            .find(|s| s.text == "Last connected just now · P00")
            .expect("subtitle");
        assert!(sub.rect.top() >= title.rect.bottom());
        assert_eq!(all.iter().filter(|s| s.text == "Disconnected").count(), 1);
    }

    /// Task 045.01 T6 (AC3, §13 Desktop 2): no ring on the first frame; one after a key of the
    /// closed list (Tab, the four arrows); none after a key outside it or a pointer hover.
    #[test]
    fn focus_ring_only_after_focus_key() {
        let m = connected_work();
        let mut h = harness(m.clone(), m.height());
        h.run();
        assert_eq!(focused_label(&h), "Connected");
        assert_eq!(rings(&h).len(), 0);
        assert_eq!(accent_strokes(&h), 0);
        h.key_press(Key::Tab);
        h.run();
        assert_ne!(focused_label(&h), "Connected");
        assert_eq!(rings(&h).len(), 1);
        for key in [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::ArrowLeft,
            Key::ArrowRight,
        ] {
            let mut h = harness(m.clone(), m.height());
            h.key_press(key);
            h.run();
            assert_eq!(rings(&h).len(), 1, "{key:?}");
            assert_eq!(accent_strokes(&h), 0, "{key:?}");
        }
        // Keys outside the list, and a hover, leave the flag.
        let (u, t) = ui_model(1);
        let off = of(&u, t);
        let mut h = harness(off.clone(), off.height());
        h.key_press(Key::A);
        h.run();
        assert_eq!(rings(&h).len(), 0, "A");
        h.get_by_label("Settings…").hover();
        h.run();
        assert_eq!(rings(&h).len(), 0, "hover");
        h.key_press(Key::Space);
        h.run();
        assert_eq!(rings(&h).len(), 0, "Space");
    }

    /// Task 045.01 T7 (AC3 "one outline, no inner gap"): on each control the ring is one stroke
    /// outside the control's own rect (a row: its fill, the rect less `ROW_INSET`).
    #[test]
    fn focus_ring_is_one_outside_outline() {
        let (mut u, t) = ui_model(1);
        u.set_default(Some(pid(0)));
        let _ = u.on_state(TunnelState::Idle {}, t, 0);
        u.on_kill_switch(ocui_core::killswitch::KillSwitchStatus::Active);
        let ks = of(&u, t);
        let idle = of(&ui_model(1).0, t);
        let cases: [(&PopoverModel, &str, f32); 5] = [
            (&ks, "Turn Off Kill Switch", 0.0),
            (&ks, "★ P00", ROW_INSET),
            (&idle, "Settings…", 0.0),
            (&idle, "View logs", 0.0),
            (&idle, "Quit", 0.0),
        ];
        for (m, label, inset) in cases {
            let mut h = harness(m.clone(), m.height());
            h.key_press(Key::Tab);
            h.run();
            h.get_by_label(label).focus();
            h.run();
            assert_eq!(focused_label(&h), label);
            let rings = rings(&h);
            assert_eq!(rings.len(), 1, "{label}: {rings:?}");
            let want = rect_of(&h, label).shrink(inset);
            let (r, kind) = rings[0];
            assert_eq!(kind, egui::StrokeKind::Outside, "{label}");
            assert!(
                (r.min - want.min).length() < 0.5 && (r.max - want.max).length() < 0.5,
                "{label}: {r:?} vs {want:?}"
            );
            assert_eq!(accent_strokes(&h), 0, "{label}");
        }
        // The card switch (enabled with a Default Profile).
        let mut h = harness(ks.clone(), ks.height());
        h.key_press(Key::Tab);
        h.run();
        switch_node(&h, "Error").focus();
        h.run();
        let rings = rings(&h);
        assert_eq!(rings.len(), 1);
        let want = switch_node(&h, "Error").rect();
        assert!(
            (rings[0].0.min - want.min).length() < 0.5,
            "{rings:?} {want:?}"
        );
    }

    /// Task 045.01 T8 (Q4): the first-frame focus on a row draws no focus fill; the keyboard
    /// focus on the same row draws the fill and the ring.
    #[test]
    #[allow(
        clippy::many_single_char_names,
        reason = "test code: the model, time, harness, palette and rects"
    )]
    fn first_frame_row_focus_has_no_focus_fill() {
        let (u, t) = ui_model(1);
        let m = of(&u, t);
        assert!(!m.switch.enabled);
        let mut h = harness(m.clone(), m.height());
        h.run();
        assert_eq!(focused_label(&h), "P00");
        let p = palette_of(&h);
        let row = rect_of(&h, "P00");
        let fills = |h: &Harness<'_, State>| {
            let mut out = Vec::new();
            for c in &h.output().shapes {
                crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                    if let egui::Shape::Rect(r) = shape
                        && row.contains_rect(r.rect)
                    {
                        out.push(r.fill);
                    }
                });
            }
            out
        };
        assert!(!fills(&h).contains(&color(p.row_selected_bg)));
        assert_eq!(rings(&h).len(), 0);
        h.key_press(Key::Tab);
        h.run();
        h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
        h.run();
        assert_eq!(focused_label(&h), "P00");
        assert!(fills(&h).contains(&color(p.row_selected_bg)));
        assert_eq!(rings(&h).len(), 1);
    }

    /// Task 045.01 T9, T16 (AC4, §13 Desktop 3, §8 light theme): at 380 points, dark and light,
    /// each footer text lies inside its button less 8 points and is not elided; `⌘,` ends 12
    /// points inside `Settings…`; the three buttons are one line of equal height, side by side,
    /// inside the margin.
    #[test]
    fn footer_labels_fit_at_380() {
        let m = connected_work();
        for a in [Appearance::Dark, Appearance::Light] {
            let h = themed(&m, a);
            let all = shown(&h);
            let rects: Vec<egui::Rect> = ["Settings…", "View logs", "Quit"]
                .iter()
                .map(|l| rect_of(&h, l))
                .collect();
            for (label, b) in ["Settings…", "View logs", "Quit"].iter().zip(&rects) {
                let inside: Vec<_> = all.iter().filter(|s| b.contains(s.rect.center())).collect();
                assert!(inside.iter().any(|s| s.text == *label), "{a:?} {label}");
                for s in &inside {
                    assert!(
                        b.shrink(8.0).contains_rect(s.rect),
                        "{a:?} {label}: {:?}",
                        s.rect
                    );
                    assert!(!s.elided, "{a:?} {label}");
                }
                assert!(
                    (b.height() - METRICS.big_button_h).abs() < 0.5,
                    "{a:?} {label}"
                );
                assert!((b.top() - rects[0].top()).abs() < 0.5, "{a:?} {label}");
            }
            let hint = all.iter().find(|s| s.text == "⌘,").expect("⌘,");
            assert!((hint.rect.right() - (rects[0].right() - 12.0)).abs() < 0.5);
            assert!(rects[0].right() <= rects[1].left() && rects[1].right() <= rects[2].left());
            assert!(rects[2].right() <= WIDTH - PAD + 0.5, "{:?}", rects[2]);
        }
    }

    /// Task 045.01 T11 (AC5, §13 Desktop 4, §8): a 253-char host and a 256-char user: the second
    /// line is an elided galley within the row; the description holds the full text.
    #[test]
    #[allow(
        clippy::many_single_char_names,
        reason = "test code: the model, time, harness, palette and rects"
    )]
    fn long_host_row_truncates_label_keeps_full() {
        let host = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(61)
        );
        assert_eq!(host.len(), 253);
        let user = "u".repeat(256);
        let (u, t) = addressed(1, |_| (host.clone(), user.clone()));
        let m = of(&u, t);
        let h = harness(m.clone(), m.height());
        let full = format!("{host} · {user}");
        let row = h.get_by_label("P00");
        assert_eq!(
            row.accesskit_node().description().as_deref(),
            Some(full.as_str())
        );
        let r = row.rect();
        let all = shown(&h);
        let line = all.iter().find(|s| s.text == full).expect("second line");
        assert!(line.elided);
        assert!(
            line.rect.right() <= r.right() - 12.0 + 0.5,
            "{:?} in {r:?}",
            line.rect
        );
    }

    /// Task 045.01 T12 (AC5, §13 Desktop 5): the Default row draws `Default`, no `★`; its label
    /// is today's and its description ends with `, default`; the connected form draws `P00` and
    /// the trailing `Disconnect` (task 045.04); with a 64-char name and the hotkey hint, the pill sits after the
    /// clipped name and before the hint.
    #[test]
    #[allow(
        clippy::many_single_char_names,
        reason = "test code: the model, time, harness, palette and rects"
    )]
    fn default_row_shows_pill_and_description() {
        let (mut u, t) = addressed(2, |i| (format!("vpn{i}.example.com"), format!("user{i}")));
        u.set_default(Some(pid(0)));
        let m = of(&u, t);
        let h = harness(m.clone(), m.height());
        let row = h.get_by_label("★ P00");
        let r = row.rect();
        let d = row.accesskit_node().description().unwrap_or_default();
        assert_eq!(d, "vpn0.example.com · user0, default");
        let other = h.get_by_label("P01").accesskit_node().description();
        assert_eq!(other.as_deref(), Some("vpn1.example.com · user1"));
        let all = shown(&h);
        let in_row: Vec<_> = all.iter().filter(|s| r.contains(s.rect.center())).collect();
        assert!(in_row.iter().any(|s| s.text == DEFAULT_PILL));
        assert!(in_row.iter().any(|s| s.text == "P00"));
        assert!(!in_row.iter().any(|s| s.text.contains('\u{2605}')));
        // Connected to the Default Profile.
        let _ = u.on_state(
            TunnelState::Connected {
                profile_id: pid(0),
                ip: "10.0.0.2".parse().unwrap(),
                since: 0,
            },
            t,
            0,
        );
        let up = of(&u, t);
        let h = harness(up.clone(), up.height());
        let r = rect_of(&h, "Disconnect ★ P00");
        let all = shown(&h);
        let in_row: Vec<_> = all.iter().filter(|s| r.contains(s.rect.center())).collect();
        assert!(in_row.iter().any(|s| s.text == "P00"));
        assert!(in_row.iter().any(|s| s.text == DISCONNECT));
        assert!(in_row.iter().any(|s| s.text == DEFAULT_PILL));
        // A 64-char name, the Default pill and the hotkey hint.
        let long = "N".repeat(64);
        let (mut u, t) = addressed(1, |_| ("vpn.example.com".into(), "u".into()));
        let mut list = vec![ProfileEntry {
            id: pid(0),
            name: ProfileName::try_from(long.as_str()).unwrap(),
            auth: Auth::Password,
            address: None,
        }];
        list[0].address = Some(ProfileAddress {
            server: ServerUrl::try_from("vpn.example.com").unwrap(),
            username: Username::try_from("u").unwrap(),
        });
        u.set_profiles(list, false);
        u.set_default(Some(pid(0)));
        let key = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
        u.set_hotkey(Some(key));
        let m = of(&u, t);
        let h = harness(m.clone(), m.height());
        let all = shown(&h);
        let name = all.iter().find(|s| s.text == long).expect("name");
        let pill = all.iter().find(|s| s.text == DEFAULT_PILL).expect("pill");
        let hint = all.iter().find(|s| s.text == key.label()).expect("hint");
        assert!(
            name.clip.right() <= pill.rect.left() + 0.5,
            "{:?} {:?}",
            name.clip,
            pill.rect
        );
        assert!(
            pill.rect.right() + 6.0 <= hint.rect.left(),
            "{:?} {:?}",
            pill.rect,
            hint.rect
        );
    }

    /// Task 045.01 T13 (AC5): each row draws `host · user` in the monospace face, in the
    /// secondary text colour, inside its row.
    #[test]
    #[allow(
        clippy::many_single_char_names,
        reason = "test code: the model, time, harness, palette and rects"
    )]
    fn profile_rows_show_host_and_user() {
        let (u, t) = addressed(2, |i| (format!("vpn{i}.example.com"), format!("user{i}")));
        let m = of(&u, t);
        let h = harness(m.clone(), m.height());
        let p = palette_of(&h);
        let all = texts(&h);
        for i in 0..2 {
            let line = format!("vpn{i}.example.com · user{i}");
            let r = rect_of(&h, &format!("P{i:02}"));
            let (_, family, c, rect) = all.iter().find(|(x, ..)| *x == line).expect("line");
            assert_eq!(*family, egui::FontFamily::Monospace);
            assert_eq!(*c, color(p.secondary_text));
            assert!(r.contains_rect(*rect), "{rect:?} in {r:?}");
        }
    }

    /// Task 045.01 r2 F1 (class: a text holding a Profile name laid out outside `text_galley`):
    /// the card subtitle, as `Last connected … · <name>` and as each status line that holds the
    /// name, draws `★` and `⌘` under `egui_kittest`'s missing-glyph panic, from the icon family,
    /// in one elided row inside the card; the subtitle keeps a `Label` AccessKit node.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one flat table of subtitle shapes and its checks"
    )]
    fn subtitle_name_glyphs_from_icon_family() {
        type Setup = fn(&mut UiModel, Instant);
        let shapes: [(&str, Setup, &str); 5] = [
            (
                "last connected",
                |u, t| {
                    let _ = u.on_state(
                        TunnelState::Connected {
                            profile_id: pid(0),
                            ip: "10.0.0.2".parse().unwrap(),
                            since: 0,
                        },
                        t,
                        0,
                    );
                    let _ = u.on_state(TunnelState::Idle {}, t, 0);
                },
                "Last connected just now · {}",
            ),
            (
                "connecting",
                |u, t| drop(u.on_state(TunnelState::Connecting { profile_id: pid(0) }, t, 0)),
                "Connecting to {}…",
            ),
            (
                "awaiting otp",
                |u, t| drop(u.on_state(TunnelState::AwaitingOtp { profile_id: pid(0) }, t, 0)),
                "Waiting for code — {}",
            ),
            (
                "suspended",
                |u, t| {
                    drop(u.on_state(
                        TunnelState::Suspended {
                            profile_id: pid(0),
                            at: 0,
                        },
                        t,
                        0,
                    ));
                },
                "Paused for sleep — {}",
            ),
            (
                "signing in",
                |u, t| {
                    let fx = u.on_click(MenuId::Profile(pid(0)), t);
                    let Some(ocui_core::ui_model::Effect::Connect(_, click)) = fx.first().copied()
                    else {
                        panic!("{fx:?}")
                    };
                    u.on_sign_in_started(click);
                },
                "Signing in to {} in your browser…",
            ),
        ];
        let icons = egui::FontFamily::Name(ICON_FAMILY.into());
        for name in ["★ X", "a⌘b", &format!("★{}", "N".repeat(63))] {
            for (case, setup, form) in shapes {
                let (mut u, t) = ui_model(1);
                u.set_profiles(
                    vec![ProfileEntry {
                        id: pid(0),
                        name: ProfileName::try_from(name).unwrap(),
                        auth: Auth::Password,
                        address: None,
                    }],
                    false,
                );
                u.set_default(Some(pid(0)));
                let _ = u.on_state(TunnelState::Idle {}, t, 0);
                setup(&mut u, t);
                let m = of(&u, t);
                let want = form.replace("{}", name);
                assert_eq!(m.subtitle.as_deref(), Some(want.as_str()), "{case} {name}");
                let h = harness(m.clone(), m.height());
                let all = shown(&h);
                let sub = all.iter().find(|s| s.text == want).expect("subtitle drawn");
                let card_right = WIDTH - PAD - 16.0;
                assert!(
                    sub.rect.right() <= card_right + 0.5,
                    "{case} {name}: {:?}",
                    sub.rect
                );
                assert_eq!(sub.elided, name.len() > 10, "{case} {name}");
                let glyph = if name.contains('⌘') { "⌘" } else { "★" };
                let fams: Vec<_> = texts(&h)
                    .into_iter()
                    .filter(|(x, ..)| x == glyph)
                    .map(|(_, f, ..)| f)
                    .collect();
                assert!(
                    !fams.is_empty() && fams.iter().all(|f| *f == icons),
                    "{case} {name}"
                );
                assert!(
                    h.query_all_by_role(Role::Label)
                        .any(
                            |n| n.accesskit_node().value().as_deref() == Some(want.as_str())
                                || n.accesskit_node().label().as_deref() == Some(want.as_str())
                        ),
                    "{case} {name}: no Label node"
                );
            }
        }
        // The Trusted network line: the SSID text (it may hold `★`) is the subtitle.
        let (mut u, t) = ui_model(1);
        let _ = u.on_state(TunnelState::Idle {}, t, 0);
        u.set_trusted(Some(ocui_core::trust::Ssid::parse("★ net").unwrap()));
        let m = of(&u, t);
        let sub = m.subtitle.clone().expect("trusted subtitle");
        assert!(sub.contains("★ net"), "{sub}");
        let h = harness(m.clone(), m.height());
        assert!(shown(&h).iter().any(|s| s.text == sub));
        assert!(texts(&h).iter().any(|(x, f, ..)| x == "★" && *f == icons));
    }

    /// The texts drawn inside `row`, left to right.
    fn texts_in(h: &Harness<'_, State>, row: egui::Rect) -> Vec<Shown> {
        let mut v: Vec<_> = shown(h)
            .into_iter()
            .filter(|s| row.contains(s.rect.center()))
            .collect();
        v.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        v
    }

    /// Task 045.04 AC1, §13 Desktop 1, §8 (not-Default case): the active row's leftmost text is
    /// the name and the text `Disconnect` sits at its right edge; no drawn text in the row starts
    /// with `Disconnect `; the row keeps its label and is the one button in its rect (no node
    /// labelled `Disconnect`); no badge. The connected Profile as the Default and not.
    #[test]
    fn active_row_shows_name_and_trailing_disconnect() {
        let (mut not_default, t) = ui_model(2);
        not_default.set_default(Some(pid(1)));
        let _ = not_default.on_state(
            TunnelState::Connected {
                profile_id: pid(0),
                ip: "10.0.0.2".parse().unwrap(),
                since: 0,
            },
            t,
            0,
        );
        for (case, m, label) in [
            ("Default", connected_work(), "Disconnect ★ P00"),
            ("not Default", of(&not_default, t), "Disconnect P00"),
        ] {
            let h = harness(m.clone(), m.height());
            let node = h.get_by_label(label);
            assert_eq!(node.accesskit_node().role(), Role::Button, "{case}");
            let r = node.rect();
            let in_row = texts_in(&h, r);
            let first = in_row.first().expect("row text");
            assert_eq!(first.text, "P00", "{case}: {:?}", texts_in(&h, r).len());
            let trailing = in_row
                .iter()
                .find(|s| s.text == DISCONNECT)
                .expect("trailing Disconnect");
            assert!(trailing.rect.left() > first.rect.right(), "{case}");
            assert!(trailing.rect.right() <= r.right(), "{case}");
            assert!(
                !in_row.iter().any(|s| s.text.starts_with("Disconnect ")),
                "{case}"
            );
            assert!(!in_row.iter().any(|s| s.text == m.title), "{case}: badge");
            assert!(h.query_by_label(DISCONNECT).is_none(), "{case}");
            let buttons = h
                .root()
                .children_recursive()
                .filter(|n| n.accesskit_node().role() == Role::Button && r.contains_rect(n.rect()))
                .count();
            assert_eq!(buttons, 1, "{case}");
        }
        // An idle row has no trailing text.
        let (mut u, t) = ui_model(2);
        u.set_default(Some(pid(0)));
        let idle = of(&u, t);
        let h = harness(idle.clone(), idle.height());
        assert!(
            !texts_in(&h, rect_of(&h, "P01"))
                .iter()
                .any(|s| s.text == DISCONNECT)
        );
    }

    /// Task 045.04 AC2, §13 Desktop 2, §13 Refusals, §8: no Default Profile and Disconnected:
    /// the card draws the hint and the switch is disabled; its click sends nothing. One Profile
    /// set as Default: no hint.
    #[test]
    fn no_default_shows_hint() {
        use ocui_core::ui_model::text::NO_DEFAULT_HINT;
        let (u, t) = ui_model(2);
        let m = of(&u, t);
        let mut h = harness(m.clone(), m.height());
        assert!(shown(&h).iter().any(|s| s.text == NO_DEFAULT_HINT));
        let sw = switch_node(&h, "Disconnected");
        assert!(sw.accesskit_node().is_disabled());
        sw.click();
        h.run();
        assert_eq!(h.state().sent, []);
        let (mut one, t) = ui_model(1);
        one.set_default(Some(pid(0)));
        let m = of(&one, t);
        let h = harness(m.clone(), m.height());
        assert!(!shown(&h).iter().any(|s| s.text == NO_DEFAULT_HINT));
        assert!(
            !switch_node(&h, "Disconnected")
                .accesskit_node()
                .is_disabled()
        );
    }

    /// The fade meshes drawn: 4-vertex meshes whose top two vertices are transparent and whose
    /// bottom two are `bg`, as (top, bottom) y.
    fn fades(h: &Harness<'_, State>, bg: Color32) -> Vec<(f32, f32)> {
        let mut out = Vec::new();
        for c in &h.output().shapes {
            crate::ui::render_tests::walk(&c.shape, &mut |shape| {
                if let egui::Shape::Mesh(m) = shape
                    && m.vertices.len() == 4
                    && m.vertices[..2]
                        .iter()
                        .all(|v| v.color == Color32::TRANSPARENT)
                    && m.vertices[2..].iter().all(|v| v.color == bg)
                {
                    out.push((m.vertices[0].pos.y, m.vertices[2].pos.y));
                }
            });
        }
        out
    }

    /// Task 045.04 AC3, §13 Desktop 3 (paint part): 12 Profiles at a 600-point window paint one
    /// 16-point fade over the list's bottom edge (the bottom of the list's viewport, above the
    /// footer); 2 Profiles paint none; scrolled to the last row, none.
    #[test]
    fn twelve_profiles_paint_bottom_fade() {
        let (u, t) = ui_model(12);
        let m = of(&u, t);
        let mut h = harness(m.clone(), 600.0);
        let bg = color(palette_of(&h).popover_bg);
        let drawn = fades(&h, bg);
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        let (top, bottom) = drawn[0];
        assert!((bottom - top - LIST_FADE_H).abs() < 1e-3, "{drawn:?}");
        let list_top = rect_of(&h, "P00").top();
        let list_bottom = list_top + m.list_height(600.0);
        assert!(
            (bottom - list_bottom).abs() <= 1.0,
            "{bottom} vs {list_bottom}"
        );
        assert!(bottom <= rect_of(&h, "Settings…").top(), "{bottom}");
        // Scrolled to the end: no fade.
        h.get_by_label("P00").focus();
        h.run();
        for _ in 0..11 {
            h.key_press(Key::ArrowDown);
            h.run();
        }
        h.run();
        assert_eq!(focused_label(&h), "P11");
        assert_eq!(fades(&h, bg), []);
        // Two Profiles: no overflow, no fade.
        let (u, t) = ui_model(2);
        let m = of(&u, t);
        let h = harness(m, 600.0);
        assert_eq!(fades(&h, bg), []);
    }

    /// Task 045.04: `list_fades` on both sides of each boundary (half a point of slack).
    #[test]
    fn list_fade_boundaries() {
        for (content, view, offset, want) in [
            (100.0, 100.0, 0.0, false),
            (100.4, 100.0, 0.0, false),
            (100.6, 100.0, 0.0, true),
            (200.0, 100.0, 0.0, true),
            (200.0, 100.0, 99.0, true),
            (200.0, 100.0, 99.6, false),
            (200.0, 100.0, 100.0, false),
            (50.0, 100.0, 0.0, false),
        ] {
            assert_eq!(
                list_fades(content, view, offset),
                want,
                "{content} {view} {offset}"
            );
        }
    }

    /// Task 045.02: a model of P00..P01 after `setup`.
    fn model_after(setup: impl FnOnce(&mut UiModel, Instant)) -> (UiModel, Instant) {
        let (mut m, t) = ui_model(2);
        setup(&mut m, t);
        (m, t)
    }

    fn exited(p: ProfileId, reason: ocui_core::ipc::ExitReason, at: u64) -> TunnelState {
        TunnelState::Exited {
            profile_id: p,
            reason,
            at,
            was_connected: true,
        }
    }

    /// The galleys of the last frame whose text is `text`.
    fn galleys_of<S>(h: &Harness<'_, S>, text: &str) -> Vec<Arc<Galley>> {
        let mut out = Vec::new();
        for clipped in &h.output().shapes {
            super::super::render_tests::walk(&clipped.shape, &mut |shape| {
                if let egui::Shape::Text(t) = shape
                    && t.galley.job.text == text
                {
                    out.push(t.galley.clone());
                }
            });
        }
        out
    }

    /// Task 045.02 T21 (§4c reason ≤ 3 rows, then `…`): every reachable Failed subtitle wraps to
    /// exactly the model's `subtitle_rows`, never elided; a longer text stops at 3 rows with `…`.
    #[test]
    fn reason_rows_fit() {
        use ocui_core::ipc::{ExitKind, ExitReason};
        use ocui_core::reconnect::GiveUpReason;
        use ocui_core::ui_model::{INSTALL_HELPER_TEXT, reason_text};
        let pin = ocui_core::profile::Fingerprint::try_from(
            "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=",
        )
        .unwrap();
        let exits = [
            ExitReason::AuthFailed,
            ExitReason::CertUntrusted { pin: pin.clone() },
            ExitReason::CertMismatch { pin },
            ExitReason::CookieRejected,
            ExitReason::UnexpectedPrompt,
            ExitReason::OtpTimeout,
            ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
        ];
        let gave = [
            GiveUpReason::TooManyFailures,
            GiveUpReason::BudgetExceeded,
            GiveUpReason::AuthFailed,
            GiveUpReason::CertUntrusted,
            GiveUpReason::CertMismatch,
            GiveUpReason::NoPassword,
            GiveUpReason::KeychainLocked,
            GiveUpReason::KeychainDenied,
            GiveUpReason::NoFingerprint,
            GiveUpReason::OtpNeeded,
            GiveUpReason::SignInNeeded,
        ];
        let mut texts: Vec<String> = exits
            .iter()
            .map(|r| format!("Error: {}", reason_text(r)))
            .collect();
        for r in gave {
            texts.push(format!("Error: {} — gave up after 1 attempt", r.text()));
            texts.push(format!("Error: {} — gave up after 8 attempts", r.text()));
        }
        texts.push(INSTALL_HELPER_TEXT.to_owned());
        let (m, t) = model_after(|m, t| {
            let _ = m.on_state(exited(pid(0), ExitReason::AuthFailed, 1), t, 0);
        });
        let base = of(&m, t);
        assert!(base.action.is_some());
        let mut two = 0;
        for text in &texts {
            let mut pm = base.clone();
            pm.subtitle = Some(text.clone());
            let h = harness(pm.clone(), pm.height());
            let g = galleys_of(&h, text);
            assert_eq!(g.len(), 1, "{text}");
            assert!(!g[0].elided, "{text}");
            assert!(g[0].rows.len() <= 3, "{text}");
            // The rows drawn are the rows the model's height then counts.
            fit_subtitle_rows(&h.ctx, &mut pm);
            assert_eq!(usize::from(pm.subtitle_rows), g[0].rows.len(), "{text}");
            two += usize::from(pm.subtitle_rows == 2);
        }
        assert!(two > 0, "some reasons wrap");
        let long = "x".repeat(400);
        let mut pm = base.clone();
        pm.subtitle = Some(long.clone());
        let h = harness(pm.clone(), pm.height());
        let g = galleys_of(&h, &long);
        assert_eq!(g[0].rows.len(), 3);
        assert!(g[0].elided);
        fit_subtitle_rows(&h.ctx, &mut pm);
        assert_eq!(pm.subtitle_rows, 3);
        let fonts = h;
        // Every other card: 1 row.
        let mut other = connected_work();
        other.subtitle_rows = 3;
        fit_subtitle_rows(&fonts.ctx, &mut other);
        assert_eq!(other.subtitle_rows, 1);
    }

    /// Task 045.02 T26 (§4c a11y, glyphs): the traffic line's node is labelled `Sent …,
    /// received …`; no node carries the arrows; a `★` name draws without a missing glyph.
    #[test]
    fn traffic_line_accesskit_and_glyphs() {
        use ocui_core::traffic::{CounterLine, Totals};
        let (mut m, t) = ui_model(2);
        m.set_default(Some(pid(0)));
        let _ = m.on_state(
            TunnelState::Connected {
                profile_id: pid(0),
                ip: "10.0.0.2".parse().unwrap(),
                since: 0,
            },
            t,
            0,
        );
        m.set_traffic(Some(CounterLine::Totals(Totals {
            bytes_in: 5_242_880,
            bytes_out: 1536,
        })));
        let pm = of(&m, t);
        let h = harness(pm.clone(), pm.height());
        assert!(h.query_by_label("Sent 1.5 KB, received 5.0 MB").is_some());
        assert!(!h.root().children_recursive().any(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with('↑'))
        }),);
        assert_eq!(galleys_of(&h, "↑ 1.5 KB  ↓ 5.0 MB").len(), 1);
    }

    /// Task 045.02 T27 (§4c a11y countdown): the subtitle node keeps its label while the
    /// seconds count down.
    #[test]
    fn countdown_label_stable() {
        use ocui_core::reconnect::ReconnectView;
        let (mut m, t) = ui_model(2);
        let _ = m.on_state(
            exited(
                pid(0),
                ocui_core::ipc::ExitReason::Exited {
                    code_or_signal: ocui_core::ipc::ExitKind::Code(1),
                },
                1,
            ),
            t,
            0,
        );
        m.on_reconnect(Some(ReconnectView::Waiting {
            profile_id: pid(0),
            attempt: 3,
            until: t + std::time::Duration::from_secs(8),
        }));
        for d in [0, 1] {
            let pm = of(&m, t + std::time::Duration::from_secs(d));
            let h = harness(pm.clone(), pm.height());
            assert!(h.query_by_label("Reconnecting… attempt 3").is_some(), "{d}");
            assert!(
                !h.root().children_recursive().any(|n| n
                    .accesskit_node()
                    .label()
                    .is_some_and(|l| l.contains("next try in"))),
                "{d}"
            );
            let want = format!("Reconnecting… attempt 3 · next try in {} s", 8 - d);
            assert_eq!(galleys_of(&h, &want).len(), 1, "{d}");
            // The switch reads `Cancel`.
            assert_eq!(galleys_of(&h, "Cancel").len(), 1, "{d}");
        }
    }

    /// Task 045.02 T28 (§4c keyboard): the action takes the switch's first-frame focus and Tab
    /// slot; a disabled action leaves it to the first enabled row; clicks send the action.
    #[test]
    fn action_takes_switch_focus() {
        use ocui_core::ipc::ExitReason;
        // Edit Profile… (auth rejected).
        let (m, t) = model_after(|m, t| {
            let _ = m.on_state(exited(pid(0), ExitReason::AuthFailed, 1), t, 0);
        });
        let pm = of(&m, t);
        let mut h = harness(pm.clone(), pm.height());
        h.run();
        assert_eq!(focused_label(&h), "Edit Profile…");
        assert!(
            !h.root()
                .children_recursive()
                .any(|n| n.accesskit_node().role() == egui::accesskit::Role::Switch)
        );
        h.key_press(Key::Tab);
        h.run();
        assert_eq!(focused_label(&h), "P00");
        let mut h = harness(pm.clone(), pm.height());
        h.get_by_label("Edit Profile…").click();
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Choose(MenuId::EditProfile(pid(0)))]
        );
        // Try again (another reason): a Toggle, the popover stays.
        let (m, t) = model_after(|m, t| {
            let _ = m.on_state(
                exited(
                    pid(0),
                    ExitReason::Exited {
                        code_or_signal: ocui_core::ipc::ExitKind::Code(1),
                    },
                    1,
                ),
                t,
                0,
            );
        });
        let pm = of(&m, t);
        let mut h = harness(pm.clone(), pm.height());
        h.get_by_label("Try again").click();
        h.run();
        assert_eq!(
            h.state().sent,
            [PopoverAction::Toggle(MenuId::Profile(pid(0)))]
        );
        // Profile deleted: `Try again` disabled; focus on the first enabled row.
        let (mut m, t) = model_after(|m, t| {
            let _ = m.on_state(exited(pid(0), ExitReason::AuthFailed, 1), t, 0);
        });
        m.set_profiles(
            vec![ProfileEntry {
                id: pid(1),
                name: ProfileName::try_from("P01").unwrap(),
                auth: Auth::Password,
                address: None,
            }],
            false,
        );
        let pm = of(&m, t);
        let mut h = harness(pm.clone(), pm.height());
        h.run();
        assert!(h.get_by_label("Try again").accesskit_node().is_disabled());
        assert_eq!(focused_label(&h), "P01");
        h.get_by_label("Try again").click();
        h.run();
        assert_eq!(h.state().sent, []);
    }
}
