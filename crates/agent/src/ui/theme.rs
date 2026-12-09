//! The theme of every Agent window (task 042; task 045: the redesign canvas): egui visuals from
//! `ocui_core::theme`'s palettes, the fonts and the type scale, the toggle switch, the card and
//! row helpers, and the icon font. egui only, no OS call; the platform module reads the macOS
//! appearance and the controller keeps the last one received.
//!
//! [`install`] runs once on a new window's context: it sets the fonts (Inter Regular first in
//! the proportional chain, Inter Semibold as the [`STRONG_FAMILY`] family, the icon font as its
//! own family outside the text chains, egui's default fonts after them), and edits the light
//! and dark styles in place: colours, radii, spacing and the text styles of
//! `ocui_core::theme::TYPE` (egui `Small` 13, `Body` and `Button` 15, `Heading` 22, `Monospace`
//! 13, and the named styles of [`TextSize`]). [`apply`] runs before each frame and selects the
//! style of the given appearance as an explicit preference, so egui-winit's own `system_theme`
//! (read only for `ThemePreference::System`) never decides it.

use std::sync::Arc;

use egui::{
    Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Response,
    RichText, Sense, Stroke, TextStyle, Theme, ThemePreference, Ui, Visuals, Widget, WidgetText,
};
use ocui_core::theme::{Appearance, METRICS, Palette, Rgb, TYPE, palette};

/// The icon font's family name.
pub const ICON_FAMILY: &str = "ocui-icons";
/// The semibold text family (task 045): Inter Semibold, then the proportional chain.
pub const STRONG_FAMILY: &str = "ocui-strong";

/// The icon font: a 7-glyph subset of `emoji-icon-font.ttf` (MIT; `assets/icons.txt`).
const ICON_FONT: &[u8] = include_bytes!("../../assets/icons.ttf");
/// Inter Regular, subset (OFL-1.1; `assets/inter.txt`, ADR 0019).
const INTER_REGULAR: &[u8] = include_bytes!("../../assets/inter-regular.ttf");
/// Inter Semibold, subset (OFL-1.1; `assets/inter.txt`, ADR 0019).
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/inter-semibold.ttf");
/// The font-data key of Inter Regular.
pub const INTER_REGULAR_KEY: &str = "inter-regular";
/// The font-data key of Inter Semibold.
pub const INTER_SEMIBOLD_KEY: &str = "inter-semibold";

/// The icons the windows draw (closed list), one code point each in the icon font.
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

/// The named text sizes beyond egui's own styles (closed list, task 045), each a
/// `TextStyle::Name` set by [`install`] from `TYPE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextSize {
    /// 12 pt semibold: capital section labels and badges.
    Caption,
    /// 14 pt: state lines, card lines, small buttons.
    Small,
    /// 16 pt semibold: the app name, the popover's state.
    Subtitle,
    /// 20 pt semibold: card values, the popover's Profile name.
    Value,
    /// 22 pt semibold: the Profile list's title.
    Title,
    /// 24 pt semibold: the detail pane's and the General section's titles.
    Display,
    /// 20 pt monospace: the uptime card's value.
    MonoValue,
}

impl TextSize {
    /// Every named size.
    pub const ALL: [Self; 7] = [
        Self::Caption,
        Self::Small,
        Self::Subtitle,
        Self::Value,
        Self::Title,
        Self::Display,
        Self::MonoValue,
    ];

    /// The style's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Caption => "ocui-caption",
            Self::Small => "ocui-small",
            Self::Subtitle => "ocui-subtitle",
            Self::Value => "ocui-value",
            Self::Title => "ocui-title",
            Self::Display => "ocui-display",
            Self::MonoValue => "ocui-mono-value",
        }
    }

    /// The egui text style.
    #[must_use]
    pub fn style(self) -> TextStyle {
        TextStyle::Name(self.name().into())
    }

    /// The font: its size from `TYPE` and its family.
    #[must_use]
    pub fn font(self) -> FontId {
        let strong = FontFamily::Name(STRONG_FAMILY.into());
        match self {
            Self::Caption => FontId::new(TYPE.caption, strong),
            Self::Small => FontId::proportional(TYPE.small),
            Self::Subtitle => FontId::new(TYPE.subtitle, strong),
            Self::Value => FontId::new(TYPE.value, strong),
            Self::Title => FontId::new(TYPE.title, strong),
            Self::Display => FontId::new(TYPE.display, strong),
            Self::MonoValue => FontId::monospace(TYPE.value),
        }
    }
}

