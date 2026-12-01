//! The theme of the Settings window (task 042) and the popover (task 043): egui visuals from
//! `ocui_core::theme`'s palettes, the toggle switch, the inset row group and the icon font. egui only, no OS call; the platform
//! module reads the macOS appearance and the controller keeps the last one received.
//!
//! [`install`] runs once on a new window's context: it adds the icon font as its own family
//! (`ocui-icons`, outside the text fallback chains, so no text glyph changes) and edits the
//! current light and dark styles in place. [`apply`] runs before each frame and selects the
//! style of the given appearance as an explicit preference, so egui-winit's own
//! `system_theme` (read only for `ThemePreference::System`) never decides it.

use egui::{
    Color32, CornerRadius, FontData, FontFamily, FontInsert, FontPriority, InsertFontFamily,
    Response, RichText, Sense, Stroke, Theme, ThemePreference, Ui, Visuals, Widget, WidgetText,
};
use ocui_core::theme::{Appearance, METRICS, Palette, Rgb, palette};

/// The icon font's family name.
pub const ICON_FAMILY: &str = "ocui-icons";

/// The icon font: a 7-glyph subset of `emoji-icon-font.ttf` (MIT; `assets/icons.txt`).
const ICON_FONT: &[u8] = include_bytes!("../../assets/icons.ttf");

/// The icons the window draws (closed list), one code point each in the icon font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// The Profiles section.
    Profiles,
    /// The Trusted section.
    Trusted,
    /// The History section.
    History,
    /// The General section.
    General,
    /// A secret stored in the Keychain.
    Keychain,
    /// The Default Profile's mark `★` (task 043: egui's text fonts have no such glyph).
    Star,
    /// The Command key `⌘` (task 043).
    Command,
}

impl Icon {
    /// Every icon.
    pub const ALL: [Self; 7] = [
        Self::Profiles,
        Self::Trusted,
        Self::History,
        Self::General,
        Self::Keychain,
        Self::Star,
        Self::Command,
    ];

    /// The icon's code point in the icon font.
    #[must_use]
    pub const fn glyph(self) -> char {
        match self {
            Self::Profiles => '\u{1F464}',
            Self::Trusted => '\u{1F6E1}',
            Self::History => '\u{1F553}',
            Self::General => '\u{2699}',
            Self::Keychain => '\u{1F511}',
            Self::Star => '\u{2605}',
            Self::Command => '\u{2318}',
        }
    }
}

/// The icon as text in the icon font.
#[must_use]
pub fn icon(i: Icon) -> RichText {
    RichText::new(i.glyph().to_string()).family(FontFamily::Name(ICON_FAMILY.into()))
}

/// The egui colour of `c`.
#[must_use]
pub const fn color(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// The palette of the style `ui` draws with.
#[must_use]
pub fn current(ui: &Ui) -> &'static Palette {
    palette(if ui.visuals().dark_mode {
        Appearance::Dark
    } else {
        Appearance::Light
    })
}

/// Sets the palette's colours and `METRICS`' radii on `v` (the other fields are kept).
fn set_visuals(v: &mut Visuals, p: &Palette) {
    let radius = CornerRadius::same(METRICS.corner_radius);
    v.panel_fill = color(p.window_bg);
    v.window_fill = color(p.group_bg);
    v.extreme_bg_color = color(p.field_bg);
    v.text_edit_bg_color = Some(color(p.field_bg));
    v.faint_bg_color = color(p.sidebar_bg);
    v.selection.bg_fill = color(p.accent);
    v.selection.stroke = Stroke::new(1.0, color(p.accent_text));
    v.hyperlink_color = color(p.accent);
    v.error_fg_color = color(p.error);
    v.warn_fg_color = color(p.warn);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;
    v.window_stroke = Stroke::new(1.0, color(p.separator));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(p.separator));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, color(p.text));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, color(p.text));
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
    }
}

