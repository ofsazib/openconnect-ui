//! The menu-bar popover's egui view (task 043, ADR 0017; task 045: the redesign canvas): it
//! draws an `ocui_core::popover::PopoverModel` and returns what the user did. egui only, no OS
//! call; `ui::tray` owns the window and the open/close state.
//!
//! Layout, top to bottom: the card, tinted by the Connection state (`theme::card_tint`): a
//! status dot, the title and the uptime; the Profile name and the IP, or the status line; then
//! the card switch, drawn as a full-width button whose visible text is `Disconnect` while the
//! switch is on, else `Connect`, and whose AccessKit node is a `Switch` labelled with the title
//! (`Connected`, `Disconnected`, …), `toggled` the switch's state, with the visible text as its
//! description (task 045 Q4 ruling). Then the action rows (the `Turn Off Kill Switch` item is
//! drawn as the Kill switch row: `Kill switch`, [`KILL_SWITCH_HINT`] and the item as a button
//! with its own label) and the notes; the `PROFILES` caption and the Profile rows, each with a
//! status dot (the connected row also shows the title as a badge, unless it shows the toggle
//! shortcut), in a list that scrolls past 8 rows; the footer line: `Settings…` (⌘,),
//! `View logs` and `Quit`, an icon button with the AccessKit label `Quit`, no visible text and
//! the tooltip `Quit ⌘Q`. Every text with `★` or `⌘` (the row labels, the shortcuts, the Quit
//! tooltip) is laid out by `text_galley`, which takes those two glyphs from the icon family.
//! Each row is one focusable button whose AccessKit label is the menu item's label. The first
//! frame with nothing focused focuses the card switch when it is enabled, else the first
//! enabled row; egui moves the focus with the arrow keys and Tab and clicks with Space and
//! Enter. Keys read here, by `popover::key_command`: Esc, ⌘, and ⌘Q.

use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{
    Color32, FontFamily, FontId, Galley, Key, Modifiers, Response, Role, Sense, Stroke, TextFormat,
    Ui, WidgetInfo,
};
use ocui_core::popover::{
    CARD_H, FIELDS_H, FOOTER_H, GAP, KILL_SWITCH, KILL_SWITCH_HINT, KeyCommand, LABEL_H, NOTE_H,
    PAD, PopKey, PopoverModel, ROW_H, Row, key_command,
};
use ocui_core::settings_model::text::{CONNECT, DISCONNECT};
use ocui_core::theme::{METRICS, Palette, card_tint};
use ocui_core::ui_model::{CardField, Dot, IconKind, MenuId};

use super::theme::{self, ICON_FAMILY, Icon, TextSize, color, current};

/// The popover window's title (the screen reader reads it; the window has no title bar).
pub const TITLE: &str = "OpenConnect UI";

/// The caption above the Profile rows (task 045).
pub const PROFILES_CAPTION: &str = "PROFILES";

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

/// `text` laid out in `font`, with `★` and `⌘` (closed list) taken from the icon family:
/// egui's text fonts have neither glyph (task 042 keeps the icon family out of the text
/// fallback chains).
fn text_galley(ui: &Ui, text: &str, font: &FontId, color: Color32) -> Arc<Galley> {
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
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The body font.
fn body(ui: &Ui) -> FontId {
    egui::TextStyle::Body.resolve(ui.style())
}

/// Paints the hover/focus look of a row-like control at `rect`.
fn paint_focus(ui: &Ui, response: &Response, rect: egui::Rect, fill_always: bool) {
    let p = current(ui);
    let r = f32::from(METRICS.corner_radius);
    if fill_always || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, r, color(p.row_selected_bg));
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            r,
            Stroke::new(2.0, color(p.accent)),
            egui::StrokeKind::Inside,
        );
    }
}

