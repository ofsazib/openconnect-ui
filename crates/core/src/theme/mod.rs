//! The window theme (tasks 042, 045): the macOS appearance as the Agent last received it
//! ([`Appearance`], [`ThemeState`]), the colours of each appearance ([`Palette`], [`LIGHT`],
//! [`DARK`]: dark from the redesign canvas, light derived with the same roles), the text and
//! background roles the views draw ([`TextRole`], [`Surface`]) and the closed table of the pairs
//! they draw ([`TEXT_PAIRS`]), the WCAG contrast of two colours ([`contrast`]), the type scale
//! ([`TYPE`]), the card tint of each Connection state ([`card_tint`]) and the sizes the windows
//! draw with ([`METRICS`]). No egui, no OS call: the Agent's platform module reads the
//! appearance and its `ui::theme` turns these values into egui visuals.

use crate::ui_model::IconKind;

/// The macOS appearance (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    /// Light (also the value used when the appearance can't be read).
    #[default]
    Light,
    /// Dark.
    Dark,
}

/// The last appearance received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ThemeState {
    current: Appearance,
}

impl ThemeState {
    /// A state that starts at `current`.
    #[must_use]
    pub const fn new(current: Appearance) -> Self {
        Self { current }
    }

    /// The last appearance received.
    #[must_use]
    pub const fn current(&self) -> Appearance {
        self.current
    }

    /// An appearance arrived: `true` when it differs from the current one (re-theme), which it
    /// then replaces; `false` for the same appearance again (no-op).
    pub fn receive(&mut self, appearance: Appearance) -> bool {
        let changed = self.current != appearance;
        self.current = appearance;
        changed
    }
}

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// A card's tint: its fill and its border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tint {
    /// The fill.
    pub bg: Rgb,
    /// The border.
    pub border: Rgb,
}

/// The colours of one appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// The section pane's background.
    pub window_bg: Rgb,
    /// The sidebar's background.
    pub sidebar_bg: Rgb,
    /// A group of rows and a card.
    pub group_bg: Rgb,
    /// The popover's background (task 045).
    pub popover_bg: Rgb,
    /// A secondary button's fill (task 045).
    pub button_bg: Rgb,
    /// The selected sidebar section (task 045).
    pub nav_selected_bg: Rgb,
    /// The selected Profile row (task 045).
    pub row_selected_bg: Rgb,
    /// The selected Profile row's border (task 045).
    pub row_selected_border: Rgb,
    /// Group and card borders.
    pub separator: Rgb,
    /// The lines between the rows of a group (task 045).
    pub row_separator: Rgb,
    /// A text field's and a secondary button's border (task 045).
    pub field_border: Rgb,
    /// Text.
    pub text: Rgb,
    /// Notes and secondary text.
    pub secondary_text: Rgb,
    /// The 12 pt capital section labels (task 045).
    pub label_text: Rgb,
    /// An unselected sidebar section's name (task 045).
    pub nav_text: Rgb,
    /// The selected sidebar section's name (task 045).
    pub strong_text: Rgb,
    /// The selection, an on toggle and the primary button.
    pub accent: Rgb,
    /// Text on the accent.
    pub accent_text: Rgb,
    /// An off toggle's track.
    pub toggle_off: Rgb,
    /// A toggle's knob (task 045).
    pub knob: Rgb,
    /// A text field's background.
    pub field_bg: Rgb,
    /// Error text and the error dot.
    pub error: Rgb,
    /// Warning text, and the busy status dot (task 043).
    pub warn: Rgb,
    /// The connected status dot and its text (task 043).
    pub ok: Rgb,
    /// `In Keychain` (task 045).
    pub ok_text: Rgb,
    /// A destructive button's fill (task 045).
    pub danger_bg: Rgb,
    /// A destructive button's text (task 045).
    pub danger_text: Rgb,
    /// A destructive outline button's border (task 045).
    pub danger_border: Rgb,
    /// The status dot of a Profile that is not connected (task 045).
    pub dot_off: Rgb,
    /// The card while connected (task 045).
    pub tint_ok: Tint,
    /// The card while connecting or reconnecting (task 045).
    pub tint_busy: Tint,
    /// The card in error (task 045).
    pub tint_error: Tint,
}

