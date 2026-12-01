//! The menu-bar popover's egui view (task 043, ADR 0017): it draws an
//! `ocui_core::popover::PopoverModel` and returns what the user did. egui only, no OS call;
//! `ui::tray` owns the window and the open/close state.
//!
//! Layout, top to bottom: the card (the title as a switch, the status line or the connected
//! fields), the action rows and notes, the Profile rows in a list that scrolls past 8 rows,
//! the footer (`Settings…` ⌘,, `View logs`, `Quit` ⌘Q). Each row is one focusable button
//! whose AccessKit label is the menu item's label; the switch is a `CheckBox` labelled with the
//! title whose toggled state is the switch's. The first frame with nothing focused focuses the
//! switch when it is enabled, else the first enabled row; egui moves the focus with the arrow
//! keys and Tab and clicks with Space and Enter. Keys read here, by `popover::key_command`: Esc,
//! ⌘, and ⌘Q.

use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{
    Color32, FontFamily, FontId, Galley, Key, Modifiers, Response, Role, Sense, Stroke, TextFormat,
    Ui, WidgetInfo,
};
use ocui_core::popover::{
    CARD_H, FIELD_H, GAP, KeyCommand, NOTE_H, PAD, PopKey, PopoverModel, ROW_H, Row, key_command,
};
use ocui_core::ui_model::{CardField, Dot, IconKind, MenuId};

use super::theme::{self, ICON_FAMILY, Icon, color, current};

/// The popover window's title (the screen reader reads it; the window has no title bar).
pub const TITLE: &str = "OpenConnect UI";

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

/// The label of a card field.
const fn field_label(f: CardField) -> &'static str {
    match f {
        CardField::Profile => "Profile",
        CardField::Ip => "IP",
        CardField::Uptime => "Uptime",
    }
}

/// The colour of a Profile row's dot (`None`: no dot).
fn dot_color(ui: &Ui, dot: Dot) -> Option<Color32> {
    let p = current(ui);
    match dot {
        Dot::Off => None,
        Dot::Busy => Some(color(p.warn)),
        Dot::Up => Some(color(p.ok)),
    }
}

/// The card title's colour.
fn title_color(ui: &Ui, icon: IconKind) -> Color32 {
    let p = current(ui);
    match icon {
        IconKind::Error => color(p.error),
        IconKind::Connected => color(p.ok),
        IconKind::Disconnected | IconKind::Connecting | IconKind::Reconnecting => color(p.text),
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

/// `text` laid out in the body font, with `★` and `⌘` (closed list) taken from the icon
/// family: egui's text fonts have neither glyph (task 042 keeps the icon family out of the
/// text fallback chains).
fn text_galley(ui: &Ui, text: &str, color: Color32) -> Arc<Galley> {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let icons = FontId::new(body.size, FontFamily::Name(ICON_FAMILY.into()));
    let special = [Icon::Star.glyph(), Icon::Command.glyph()];
    let mut job = LayoutJob::default();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if special.contains(&c) {
            let fmt = |font_id| TextFormat {
                font_id,
                color,
                ..TextFormat::default()
            };
            job.append(&text[start..i], 0.0, fmt(body.clone()));
            job.append(&text[i..i + c.len_utf8()], 0.0, fmt(icons.clone()));
            start = i + c.len_utf8();
        }
    }
    job.append(
        &text[start..],
        0.0,
        TextFormat {
            font_id: body,
            color,
            ..TextFormat::default()
        },
    );
    ui.fonts_mut(|f| f.layout_job(job))
}

/// One row: a full-width button of height `ROW_H` with an optional dot on its left and an
/// optional shortcut on its right; disabled rows can't be focused or clicked.
fn row_ui(ui: &mut Ui, row: &Row, dot: Option<Color32>) -> Response {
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
            let visuals = ui.style().interact(&response);
            if response.hovered() || response.has_focus() {
                ui.painter()
                    .rect_filled(rect, 4.0, color(p.accent).gamma_multiply(0.18));
            }
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(1.0),
                    4.0,
                    Stroke::new(2.0, color(p.accent)),
                    egui::StrokeKind::Inside,
                );
            }
            let text_x = rect.left() + 22.0;
            if let Some(c) = dot {
                ui.painter()
                    .circle_filled(egui::pos2(rect.left() + 11.0, rect.center().y), 4.0, c);
            }
            let text_color = if enabled {
                visuals.text_color()
            } else {
                color(p.secondary_text)
            };
            let label = text_galley(ui, &row.label, text_color);
            let y = rect.center().y - label.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(text_x, y), label, text_color);
            if let Some(s) = &row.shortcut {
                let hint = text_galley(ui, s, color(p.secondary_text));
                let at = egui::pos2(
                    rect.right() - 8.0 - hint.size().x,
                    rect.center().y - hint.size().y / 2.0,
                );
                ui.painter().galley(at, hint, color(p.secondary_text));
            }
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
    let bg = color(current(ui).window_bg);
    egui::Frame::new()
        .fill(bg)
        .inner_margin(PAD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let r = card(ui, m);
            focus_first(&r);
            if r.changed()
                && let Some(target) = m.switch.target
            {
                out.push(PopoverAction::Toggle(target));
            }
            ui.add_space(GAP);
            for row in &m.actions {
                let r = row_ui(ui, row, None);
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
            ui.add_space(GAP);
            if !m.profiles.is_empty() {
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .animated(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for p in &m.profiles {
                            let r = row_ui(ui, &p.row, dot_color(ui, p.dot));
                            focus_first(&r);
                            if r.clicked() {
                                out.push(PopoverAction::Choose(p.row.id));
                            }
                        }
                    });
            }
            ui.add_space(GAP);
            for row in &m.footer {
                let r = row_ui(ui, row, None);
                focus_first(&r);
                if r.clicked() {
                    out.push(PopoverAction::Choose(row.id));
                }
            }
        });
    out
}