/// `text` in the named size `size`.
#[must_use]
pub fn sized(text: impl Into<String>, size: TextSize) -> RichText {
    RichText::new(text).text_style(size.style())
}

/// `text` at body size in the semibold family.
#[must_use]
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(STRONG_FAMILY.into()))
}

/// `text` at the secondary size (13 pt) in the monospace face.
#[must_use]
pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace()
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
    v.code_bg_color = color(p.field_bg);
    v.selection.bg_fill = color(p.accent);
    v.selection.stroke = Stroke::new(1.0, color(p.accent_text));
    v.hyperlink_color = color(p.accent);
    v.error_fg_color = color(p.error);
    v.warn_fg_color = color(p.warn);
    v.weak_text_color = Some(color(p.secondary_text));
    v.override_text_color = None;
    v.window_corner_radius = CornerRadius::same(METRICS.card_radius);
    v.menu_corner_radius = radius;
    v.window_stroke = Stroke::new(1.0, color(p.separator));
    v.widgets.noninteractive.bg_fill = color(p.group_bg);
    v.widgets.noninteractive.weak_bg_fill = color(p.group_bg);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(p.separator));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, color(p.text));
    for (w, fill) in [
        (&mut v.widgets.inactive, p.button_bg),
        (&mut v.widgets.hovered, p.nav_selected_bg),
        (&mut v.widgets.active, p.row_selected_bg),
        (&mut v.widgets.open, p.nav_selected_bg),
    ] {
        w.bg_fill = color(fill);
        w.weak_bg_fill = color(fill);
        w.bg_stroke = Stroke::new(1.0, color(p.field_border));
        w.fg_stroke = Stroke::new(1.0, color(p.text));
        w.expansion = 0.0;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, color(p.row_selected_border));
    v.widgets.active.bg_stroke = Stroke::new(1.0, color(p.accent));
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

/// The text styles of `TYPE` (module docs).
fn text_styles() -> std::collections::BTreeMap<TextStyle, FontId> {
    let mut m = std::collections::BTreeMap::new();
    m.insert(TextStyle::Small, FontId::proportional(TYPE.secondary));
    m.insert(TextStyle::Body, FontId::proportional(TYPE.body));
    m.insert(TextStyle::Button, FontId::proportional(TYPE.body));
    m.insert(
        TextStyle::Heading,
        FontId::new(TYPE.title, FontFamily::Name(STRONG_FAMILY.into())),
    );
    m.insert(TextStyle::Monospace, FontId::monospace(TYPE.secondary));
    for s in TextSize::ALL {
        m.insert(s.style(), s.font());
    }
    m
}