/// The light palette (task 045: derived from the dark one, same roles).
pub const LIGHT: Palette = Palette {
    window_bg: Rgb(0xF6, 0xF7, 0xF9),
    sidebar_bg: Rgb(0xEC, 0xEE, 0xF1),
    group_bg: Rgb(0xFF, 0xFF, 0xFF),
    popover_bg: Rgb(0xF9, 0xFA, 0xFB),
    button_bg: Rgb(0xFF, 0xFF, 0xFF),
    nav_selected_bg: Rgb(0xDD, 0xE5, 0xF5),
    row_selected_bg: Rgb(0xE8, 0xF0, 0xFE),
    row_selected_border: Rgb(0x9D, 0xB8, 0xF0),
    separator: Rgb(0xD9, 0xDD, 0xE3),
    row_separator: Rgb(0xE6, 0xE9, 0xED),
    field_border: Rgb(0xC9, 0xCE, 0xD6),
    text: Rgb(0x16, 0x19, 0x1D),
    secondary_text: Rgb(0x5B, 0x63, 0x70),
    label_text: Rgb(0x5B, 0x63, 0x70),
    nav_text: Rgb(0x3C, 0x42, 0x4B),
    strong_text: Rgb(0x0B, 0x0D, 0x10),
    accent: Rgb(0x1F, 0x5F, 0xE0),
    accent_text: Rgb(0xFF, 0xFF, 0xFF),
    toggle_off: Rgb(0xC4, 0xC9, 0xD0),
    knob: Rgb(0xFF, 0xFF, 0xFF),
    field_bg: Rgb(0xFF, 0xFF, 0xFF),
    error: Rgb(0xA8, 0x23, 0x1A),
    warn: Rgb(0x5E, 0x42, 0x00),
    ok: Rgb(0x13, 0x7A, 0x3E),
    ok_text: Rgb(0x13, 0x7A, 0x3E),
    danger_bg: Rgb(0xFD, 0xEC, 0xEA),
    danger_text: Rgb(0xA8, 0x23, 0x1A),
    danger_border: Rgb(0xF2, 0xBD, 0xB8),
    dot_off: Rgb(0xA9, 0xAF, 0xB7),
    tint_ok: Tint {
        bg: Rgb(0xCF, 0xE9, 0xD8),
        border: Rgb(0xA9, 0xD6, 0xB9),
    },
    tint_busy: Tint {
        bg: Rgb(0xFF, 0xF3, 0xC4),
        border: Rgb(0xE9, 0xCF, 0x7F),
    },
    tint_error: Tint {
        bg: Rgb(0xFC, 0xE6, 0xE3),
        border: Rgb(0xEF, 0xB6, 0xAF),
    },
};

/// The dark palette (task 045: the redesign canvas's values; the accent darkened from
/// `#2B6CFF` so white body text on it reaches 4.5:1).
pub const DARK: Palette = Palette {
    window_bg: Rgb(0x11, 0x14, 0x18),
    sidebar_bg: Rgb(0x0D, 0x10, 0x13),
    group_bg: Rgb(0x15, 0x1A, 0x20),
    popover_bg: Rgb(0x14, 0x18, 0x1D),
    button_bg: Rgb(0x19, 0x1E, 0x25),
    nav_selected_bg: Rgb(0x1C, 0x22, 0x30),
    row_selected_bg: Rgb(0x1A, 0x21, 0x30),
    row_selected_border: Rgb(0x2F, 0x4A, 0x8A),
    separator: Rgb(0x23, 0x27, 0x2E),
    row_separator: Rgb(0x1F, 0x23, 0x2A),
    field_border: Rgb(0x2A, 0x2F, 0x37),
    text: Rgb(0xE6, 0xE8, 0xEB),
    secondary_text: Rgb(0x8B, 0x93, 0xA1),
    label_text: Rgb(0x8B, 0x93, 0xA1),
    nav_text: Rgb(0xB4, 0xBB, 0xC6),
    strong_text: Rgb(0xFF, 0xFF, 0xFF),
    accent: Rgb(0x25, 0x63, 0xEB),
    accent_text: Rgb(0xFF, 0xFF, 0xFF),
    toggle_off: Rgb(0x3A, 0x41, 0x4B),
    knob: Rgb(0xFF, 0xFF, 0xFF),
    field_bg: Rgb(0x0D, 0x10, 0x13),
    error: Rgb(0xFF, 0x6B, 0x6B),
    warn: Rgb(0xFF, 0xD6, 0x0A),
    ok: Rgb(0x3D, 0xDC, 0x84),
    ok_text: Rgb(0x9F, 0xD8, 0xB4),
    danger_bg: Rgb(0x2A, 0x12, 0x15),
    danger_text: Rgb(0xFF, 0x8A, 0x8A),
    danger_border: Rgb(0x3A, 0x22, 0x26),
    dot_off: Rgb(0x4B, 0x52, 0x5C),
    tint_ok: Tint {
        bg: Rgb(0x10, 0x26, 0x1B),
        border: Rgb(0x1D, 0x4A, 0x33),
    },
    tint_busy: Tint {
        bg: Rgb(0x30, 0x27, 0x0A),
        border: Rgb(0x54, 0x45, 0x1A),
    },
    tint_error: Tint {
        bg: Rgb(0x1F, 0x0B, 0x0E),
        border: Rgb(0x4A, 0x20, 0x26),
    },
};