/// The card: the title as the switch (its response is returned), then the status line or the
/// connected fields.
fn card(ui: &mut Ui, m: &PopoverModel) -> Response {
    ui.allocate_ui(egui::vec2(ui.available_width(), 0.0), |ui| {
        theme::group(ui, |ui| {
            ui.set_min_height(CARD_H - 2.0 * theme_margin() + FIELD_H * rows(m.fields.len()));
            let mut on = m.switch.on;
            let r = ui
                .add_enabled_ui(m.switch.enabled, |ui| {
                    ui.visuals_mut().override_text_color = Some(title_color(ui, m.icon));
                    ui.add(theme::Toggle::new(&mut on, m.title))
                })
                .inner;
            ui.add_space(4.0);
            let secondary = color(current(ui).secondary_text);
            if m.fields.is_empty() {
                ui.add(
                    egui::Label::new(egui::RichText::new(&m.status).color(secondary)).truncate(),
                );
            }
            for (f, value) in &m.fields {
                ui.allocate_ui(egui::vec2(ui.available_width(), FIELD_H), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(field_label(*f)).color(secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(value)
                        });
                    });
                });
            }
            r
        })
    })
    .inner
}

/// The group's inner margin plus its 1 point border, per side.
fn theme_margin() -> f32 {
    ocui_core::theme::METRICS.group_margin + 1.0
}

#[allow(
    clippy::cast_precision_loss,
    reason = "field counts are tiny (≤ 3), exact in an f32"
)]
const fn rows(n: usize) -> f32 {
    n as f32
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

    /// Task 043 T20 (§13 a11y): each row is a button with today's label; the switch is a
    /// checkbox labelled with the title and toggled as the switch; a disabled row can't be
    /// clicked.
    #[test]
    fn rows_keep_labels_and_switch_exposes_state() {
        let m = connected_work();
        let h = harness(m.clone(), m.height());
        for label in ["Disconnect ★ P00", "P01", "Settings…", "View logs", "Quit"] {
            let n = h.get_by_label(label);
            assert_eq!(n.accesskit_node().role(), Role::Button, "{label}");
        }
        let sw = switch_node(&h, "Connected");
        assert_eq!(sw.accesskit_node().role(), Role::CheckBox);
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
        // `P01` is disabled: the next focusable row is the footer's first.
        assert_eq!(focused_label(&h), "Settings…");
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

    /// The switch: the one `CheckBox` (the status line can repeat the title's text).
    fn switch_node<'h>(h: &'h Harness<'_, State>, label: &'h str) -> egui_kittest::Node<'h> {
        let mut found = h
            .get_all_by_label(label)
            .filter(|n| n.accesskit_node().role() == Role::CheckBox);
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
}