/// The fonts (module docs): egui's defaults with Inter in front, the semibold family and the
/// icon family.
fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        INTER_REGULAR_KEY.into(),
        Arc::new(FontData::from_static(INTER_REGULAR)),
    );
    defs.font_data.insert(
        INTER_SEMIBOLD_KEY.into(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    defs.font_data.insert(
        ICON_FAMILY.into(),
        Arc::new(FontData::from_static(ICON_FONT)),
    );
    let proportional = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut text = vec![INTER_REGULAR_KEY.to_owned()];
    text.extend(proportional.iter().cloned());
    let mut strong = vec![INTER_SEMIBOLD_KEY.to_owned(), INTER_REGULAR_KEY.to_owned()];
    strong.extend(proportional);
    defs.families.insert(FontFamily::Proportional, text);
    defs.families
        .insert(FontFamily::Name(STRONG_FAMILY.into()), strong);
    defs.families.insert(
        FontFamily::Name(ICON_FAMILY.into()),
        vec![ICON_FAMILY.to_owned()],
    );
    defs
}

/// Sets the fonts and edits the light and dark styles of `ctx` in place (module docs).
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for (theme, appearance) in [
        (Theme::Light, Appearance::Light),
        (Theme::Dark, Appearance::Dark),
    ] {
        ctx.style_mut_of(theme, |s| {
            set_visuals(&mut s.visuals, palette(appearance));
            s.text_styles = text_styles();
            s.spacing.item_spacing = egui::vec2(8.0, METRICS.row_spacing);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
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

/// A card: a rounded frame in `fill` with a 1 point `border`, the canvas's 12 point radius and
/// `margin` inside.
pub fn card<R>(
    ui: &mut Ui,
    fill: Rgb,
    border: Rgb,
    margin: egui::Margin,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(color(fill))
        .stroke(Stroke::new(1.0, color(border)))
        .corner_radius(CornerRadius::same(METRICS.card_radius))
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A group of rows: a card in the palette's group colours with the rows' padding inside.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = current(ui);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the paddings are small whole numbers"
    )]
    let margin = egui::Margin::symmetric(METRICS.row_pad_x as i8, METRICS.row_pad_y as i8);
    card(ui, p.group_bg, p.separator, margin, add)
}

/// A capital section label (12 pt semibold, the palette's label colour) above a group.
pub fn section_label(ui: &mut Ui, text: &str) -> Response {
    let c = color(current(ui).label_text);
    ui.label(sized(text, TextSize::Caption).color(c))
}

/// A line between two rows of a group, the group's full width.
pub fn row_separator(ui: &mut Ui) {
    let c = color(current(ui).row_separator);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, c);
}

/// A row of a group: `label` on the left in the secondary colour, `add` on the right.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
    let c = color(current(ui).secondary_text);
    ui.horizontal(|ui| {
        let l = ui.label(RichText::new(label).color(c));
        let r = ui
            .with_layout(egui::Layout::right_to_left(egui::Align::Center), add)
            .inner;
        (l, r)
    })
    .inner
}

/// A status dot of `diameter` points in `c`, centred in its own square.
pub fn status_dot(ui: &mut Ui, c: Color32, diameter: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(diameter), Sense::hover());
    ui.painter().circle_filled(rect.center(), diameter / 2.0, c);
    r
}

/// The primary button: the accent fill and the accent text.
pub fn primary_button(ui: &Ui, text: &str) -> Button<'static> {
    let p = current(ui);
    Button::new(strong(text).color(color(p.accent_text)))
        .fill(color(p.accent))
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(0.0, METRICS.control_h))
}

/// The destructive button: the danger fill and text.
pub fn danger_button(ui: &Ui, text: &str) -> Button<'static> {
    let p = current(ui);
    Button::new(strong(text).color(color(p.danger_text)))
        .fill(color(p.danger_bg))
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(0.0, METRICS.control_h))
}

/// The destructive outline button: no fill, the danger border and text.
pub fn danger_outline_button(ui: &Ui, text: &str) -> Button<'static> {
    let p = current(ui);
    Button::new(RichText::new(text).color(color(p.danger_text)))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, color(p.danger_border)))
        .min_size(egui::vec2(0.0, 36.0))
}

/// A secondary button: the button fill, the field border and the text colour.
pub fn secondary_button(ui: &Ui, text: &str) -> Button<'static> {
    let p = current(ui);
    Button::new(RichText::new(text).color(color(p.text)))
        .fill(color(p.button_bg))
        .stroke(Stroke::new(1.0, color(p.field_border)))
        .min_size(egui::vec2(0.0, METRICS.control_h))
}

/// A full-width button with a dashed border, a plus sign and `text` (the canvas's `Add
/// profile`); its AccessKit node is a `Button` labelled `label`.
pub fn dashed_button(ui: &mut Ui, enabled: bool, text: &str, label: &str) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), METRICS.big_button_h),
            Sense::click(),
        );
        let label = label.to_owned();
        let on = ui.is_enabled();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, label.clone()));
        if ui.is_rect_visible(rect) {
            let p = current(ui);
            let painter = ui.painter();
            if response.hovered() || response.has_focus() {
                painter.rect_filled(
                    rect,
                    f32::from(METRICS.row_radius),
                    color(p.nav_selected_bg),
                );
            }
            let edge = Stroke::new(1.0, color(p.field_border));
            let r = rect.shrink(0.5);
            for (a, b) in [
                (r.left_top(), r.right_top()),
                (r.right_top(), r.right_bottom()),
                (r.right_bottom(), r.left_bottom()),
                (r.left_bottom(), r.left_top()),
            ] {
                painter.extend(egui::Shape::dashed_line(&[a, b], edge, 5.0, 4.0));
            }
            if response.has_focus() {
                painter.rect_stroke(
                    rect,
                    f32::from(METRICS.row_radius),
                    Stroke::new(2.0, color(p.accent)),
                    egui::StrokeKind::Inside,
                );
            }
            let text_c = if on {
                color(p.text)
            } else {
                color(p.secondary_text)
            };
            let galley = WidgetText::from(RichText::new(text).color(text_c)).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                rect.width() - 40.0,
                TextStyle::Button,
            );
            let total = galley.size().x + 22.0;
            let x0 = rect.center().x - total / 2.0;
            let cy = rect.center().y;
            let plus = Stroke::new(2.0, text_c);
            painter.line_segment([egui::pos2(x0, cy), egui::pos2(x0 + 12.0, cy)], plus);
            painter.line_segment(
                [
                    egui::pos2(x0 + 6.0, cy - 6.0),
                    egui::pos2(x0 + 6.0, cy + 6.0),
                ],
                plus,
            );
            let at = egui::pos2(x0 + 22.0, cy - galley.size().y / 2.0);
            painter.galley(at, galley, text_c);
        }
        response
    })
    .inner
}