/// The palette of `appearance`.
#[must_use]
pub const fn palette(appearance: Appearance) -> &'static Palette {
    match appearance {
        Appearance::Light => &LIGHT,
        Appearance::Dark => &DARK,
    }
}

/// A text colour role (closed list, task 045).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// [`Palette::text`].
    Text,
    /// [`Palette::secondary_text`].
    Secondary,
    /// [`Palette::label_text`].
    Label,
    /// [`Palette::nav_text`].
    Nav,
    /// [`Palette::strong_text`].
    Strong,
    /// [`Palette::ok`].
    Ok,
    /// [`Palette::ok_text`].
    OkText,
    /// [`Palette::warn`].
    Warn,
    /// [`Palette::error`].
    Error,
    /// [`Palette::danger_text`].
    DangerText,
    /// [`Palette::accent_text`].
    AccentText,
}

/// A background role text is drawn on (closed list, task 045).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// [`Palette::window_bg`].
    Window,
    /// [`Palette::sidebar_bg`].
    Sidebar,
    /// [`Palette::group_bg`].
    Group,
    /// [`Palette::field_bg`].
    Field,
    /// [`Palette::popover_bg`].
    Popover,
    /// [`Palette::button_bg`].
    Button,
    /// [`Palette::nav_selected_bg`].
    NavSelected,
    /// [`Palette::row_selected_bg`].
    RowSelected,
    /// [`Palette::accent`].
    Accent,
    /// [`Palette::danger_bg`].
    DangerBg,
    /// [`Palette::tint_ok`]'s fill.
    TintOk,
    /// [`Palette::tint_busy`]'s fill.
    TintBusy,
    /// [`Palette::tint_error`]'s fill.
    TintError,
}

impl Palette {
    /// The colour of `role`.
    #[must_use]
    pub const fn text_of(&self, role: TextRole) -> Rgb {
        match role {
            TextRole::Text => self.text,
            TextRole::Secondary => self.secondary_text,
            TextRole::Label => self.label_text,
            TextRole::Nav => self.nav_text,
            TextRole::Strong => self.strong_text,
            TextRole::Ok => self.ok,
            TextRole::OkText => self.ok_text,
            TextRole::Warn => self.warn,
            TextRole::Error => self.error,
            TextRole::DangerText => self.danger_text,
            TextRole::AccentText => self.accent_text,
        }
    }

    /// The colour of `surface`.
    #[must_use]
    pub const fn surface_of(&self, surface: Surface) -> Rgb {
        match surface {
            Surface::Window => self.window_bg,
            Surface::Sidebar => self.sidebar_bg,
            Surface::Group => self.group_bg,
            Surface::Field => self.field_bg,
            Surface::Popover => self.popover_bg,
            Surface::Button => self.button_bg,
            Surface::NavSelected => self.nav_selected_bg,
            Surface::RowSelected => self.row_selected_bg,
            Surface::Accent => self.accent,
            Surface::DangerBg => self.danger_bg,
            Surface::TintOk => self.tint_ok.bg,
            Surface::TintBusy => self.tint_busy.bg,
            Surface::TintError => self.tint_error.bg,
        }
    }
}

/// The text colours drawn on each background (closed table, task 045): each pair reaches
/// [`MIN_CONTRAST`] in both palettes (core test `text_pairs_meet_contrast`).
pub const TEXT_PAIRS: &[(TextRole, &[Surface])] = {
    use Surface::{
        Accent, Button, DangerBg, Field, Group, NavSelected, Popover, RowSelected, Sidebar,
        TintBusy, TintError, TintOk, Window,
    };
    const PLAIN: &[Surface] = &[
        Window,
        Sidebar,
        Group,
        Field,
        Popover,
        Button,
        NavSelected,
        RowSelected,
        TintOk,
        TintBusy,
        TintError,
    ];
    &[
        (TextRole::Text, PLAIN),
        (TextRole::Secondary, PLAIN),
        (TextRole::Label, &[Window, Group, Popover, Sidebar]),
        (TextRole::Nav, &[Sidebar, NavSelected]),
        (TextRole::Strong, &[NavSelected, Sidebar]),
        (
            TextRole::Ok,
            &[Window, Sidebar, Group, Popover, RowSelected, Button],
        ),
        (TextRole::OkText, &[Group, Window, Popover]),
        (
            TextRole::Warn,
            &[
                Window,
                Sidebar,
                Group,
                Popover,
                RowSelected,
                Button,
                TintBusy,
            ],
        ),
        (
            TextRole::Error,
            &[
                Window,
                Sidebar,
                Group,
                Field,
                Popover,
                RowSelected,
                TintError,
            ],
        ),
        (TextRole::DangerText, &[DangerBg, Window, Group, Popover]),
        (TextRole::AccentText, &[Accent]),
    ]
};