/// Adds the icon font and edits the light and dark styles of `ctx` in place (module docs).
pub fn install(ctx: &egui::Context) {
    ctx.add_font(FontInsert::new(
        ICON_FAMILY,
        FontData::from_static(ICON_FONT),
        vec![InsertFontFamily {
            family: FontFamily::Name(ICON_FAMILY.into()),
            priority: FontPriority::Highest,
        }],
    ));
    for (theme, appearance) in [
        (Theme::Light, Appearance::Light),
        (Theme::Dark, Appearance::Dark),
    ] {
        ctx.style_mut_of(theme, |s| {
            set_visuals(&mut s.visuals, palette(appearance));
            s.spacing.item_spacing.y = METRICS.row_spacing;
        });
    }
}

/// Selects the style of `appearance` for the next frames; `true` when it wrote (the context
/// had another preference), `false` for the same appearance again.
#[must_use]
pub fn apply(ctx: &egui::Context, appearance: Appearance) -> bool {
    let want = match appearance {
        Appearance::Light => ThemePreference::Light,
        Appearance::Dark => ThemePreference::Dark,
    };
    if ctx.options(|o| o.theme_preference) == want {
        return false;
    }
    ctx.set_theme(want);
    true
}

/// An inset group of rows: a rounded frame in the palette's group colour.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = current(ui);
    egui::Frame::new()
        .fill(color(p.group_bg))
        .stroke(Stroke::new(1.0, color(p.separator)))
        .corner_radius(CornerRadius::same(METRICS.corner_radius))
        .inner_margin(METRICS.group_margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A boolean as a toggle switch: one row, its label on the left and the switch on the right.
/// A click (or Space / Enter with focus) flips it and marks the response changed. Its AccessKit
/// node is a `CheckBox` labelled with the visible text, whose `toggled` is the on/off state.
pub struct Toggle<'a> {
    on: &'a mut bool,
    label: &'a str,
}

impl<'a> Toggle<'a> {
    /// A toggle over `on` labelled `label`.
    pub const fn new(on: &'a mut bool, label: &'a str) -> Self {
        Self { on, label }
    }
}