/// The alpha of the focus ring's accent colour (task 045.01): a translucent halo, so the ring
/// reads apart from an accent-filled control.
pub const FOCUS_RING_ALPHA: f32 = 0.5;
/// The focus ring's width, in points (task 045.01).
pub const FOCUS_RING_W: f32 = 3.0;

/// The focus ring's stroke in palette `p` (task 045.01).
#[must_use]
pub fn focus_ring_stroke(p: &Palette) -> Stroke {
    Stroke::new(
        FOCUS_RING_W,
        color(p.accent).gamma_multiply(FOCUS_RING_ALPHA),
    )
}

/// Paints the one focus ring of a control at `rect` with corner radius `radius` (task 045.01):
/// [`focus_ring_stroke`] drawn outside `rect`, with no gap between the control and the ring.
pub fn focus_ring(painter: &egui::Painter, rect: egui::Rect, radius: f32, p: &Palette) {
    painter.rect_stroke(
        rect,
        radius,
        focus_ring_stroke(p),
        egui::StrokeKind::Outside,
    );
}

/// Paints the power symbol (a ring open at the top and a bar through the gap), 16 points across,
/// centred on `c`, in `ink` (the popover's Quit button).
pub fn paint_power(painter: &egui::Painter, c: egui::Pos2, ink: Stroke) {
    let radius = 7.0;
    let points: Vec<egui::Pos2> = (0..=24)
        .map(|i| {
            let a = (-60.0 + 300.0 * f32::from(u8::try_from(i).unwrap_or(0)) / 24.0 - 90.0)
                .to_radians();
            c + egui::vec2(a.cos() * radius, a.sin() * radius)
        })
        .collect();
    painter.add(egui::Shape::line(points, ink));
    painter.line_segment([c + egui::vec2(0.0, -9.0), c + egui::vec2(0.0, -1.0)], ink);
}

/// The app mark: a rounded accent square with a painted shield, `side` points square.
pub fn app_mark(ui: &mut Ui, side: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(side), Sense::hover());
    let p = current(ui);
    let painter = ui.painter();
    painter.rect_filled(rect, side / 4.0, color(p.accent));
    let c = rect.center();
    let s = side / 32.0;
    let shield = vec![
        c + egui::vec2(0.0, -8.0 * s),
        c + egui::vec2(6.5 * s, -5.5 * s),
        c + egui::vec2(6.5 * s, 0.5 * s),
        c + egui::vec2(0.0, 8.5 * s),
        c + egui::vec2(-6.5 * s, 0.5 * s),
        c + egui::vec2(-6.5 * s, -5.5 * s),
    ];
    painter.add(egui::Shape::closed_line(
        shield,
        Stroke::new(1.8 * s, color(p.accent_text)),
    ));
    r
}

/// A boolean as a toggle switch: one row, its label (and an optional hint line under it) on the
/// left and the switch on the right. A click (or Space / Enter with focus) flips it and marks
/// the response changed. Its AccessKit node is a `Switch` labelled with the visible label, whose
/// `toggled` is the on/off state. [`Toggle::bare`] draws the switch alone (task 045.03).
pub struct Toggle<'a> {
    on: &'a mut bool,
    label: &'a str,
    hint: Option<&'a str>,
    bare: bool,
}