/// One row: a full-width button of height `ROW_H` with an optional dot on its left and an
/// optional right text (the shortcut, else the badge) in `right_color`; disabled rows can't be
/// focused or clicked.
fn row_ui(
    ui: &mut Ui,
    row: &Row,
    dot: Option<Color32>,
    right: Option<(&str, Color32)>,
    marked: bool,
) -> Response {
    ui.add_enabled_ui(row.enabled, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
        let enabled = ui.is_enabled();
        let label = row.label.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label.clone()));
        // A focused row outside the list's visible part scrolls into it (arrow keys, Tab).
        if response.has_focus() && !ui.clip_rect().contains_rect(rect) {
            response.scroll_to_me(None);
        }
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            paint_focus(ui, &response, rect, marked);
            let mut text_x = rect.left() + 12.0;
            if let Some(c) = dot {
                ui.painter().circle_filled(
                    egui::pos2(rect.left() + 12.0 + 4.5, rect.center().y),
                    4.5,
                    c,
                );
                text_x += 21.0;
            }
            let text_color = if enabled {
                color(p.text)
            } else {
                color(p.secondary_text)
            };
            let mut right_w = 0.0;
            if let Some((s, c)) = right {
                let font = egui::TextStyle::Small.resolve(ui.style());
                let hint = text_galley(ui, s, &font, c);
                right_w = hint.size().x + 12.0;
                let at = egui::pos2(
                    rect.right() - 12.0 - hint.size().x,
                    rect.center().y - hint.size().y / 2.0,
                );
                ui.painter().galley(at, hint, c);
            }
            let label = text_galley(ui, &row.label, &body(ui), text_color);
            let y = rect.center().y - label.size().y / 2.0;
            let clip = egui::Rect::from_min_max(
                rect.min,
                egui::pos2(rect.right() - 12.0 - right_w, rect.max.y),
            );
            ui.painter()
                .with_clip_rect(clip.intersect(ui.clip_rect()))
                .galley(egui::pos2(text_x, y), label, text_color);
        }
        response
    })
    .inner
}

/// The Kill switch row (task 045): `Kill switch` and its hint on the left, `row` (today's
/// `Turn Off Kill Switch` item) as a button with its own label on the right.
fn kill_switch_row(ui: &mut Ui, row: &Row) -> Response {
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
                ui.add_enabled(
                    row.enabled,
                    theme::secondary_button(ui, &row.label).min_size(egui::vec2(0.0, 36.0)),
                )
            })
            .inner
        },
    )
    .inner
}

/// A footer button `width` points wide: `row`'s label centred, its shortcut on the right.
fn footer_button(ui: &mut Ui, row: &Row, width: f32) -> Response {
    ui.add_enabled_ui(row.enabled, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, METRICS.big_button_h), Sense::click());
        let enabled = ui.is_enabled();
        let label = row.label.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label.clone()));
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            let r = f32::from(METRICS.corner_radius);
            let fill = if response.hovered() || response.has_focus() {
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
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    r,
                    Stroke::new(2.0, color(p.accent)),
                    egui::StrokeKind::Inside,
                );
            }
            let text_color = if enabled {
                color(p.text)
            } else {
                color(p.secondary_text)
            };
            let label = text_galley(ui, &row.label, &body(ui), text_color);
            let mut x = rect.center().x - label.size().x / 2.0;
            if let Some(s) = &row.shortcut {
                let font = egui::TextStyle::Small.resolve(ui.style());
                let hint = text_galley(ui, s, &font, color(p.secondary_text));
                let at = egui::pos2(
                    rect.right() - 12.0 - hint.size().x,
                    rect.center().y - hint.size().y / 2.0,
                );
                x = x.min(at.x - 8.0 - label.size().x);
                ui.painter().galley(at, hint, color(p.secondary_text));
            }
            let y = rect.center().y - label.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(x.max(rect.left() + 8.0), y), label, text_color);
        }
        response
    })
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
            let r = card(ui, m);
            focus_first(&r);
            if r.clicked()
                && let Some(target) = m.switch.target
            {
                out.push(PopoverAction::Toggle(target));
            }
            ui.add_space(GAP);
            for row in &m.actions {
                let r = if row.id == MenuId::KillSwitchOff {
                    kill_switch_row(ui, row)
                } else {
                    row_ui(ui, row, None, None, false)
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
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .animated(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for pr in &m.profiles {
                            let p = current(ui);
                            let marked = pr.dot != Dot::Off;
                            let badge = match (&pr.row.shortcut, pr.dot) {
                                (Some(s), _) => Some((s.as_str(), color(p.secondary_text))),
                                (None, Dot::Up) => Some((m.title, dot_color(p, pr.dot))),
                                (None, Dot::Busy | Dot::Off) => None,
                            };
                            let r = row_ui(ui, &pr.row, Some(dot_color(p, pr.dot)), badge, marked);
                            focus_first(&r);
                            if r.clicked() {
                                out.push(PopoverAction::Choose(pr.row.id));
                            }
                        }
                    });
            }
            ui.add_space(GAP);
            footer(ui, m, &mut out, &mut focus_first);
        });
    out
}