impl Widget for Toggle<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let gap = ui.spacing().item_spacing.x * 2.0;
        let room = (ui.available_width() - METRICS.toggle_width - gap).max(0.0);
        let galley = WidgetText::from(self.label).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            room,
            egui::TextStyle::Body,
        );
        let height = galley.size().y.max(METRICS.toggle_height);
        let width = ui
            .available_width()
            .max(galley.size().x + gap + METRICS.toggle_width);
        let (rect, mut response) =
            ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
        if response.clicked() {
            *self.on = !*self.on;
            response.mark_changed();
        }
        let on = *self.on;
        let enabled = ui.is_enabled();
        let label = self.label.to_owned();
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, label.clone())
        });
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            let text_pos = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
            ui.painter()
                .galley(text_pos, galley, ui.visuals().text_color());
            let track = egui::Rect::from_min_size(
                egui::pos2(
                    rect.right() - METRICS.toggle_width,
                    rect.center().y - METRICS.toggle_height / 2.0,
                ),
                egui::vec2(METRICS.toggle_width, METRICS.toggle_height),
            );
            let fill = if on {
                color(p.accent)
            } else {
                color(p.toggle_off)
            };
            let r = METRICS.toggle_height / 2.0;
            ui.painter().rect_filled(track, r, fill);
            if response.has_focus() {
                ui.painter().rect_stroke(
                    track.expand(2.0),
                    r + 2.0,
                    Stroke::new(2.0, color(p.accent)),
                    egui::StrokeKind::Outside,
                );
            }
            let knob_x = if on {
                track.right() - r
            } else {
                track.left() + r
            };
            ui.painter().circle_filled(
                egui::pos2(knob_x, track.center().y),
                r - 2.0,
                color(p.accent_text),
            );
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::theme::{DARK, LIGHT};

    use super::*;

    /// AC 5 (within one frame): after `apply(Dark)` the very next pass draws with the dark
    /// palette, even while the raw input says the system is light; the same appearance again
    /// writes nothing.
    #[test]
    fn apply_within_one_frame() {
        let mut h = Harness::builder()
            .with_context_setup(install)
            .build_ui(|ui| {
                ui.label("x");
            });
        assert!(apply(&h.ctx, Appearance::Light));
        h.run();
        assert_eq!(
            h.ctx.global_style().visuals.panel_fill,
            color(LIGHT.window_bg)
        );
        assert!(apply(&h.ctx, Appearance::Dark));
        h.input_mut().system_theme = Some(Theme::Light);
        h.step();
        let style = h.ctx.global_style();
        assert_eq!(style.visuals.panel_fill, color(DARK.window_bg));
        assert!(style.visuals.dark_mode);
        assert_eq!(h.ctx.theme(), Theme::Dark);
        assert!(!apply(&h.ctx, Appearance::Dark));
        assert!(apply(&h.ctx, Appearance::Light));
        h.step();
        assert_eq!(
            h.ctx.global_style().visuals.panel_fill,
            color(LIGHT.window_bg)
        );
    }

    /// §2: every icon has a glyph in the icon family after `install`.
    #[test]
    fn icons_have_glyphs() {
        let mut h = Harness::builder()
            .with_context_setup(install)
            .build_ui(|ui| {
                for i in Icon::ALL {
                    ui.label(icon(i));
                }
            });
        h.run();
        let font = egui::FontId::new(14.0, FontFamily::Name(ICON_FAMILY.into()));
        for i in Icon::ALL {
            assert!(h.ctx.fonts_mut(|f| f.has_glyph(&font, i.glyph())), "{i:?}");
        }
        // Text keeps its fonts: the icon family is not in the text fallback chain.
        let body = egui::FontId::proportional(14.0);
        assert!(h.ctx.fonts_mut(|f| f.has_glyph(&body, 'A')));
        assert!(!h.ctx.fonts_mut(|f| f.has_glyph(&body, '\u{1F6E1}')));
        // Task 043: ★ and ⌘ only through the icon family.
        for c in ['\u{2605}', '\u{2318}'] {
            assert!(!h.ctx.fonts_mut(|f| f.has_glyph(&body, c)), "{c}");
        }
    }

    struct T {
        on: bool,
        enabled: bool,
        changed: u32,
    }

    fn toggle_harness(on: bool, enabled: bool) -> Harness<'static, T> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(300.0, 60.0))
            .with_context_setup(install)
            .build_ui_state(
                |ui, t: &mut T| {
                    let mut on = t.on;
                    if ui
                        .add_enabled(t.enabled, Toggle::new(&mut on, "Kill switch"))
                        .changed()
                    {
                        t.on = on;
                        t.changed += 1;
                    }
                },
                T {
                    on,
                    enabled,
                    changed: 0,
                },
            );
        h.run();
        h
    }

    /// AC 3: a toggle is one row with the switch, labelled with its text, exposing its state;
    /// a click and Space flip it; a disabled one doesn't.
    #[test]
    fn toggle_is_a_switch_row() {
        for on in [false, true] {
            let mut h = toggle_harness(on, true);
            let n = h.get_by_label("Kill switch");
            assert_eq!(n.accesskit_node().role(), Role::CheckBox);
            let want = if on { Toggled::True } else { Toggled::False };
            assert_eq!(n.accesskit_node().toggled(), Some(want));
            assert!(n.rect().width() >= METRICS.toggle_width + 20.0);
            n.click();
            h.run();
            assert_eq!((h.state().on, h.state().changed), (!on, 1));
            h.get_by_label("Kill switch").focus();
            h.run();
            h.key_press(egui::Key::Space);
            h.run();
            assert_eq!((h.state().on, h.state().changed), (on, 2));
        }
        let mut h = toggle_harness(true, false);
        let n = h.get_by_label("Kill switch");
        assert!(n.accesskit_node().is_disabled());
        n.click();
        h.run();
        assert_eq!((h.state().on, h.state().changed), (true, 0));
    }
}