impl<'a> Toggle<'a> {
    /// A toggle over `on` labelled `label`.
    pub const fn new(on: &'a mut bool, label: &'a str) -> Self {
        Self {
            on,
            label,
            hint: None,
            bare: false,
        }
    }

    /// A toggle over `on` that allocates and paints the switch only, with no label or hint
    /// text; its AccessKit node is still a `Switch` labelled `label` (task 045.03: the Profile
    /// form draws the label in its label column).
    pub const fn bare(on: &'a mut bool, label: &'a str) -> Self {
        Self {
            on,
            label,
            hint: None,
            bare: true,
        }
    }

    /// The same toggle with `hint` drawn under its label in the secondary colour.
    #[must_use]
    pub const fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }
}

impl Widget for Toggle<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        if self.bare {
            return bare_switch(ui, self.on, self.label);
        }
        let gap = ui.spacing().item_spacing.x * 2.0;
        let room = (ui.available_width() - METRICS.toggle_width - gap).max(0.0);
        let galley = WidgetText::from(self.label).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            room,
            TextStyle::Body,
        );
        let p = current(ui);
        let hint = self.hint.map(|h| {
            WidgetText::from(RichText::new(h).color(color(p.secondary_text))).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                room,
                TextStyle::Small,
            )
        });
        let text_h = galley.size().y + hint.as_ref().map_or(0.0, |h| h.size().y + 3.0);
        let height = text_h.max(METRICS.toggle_height);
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
            egui::WidgetInfo::selected(egui::Role::Switch, enabled, on, label.clone())
        });
        if ui.is_rect_visible(rect) {
            let top = rect.center().y - text_h / 2.0;
            let label_h = galley.size().y;
            ui.painter().galley(
                egui::pos2(rect.left(), top),
                galley,
                ui.visuals().text_color(),
            );
            if let Some(h) = hint {
                ui.painter().galley(
                    egui::pos2(rect.left(), top + label_h + 3.0),
                    h,
                    color(p.secondary_text),
                );
            }
            paint_switch(ui, rect, on, response.has_focus());
        }
        response
    }
}

/// The switch alone ([`Toggle::bare`]): `toggle_width` × `toggle_height`, flipped by a click.
fn bare_switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(
        egui::vec2(METRICS.toggle_width, METRICS.toggle_height),
        Sense::click(),
    );
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let state = *on;
    let enabled = ui.is_enabled();
    let label = label.to_owned();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, enabled, state, label.clone())
    });
    if ui.is_rect_visible(rect) {
        paint_switch(ui, rect, state, response.has_focus());
    }
    response
}