/// The least contrast of body text on its background (WCAG 2.x AA).
pub const MIN_CONTRAST: f64 = 4.5;
/// The least contrast of text at [`LARGE_TEXT`] points or more.
pub const MIN_CONTRAST_LARGE: f64 = 3.0;
/// The size from which text counts as large, in points.
pub const LARGE_TEXT: f32 = 24.0;

/// WCAG 2.x relative luminance of `c`.
#[must_use]
pub fn luminance(c: Rgb) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.0722f64.mul_add(lin(c.2), 0.2126f64.mul_add(lin(c.0), 0.7152 * lin(c.1)))
}

/// WCAG 2.x contrast ratio of `a` and `b` (1.0 to 21.0, either order).
#[must_use]
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The card's tint of each Connection state (closed table, task 045): `None` draws the card
/// in the group colours.
#[must_use]
pub const fn card_tint(p: &Palette, icon: IconKind) -> Option<Tint> {
    match icon {
        IconKind::Connected => Some(p.tint_ok),
        IconKind::Connecting | IconKind::Reconnecting => Some(p.tint_busy),
        IconKind::Error => Some(p.tint_error),
        IconKind::Disconnected => None,
    }
}

/// The surface under the card's text for `icon` ([`card_tint`]'s fill, else the group).
#[must_use]
pub const fn card_surface(icon: IconKind) -> Surface {
    match icon {
        IconKind::Connected => Surface::TintOk,
        IconKind::Connecting | IconKind::Reconnecting => Surface::TintBusy,
        IconKind::Error => Surface::TintError,
        IconKind::Disconnected => Surface::Group,
    }
}

/// The type scale, in points (task 045).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// Capital section labels and badges.
    pub caption: f32,
    /// Secondary text.
    pub secondary: f32,
    /// State lines, card lines and small buttons.
    pub small: f32,
    /// Body text.
    pub body: f32,
    /// The app name and the popover's state.
    pub subtitle: f32,
    /// Card values and the popover's Profile name.
    pub value: f32,
    /// The Profile list's title.
    pub title: f32,
    /// The detail pane's and the General section's titles.
    pub display: f32,
}

impl TypeScale {
    /// The eight sizes, smallest first.
    #[must_use]
    pub const fn all(&self) -> [f32; 8] {
        [
            self.caption,
            self.secondary,
            self.small,
            self.body,
            self.subtitle,
            self.value,
            self.title,
            self.display,
        ]
    }
}

/// The type scale every window draws with.
pub const TYPE: TypeScale = TypeScale {
    caption: 12.0,
    secondary: 13.0,
    small: 14.0,
    body: 15.0,
    subtitle: 16.0,
    value: 20.0,
    title: 22.0,
    display: 24.0,
};

/// Sizes, in egui points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// The corner radius of buttons and fields.
    pub corner_radius: u8,
    /// The corner radius of groups and cards (task 045).
    pub card_radius: u8,
    /// The corner radius of list rows (task 045).
    pub row_radius: u8,
    /// The inner margin of a card.
    pub group_margin: f32,
    /// A group row's horizontal padding (task 045).
    pub row_pad_x: f32,
    /// A group row's vertical padding (task 045).
    pub row_pad_y: f32,
    /// The space between rows and between groups.
    pub row_spacing: f32,
    /// The sidebar's width.
    pub sidebar_width: f32,
    /// The Profile list's width.
    pub list_width: f32,
    /// A toggle switch's width.
    pub toggle_width: f32,
    /// A toggle switch's height.
    pub toggle_height: f32,
    /// A toggle's knob diameter (task 045).
    pub knob: f32,
    /// A field's, a section button's and a header button's height (task 045).
    pub control_h: f32,
    /// A large button's height (task 045).
    pub big_button_h: f32,
    /// A status dot's diameter (task 045).
    pub dot: f32,
}

/// The sizes the windows use (task 045: the redesign canvas).
pub const METRICS: Metrics = Metrics {
    corner_radius: 9,
    card_radius: 12,
    row_radius: 10,
    group_margin: 16.0,
    row_pad_x: 18.0,
    row_pad_y: 14.0,
    row_spacing: 8.0,
    sidebar_width: 240.0,
    list_width: 340.0,
    toggle_width: 46.0,
    toggle_height: 28.0,
    knob: 22.0,
    control_h: 40.0,
    big_button_h: 44.0,
    dot: 10.0,
};

#[cfg(test)]
mod tests;
