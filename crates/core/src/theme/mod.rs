//! The window theme (task 042): the macOS appearance as the Agent last received it
//! ([`Appearance`], [`ThemeState`]), the colours of each appearance ([`Palette`], [`LIGHT`],
//! [`DARK`]) and the sizes the Settings window draws with ([`METRICS`]). No egui, no OS call:
//! the Agent's platform module reads the appearance and its `ui::theme` turns these values into
//! egui visuals.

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

/// The colours of one appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// The section pane's background.
    pub window_bg: Rgb,
    /// The sidebar's background.
    pub sidebar_bg: Rgb,
    /// A group of rows.
    pub group_bg: Rgb,
    /// Group borders and row separators.
    pub separator: Rgb,
    /// Text.
    pub text: Rgb,
    /// Notes and secondary text.
    pub secondary_text: Rgb,
    /// The selection and an on toggle.
    pub accent: Rgb,
    /// Text on the accent.
    pub accent_text: Rgb,
    /// An off toggle's track.
    pub toggle_off: Rgb,
    /// A text field's background.
    pub field_bg: Rgb,
    /// Error text.
    pub error: Rgb,
    /// Warning text, and the busy status dot (task 043).
    pub warn: Rgb,
    /// The connected status dot (task 043).
    pub ok: Rgb,
}

/// The light palette.
pub const LIGHT: Palette = Palette {
    window_bg: Rgb(0xF5, 0xF5, 0xF7),
    sidebar_bg: Rgb(0xE8, 0xE8, 0xEA),
    group_bg: Rgb(0xFF, 0xFF, 0xFF),
    separator: Rgb(0xD9, 0xD9, 0xDE),
    text: Rgb(0x1D, 0x1D, 0x1F),
    secondary_text: Rgb(0x6E, 0x6E, 0x73),
    accent: Rgb(0x00, 0x64, 0xD2),
    accent_text: Rgb(0xFF, 0xFF, 0xFF),
    toggle_off: Rgb(0xD1, 0xD1, 0xD6),
    field_bg: Rgb(0xFF, 0xFF, 0xFF),
    error: Rgb(0xC4, 0x1E, 0x14),
    warn: Rgb(0x9A, 0x58, 0x00),
    ok: Rgb(0x24, 0x8A, 0x3D),
};

/// The dark palette.
pub const DARK: Palette = Palette {
    window_bg: Rgb(0x1E, 0x1E, 0x20),
    sidebar_bg: Rgb(0x2A, 0x2A, 0x2D),
    group_bg: Rgb(0x2C, 0x2C, 0x2E),
    separator: Rgb(0x3A, 0x3A, 0x3C),
    text: Rgb(0xF5, 0xF5, 0xF7),
    secondary_text: Rgb(0x98, 0x98, 0x9D),
    accent: Rgb(0x0A, 0x60, 0xD0),
    accent_text: Rgb(0xFF, 0xFF, 0xFF),
    toggle_off: Rgb(0x48, 0x48, 0x4A),
    field_bg: Rgb(0x1C, 0x1C, 0x1E),
    error: Rgb(0xFF, 0x6B, 0x60),
    warn: Rgb(0xFF, 0xD6, 0x0A),
    ok: Rgb(0x30, 0xD1, 0x58),
};

/// The palette of `appearance`.
#[must_use]
pub const fn palette(appearance: Appearance) -> &'static Palette {
    match appearance {
        Appearance::Light => &LIGHT,
        Appearance::Dark => &DARK,
    }
}

/// Sizes, in egui points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// The corner radius of groups, buttons and fields.
    pub corner_radius: u8,
    /// The inner margin of a group.
    pub group_margin: f32,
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
}

/// The sizes the Settings window uses.
pub const METRICS: Metrics = Metrics {
    corner_radius: 6,
    group_margin: 10.0,
    row_spacing: 6.0,
    sidebar_width: 140.0,
    list_width: 170.0,
    toggle_width: 32.0,
    toggle_height: 18.0,
};

#[cfg(test)]
mod tests;