/// Paints the track and knob of a switch at the right end of `rect`, centred vertically.
fn paint_switch(ui: &Ui, rect: egui::Rect, on: bool, focused: bool) {
    let p = current(ui);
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
    if focused {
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
        METRICS.knob / 2.0,
        color(p.knob),
    );
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use ocui_core::theme::{DARK, LIGHT};

    use super::*;

    /// AC 5 (task 042, within one frame): after `apply(Dark)` the very next pass draws with
    /// the dark palette, even while the raw input says the system is light; the same
    /// appearance again writes nothing.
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

    /// §2 (task 042): every icon has a glyph in the icon family after `install`.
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

    /// AC1 (task 045): after `install`, both theme styles carry the type scale: `Body` and
    /// `Button` 15, `Small` 13, `Heading` 22, `Monospace` 13, each named size from `TYPE`;
    /// no style is under 12 points.
    #[test]
    fn install_sets_type_scale() {
        let mut h = Harness::builder()
            .with_context_setup(install)
            .build_ui(|ui| {
                ui.label("x");
            });
        h.run();
        for theme in [Theme::Light, Theme::Dark] {
            let style = h.ctx.style_of(theme);
            let size = |s: &TextStyle| style.text_styles.get(s).map(|f| f.size);
            assert_eq!(size(&TextStyle::Body), Some(15.0));
            assert_eq!(size(&TextStyle::Button), Some(15.0));
            assert_eq!(size(&TextStyle::Small), Some(13.0));
            assert_eq!(size(&TextStyle::Heading), Some(22.0));
            assert_eq!(size(&TextStyle::Monospace), Some(13.0));
            for (s, want) in [
                (TextSize::Caption, 12.0),
                (TextSize::Small, 14.0),
                (TextSize::Subtitle, 16.0),
                (TextSize::Value, 20.0),
                (TextSize::Title, 22.0),
                (TextSize::Display, 24.0),
                (TextSize::MonoValue, 20.0),
            ] {
                assert_eq!(size(&s.style()), Some(want), "{s:?}");
            }
            for f in style.text_styles.values() {
                assert!(f.size >= 12.0, "{f:?}");
            }
        }
    }

    /// §8 Known limit 1 (task 045): Inter is the first proportional font and the semibold
    /// family resolves; both draw Latin text.
    #[test]
    fn inter_installed() {
        let defs = fonts();
        assert_eq!(
            defs.families
                .get(&FontFamily::Proportional)
                .and_then(|v| v.first())
                .map(String::as_str),
            Some(INTER_REGULAR_KEY)
        );
        assert_eq!(
            defs.families
                .get(&FontFamily::Name(STRONG_FAMILY.into()))
                .map(|v| v[..2].to_vec()),
            Some(vec![
                INTER_SEMIBOLD_KEY.to_owned(),
                INTER_REGULAR_KEY.to_owned()
            ])
        );
        // egui's default chain stays behind Inter (fallback for glyphs outside the subset).
        assert!(defs.families[&FontFamily::Proportional].len() > 1);
        let mut h = Harness::builder()
            .with_context_setup(install)
            .build_ui(|ui| {
                ui.label("Aé…");
            });
        h.run();
        for f in [
            FontId::proportional(15.0),
            FontId::new(15.0, FontFamily::Name(STRONG_FAMILY.into())),
        ] {
            for c in ['A', 'é', '…', '·', '—'] {
                assert!(h.ctx.fonts_mut(|x| x.has_glyph(&f, c)), "{f:?} {c}");
            }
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

    /// §4c (task 045): a toggle is one row with the switch, an AccessKit `Switch` labelled with
    /// its text, exposing its state; a click and Space flip it; a disabled one doesn't; the
    /// track is 46×28.
    #[test]
    fn toggle_is_a_switch_row() {
        for on in [false, true] {
            let mut h = toggle_harness(on, true);
            let n = h.get_by_label("Kill switch");
            assert_eq!(n.accesskit_node().role(), Role::Switch);
            let want = if on { Toggled::True } else { Toggled::False };
            assert_eq!(n.accesskit_node().toggled(), Some(want));
            assert!(n.rect().width() >= METRICS.toggle_width + 20.0);
            assert!(n.rect().height() >= METRICS.toggle_height);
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
        assert!((METRICS.toggle_width - 46.0).abs() < f32::EPSILON);
        assert!((METRICS.toggle_height - 28.0).abs() < f32::EPSILON);
    }

    /// Task 045.03: `Toggle::bare` allocates the 46×28 switch only, paints no label text, and
    /// its AccessKit node is still a `Switch` labelled with its label, exposing its state; a
    /// click flips it; a disabled one doesn't.
    #[test]
    fn bare_toggle_is_the_switch_alone() {
        for (on, enabled) in [(false, true), (true, true), (true, false)] {
            let mut h = Harness::builder()
                .with_size(egui::vec2(300.0, 60.0))
                .with_context_setup(install)
                .build_ui_state(
                    |ui, t: &mut T| {
                        let mut on = t.on;
                        if ui
                            .add_enabled(t.enabled, Toggle::bare(&mut on, "Remember password"))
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
            let n = h.get_by_label("Remember password");
            assert_eq!(n.accesskit_node().role(), Role::Switch);
            let want = if on { Toggled::True } else { Toggled::False };
            assert_eq!(n.accesskit_node().toggled(), Some(want));
            assert_eq!(n.accesskit_node().is_disabled(), !enabled);
            assert!((n.rect().width() - METRICS.toggle_width).abs() < 0.5);
            assert!((n.rect().height() - METRICS.toggle_height).abs() < 0.5);
            assert!(
                crate::ui::render_tests::drawn_texts(&h).is_empty(),
                "a bare toggle paints no text"
            );
            n.click();
            h.run();
            let flipped = if enabled { !on } else { on };
            assert_eq!(h.state().on, flipped, "{on} {enabled}");
            assert_eq!(h.state().changed, u32::from(enabled));
        }
    }
}