/// The footer line: a separator, then `Settings…` (the rest of the width), `View logs` and the
/// Quit icon button, [`FOOTER_H`] tall in all.
fn footer(
    ui: &mut Ui,
    m: &PopoverModel,
    out: &mut Vec<PopoverAction>,
    focus_first: &mut impl FnMut(&Response),
) {
    ui.allocate_ui(egui::vec2(ui.available_width(), FOOTER_H), |ui| {
        ui.set_min_height(FOOTER_H);
        theme::row_separator(ui);
        ui.add_space(11.0);
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let fixed: f32 = m
                .footer
                .iter()
                .map(|r| match r.id {
                    MenuId::Quit => METRICS.big_button_h + gap,
                    MenuId::Settings => gap,
                    _ => {
                        text_galley(ui, &r.label, &body(ui), Color32::WHITE)
                            .size()
                            .x
                            + 28.0
                            + gap
                    }
                })
                .sum();
            let grow = (ui.available_width() - fixed).max(80.0);
            for row in &m.footer {
                let r = match row.id {
                    MenuId::Quit => {
                        theme::power_button(ui, row.enabled, &row.label).on_hover_ui(|ui| {
                            quit_tip(ui, row);
                        })
                    }
                    MenuId::Settings => footer_button(ui, row, grow),
                    _ => {
                        let w = text_galley(ui, &row.label, &body(ui), Color32::WHITE)
                            .size()
                            .x
                            + 28.0;
                        footer_button(ui, row, w)
                    }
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
    let g = text_galley(ui, &tip, &body(ui), color(current(ui).text));
    ui.label(g);
}

/// The card switch (task 045 Q4 ruling, module docs): a full-width button; its response.
fn card_switch(ui: &mut Ui, m: &PopoverModel) -> Response {
    let enabled = m.switch.enabled;
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), METRICS.big_button_h),
            Sense::click(),
        );
        let on = m.switch.on;
        let visible = if on { DISCONNECT } else { CONNECT };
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
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    r + 2.0,
                    Stroke::new(2.0, color(p.accent)),
                    egui::StrokeKind::Outside,
                );
            }
            let font = FontId::new(body(ui).size, FontFamily::Name(theme::STRONG_FAMILY.into()));
            let g = text_galley(ui, visible, &font, color(ink));
            let at = rect.center() - g.size() / 2.0;
            ui.painter().galley(at, g, color(ink));
        }
        response
    })
    .inner
}

/// The card (module docs); returns the card switch's response.
fn card(ui: &mut Ui, m: &PopoverModel) -> Response {
    let p = current(ui);
    let (fill, border) =
        card_tint(p, m.icon).map_or((p.group_bg, p.separator), |t| (t.bg, t.border));
    theme::card(ui, fill, border, egui::Margin::same(16), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let inner = CARD_H - 34.0 + if m.fields.is_empty() { 0.0 } else { FIELDS_H };
        ui.set_min_height(inner);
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
        ui.add_space(10.0);
        if m.fields.is_empty() {
            ui.allocate_ui(egui::vec2(ui.available_width(), 20.0), |ui| {
                ui.set_min_height(20.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(&m.status).small().color(secondary))
                        .truncate(),
                );
            });
        } else {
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
        }
        ui.add_space(12.0);
        card_switch(ui, m)
    })
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::hotkey::Shortcut;
    use ocui_core::ipc::TunnelState;
    use ocui_core::popover::WIDTH;
    use ocui_core::profile::{Auth, ProfileId, ProfileName};
    use ocui_core::ui_model::{ProfileEntry, UiModel};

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
        // Quit: a button with no text inside.
        let quit = h.get_by_label("Quit");
        assert_eq!(quit.accesskit_node().role(), Role::Button);
        let q = quit.rect();
        assert!(
            !all.iter().any(|(_, _, _, r)| q.intersects(*r)),
            "text in Quit"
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
    /// takes the glyph from the icon family; the Quit tooltip reads `Quit ⌘Q`.
    #[test]
    fn app_glyphs_come_from_icon_family() {
        let (mut u, t) = ui_model(2);
        u.set_default(Some(pid(0)));
        let idle = of(&u, t);
        // (case, model, hovered label, the glyph the frame must draw)
        let cases: [(&str, PopoverModel, Option<&str>, char); 5] = [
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
            ("★ in the active row", connected_work(), None, '\u{2605}'),
            ("★ in the idle Default row", idle, Some("★ P00"), '\u{2605}'),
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
}
