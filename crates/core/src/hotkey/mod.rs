//! The global hotkey that toggles the Default Profile (task 024, FR-AUTO-004).
//!
//! [`Shortcut`] is one key of the closed list [`Key::ALL`] (77 keys, W3C code names) plus a
//! [`Modifiers`] set holding at least one of ⌃ ⌥ ⌘ (⇧ only as an extra), and not one of the
//! [`RESERVED`] app shortcuts. It is built only by [`Shortcut::new`] and [`Shortcut::parse`], so
//! no other value exists. Its canonical text (`Display`, the `settings.toml` form) is
//! `[ctrl+][alt+][shift+][cmd+]<Key>` in that order; [`Shortcut::parse`] accepts exactly that
//! text, at most 64 bytes.
//!
//! The recorder's input is a [`RecordInput`]; [`record`] turns it into a [`Recorded`]: the
//! shortcut, a [`Refusal`] with its text, or `Cancel` (Escape).
//!
//! [`rule`] holds the pure toggle rule, [`debounce`] the 500 ms press filter, [`port`] the
//! platform port ([`Hotkeys`]).

pub mod debounce;
pub mod port;
pub mod rule;

#[cfg(test)]
mod tests;

use std::fmt;

pub use debounce::{DEBOUNCE, Debounce};
pub use port::{HotkeyError, HotkeyStatus, Hotkeys};
pub use rule::{NothingReason, PolicyPhase, ToggleAction, ToggleInput, TunnelPhase, toggle};

/// The longest canonical text [`Shortcut::parse`] reads, in bytes.
pub const MAX_TEXT_BYTES: usize = 64;

macro_rules! keys {
    ($( $v:ident => $name:literal, $words:literal, $label:literal; )*) => {
        /// A key a shortcut may use (closed list of 77, named by their W3C `code` values).
        /// `Delete` is the forward-delete key (the key labelled delete on Mac keyboards is
        /// `Backspace`, which is not in the list).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Key {
            $(
                #[doc = $words]
                $v,
            )*
        }

        impl Key {
            /// Every key, in declaration order.
            pub const ALL: [Self; 77] = [$(Self::$v),*];

            /// The W3C code name (`KeyV`, `Digit1`, `F5`, `BracketLeft`, …).
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$v => $name,)*
                }
            }

            /// The key read out in words (`V`, `1`, `F5`, `Left Bracket`, `Forward Delete`).
            #[must_use]
            pub const fn words(self) -> &'static str {
                match self {
                    $(Self::$v => $words,)*
                }
            }

            /// The key's short label in a shortcut's text (`V`, `1`, `F5`, `[`, `Up`, `Fwd Del`);
            /// every character is in egui's bundled font.
            #[must_use]
            pub const fn label(self) -> &'static str {
                match self {
                    $(Self::$v => $label,)*
                }
            }
        }
    };
}

keys! {
    KeyA => "KeyA", "A", "A"; KeyB => "KeyB", "B", "B"; KeyC => "KeyC", "C", "C";
    KeyD => "KeyD", "D", "D"; KeyE => "KeyE", "E", "E"; KeyF => "KeyF", "F", "F";
    KeyG => "KeyG", "G", "G"; KeyH => "KeyH", "H", "H"; KeyI => "KeyI", "I", "I";
    KeyJ => "KeyJ", "J", "J"; KeyK => "KeyK", "K", "K"; KeyL => "KeyL", "L", "L";
    KeyM => "KeyM", "M", "M"; KeyN => "KeyN", "N", "N"; KeyO => "KeyO", "O", "O";
    KeyP => "KeyP", "P", "P"; KeyQ => "KeyQ", "Q", "Q"; KeyR => "KeyR", "R", "R";
    KeyS => "KeyS", "S", "S"; KeyT => "KeyT", "T", "T"; KeyU => "KeyU", "U", "U";
    KeyV => "KeyV", "V", "V"; KeyW => "KeyW", "W", "W"; KeyX => "KeyX", "X", "X";
    KeyY => "KeyY", "Y", "Y"; KeyZ => "KeyZ", "Z", "Z";
    Digit0 => "Digit0", "0", "0"; Digit1 => "Digit1", "1", "1"; Digit2 => "Digit2", "2", "2";
    Digit3 => "Digit3", "3", "3"; Digit4 => "Digit4", "4", "4"; Digit5 => "Digit5", "5", "5";
    Digit6 => "Digit6", "6", "6"; Digit7 => "Digit7", "7", "7"; Digit8 => "Digit8", "8", "8";
    Digit9 => "Digit9", "9", "9";
    F1 => "F1", "F1", "F1"; F2 => "F2", "F2", "F2"; F3 => "F3", "F3", "F3";
    F4 => "F4", "F4", "F4"; F5 => "F5", "F5", "F5"; F6 => "F6", "F6", "F6";
    F7 => "F7", "F7", "F7"; F8 => "F8", "F8", "F8"; F9 => "F9", "F9", "F9";
    F10 => "F10", "F10", "F10"; F11 => "F11", "F11", "F11"; F12 => "F12", "F12", "F12";
    F13 => "F13", "F13", "F13"; F14 => "F14", "F14", "F14"; F15 => "F15", "F15", "F15";
    F16 => "F16", "F16", "F16"; F17 => "F17", "F17", "F17"; F18 => "F18", "F18", "F18";
    F19 => "F19", "F19", "F19"; F20 => "F20", "F20", "F20";
    Minus => "Minus", "Minus", "-"; Equal => "Equal", "Equals", "=";
    BracketLeft => "BracketLeft", "Left Bracket", "[";
    BracketRight => "BracketRight", "Right Bracket", "]";
    Backslash => "Backslash", "Backslash", "\\"; Semicolon => "Semicolon", "Semicolon", ";";
    Quote => "Quote", "Quote", "'"; Comma => "Comma", "Comma", ",";
    Period => "Period", "Period", "."; Slash => "Slash", "Slash", "/";
    Backquote => "Backquote", "Grave Accent", "`";
    Space => "Space", "Space", "Space";
    ArrowUp => "ArrowUp", "Up Arrow", "Up"; ArrowDown => "ArrowDown", "Down Arrow", "Down";
    ArrowLeft => "ArrowLeft", "Left Arrow", "Left"; ArrowRight => "ArrowRight", "Right Arrow", "Right";
    Home => "Home", "Home", "Home"; End => "End", "End", "End";
    PageUp => "PageUp", "Page Up", "Page Up"; PageDown => "PageDown", "Page Down", "Page Down";
    Delete => "Delete", "Forward Delete", "Fwd Del";
}

impl Key {
    /// The key named `name` (exactly [`Key::as_str`]); `None` for every other string.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }
}

/// A set of modifier keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "four independent modifier keys"
)]
pub struct Modifiers {
    /// ⌃ Control.
    pub ctrl: bool,
    /// ⌥ Option.
    pub alt: bool,
    /// ⇧ Shift.
    pub shift: bool,
    /// ⌘ Command.
    pub cmd: bool,
}

/// The modifier tokens of the canonical text, in their order (closed list).
const MOD_TOKENS: [&str; 4] = ["ctrl", "alt", "shift", "cmd"];

impl Modifiers {
    /// A set from the four flags.
    #[must_use]
    #[allow(
        clippy::fn_params_excessive_bools,
        reason = "the four modifier keys, in their canonical order"
    )]
    pub const fn new(ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Self {
        Self {
            ctrl,
            alt,
            shift,
            cmd,
        }
    }

    const fn flags(self) -> [bool; 4] {
        [self.ctrl, self.alt, self.shift, self.cmd]
    }

    const fn with(mut self, i: usize) -> Self {
        match i {
            0 => self.ctrl = true,
            1 => self.alt = true,
            2 => self.shift = true,
            _ => self.cmd = true,
        }
        self
    }

    /// `true` when ⌃, ⌥ or ⌘ is held.
    #[must_use]
    pub const fn has_main(self) -> bool {
        self.ctrl || self.alt || self.cmd
    }

    /// Every one of the 16 sets.
    #[must_use]
    pub fn all() -> [Self; 16] {
        let mut out = [Self::default(); 16];
        for (n, slot) in out.iter_mut().enumerate() {
            *slot = Self::new(n & 1 != 0, n & 2 != 0, n & 4 != 0, n & 8 != 0);
        }
        out
    }
}

/// The app shortcuts a toggle shortcut may not take (closed list, task 024 D2a): an exclusive
/// registration would take them from every app.
pub const RESERVED: [(Modifiers, Key); 13] = [
    (Modifiers::new(false, false, false, true), Key::KeyQ),
    (Modifiers::new(false, false, false, true), Key::KeyW),
    (Modifiers::new(false, false, false, true), Key::KeyH),
    (Modifiers::new(false, true, false, true), Key::KeyH),
    (Modifiers::new(false, false, false, true), Key::KeyM),
    (Modifiers::new(false, false, false, true), Key::KeyA),
    (Modifiers::new(false, false, false, true), Key::KeyC),
    (Modifiers::new(false, false, false, true), Key::KeyV),
    (Modifiers::new(false, false, false, true), Key::KeyX),
    (Modifiers::new(false, false, false, true), Key::KeyZ),
    (Modifiers::new(false, false, true, true), Key::KeyZ),
    (Modifiers::new(false, false, false, true), Key::Space),
    (Modifiers::new(true, false, false, false), Key::Space),
];

/// Why a modifier set and key are not a shortcut (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShapeError {
    /// None of ⌃ ⌥ ⌘ (and no ⇧).
    #[error("no modifier")]
    NoModifier,
    /// ⇧ is the only modifier.
    #[error("shift is the only modifier")]
    OnlyShift,
    /// One of [`RESERVED`].
    #[error("a reserved app shortcut")]
    Reserved,
}

/// Why a text is not a canonical shortcut (closed list). Holds no part of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Longer than [`MAX_TEXT_BYTES`].
    #[error("longer than 64 bytes")]
    TooLong,
    /// The last token is not a [`Key`] name.
    #[error("unknown key")]
    UnknownKey,
    /// A token before the key is not a modifier name.
    #[error("unknown modifier")]
    UnknownModifier,
    /// The modifiers repeat or are out of the canonical order.
    #[error("not in canonical form")]
    NotCanonical,
    /// The parts are not a shortcut.
    #[error("{0}")]
    Shape(ShapeError),
}

/// A toggle shortcut (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shortcut {
    mods: Modifiers,
    key: Key,
}

impl Shortcut {
    /// `key` with `mods`.
    ///
    /// # Errors
    ///
    /// [`ShapeError`] when `mods` holds none of ⌃ ⌥ ⌘, or the pair is in [`RESERVED`].
    pub fn new(mods: Modifiers, key: Key) -> Result<Self, ShapeError> {
        if !mods.has_main() {
            return Err(if mods.shift {
                ShapeError::OnlyShift
            } else {
                ShapeError::NoModifier
            });
        }
        if RESERVED.contains(&(mods, key)) {
            return Err(ShapeError::Reserved);
        }
        Ok(Self { mods, key })
    }

    /// Reads the canonical text (see the module docs).
    ///
    /// # Errors
    ///
    /// [`ParseError`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(ParseError::TooLong);
        }
        let mut tokens: Vec<&str> = text.split('+').collect();
        let last = tokens.pop().unwrap_or_default();
        let key = Key::parse(last).ok_or(ParseError::UnknownKey)?;
        let mut mods = Modifiers::default();
        let mut next = 0;
        for t in tokens {
            let i = MOD_TOKENS
                .iter()
                .position(|m| *m == t)
                .ok_or(ParseError::UnknownModifier)?;
            if i < next {
                return Err(ParseError::NotCanonical);
            }
            next = i + 1;
            mods = mods.with(i);
        }
        Self::new(mods, key).map_err(ParseError::Shape)
    }

    /// The modifiers.
    #[must_use]
    pub const fn mods(self) -> Modifiers {
        self.mods
    }

    /// The key.
    #[must_use]
    pub const fn key(self) -> Key {
        self.key
    }

    /// Read out in words: `Control Option Shift Command <key words>` (only the held modifiers).
    #[must_use]
    pub fn words(self) -> String {
        let names = ["Control", "Option", "Shift", "Command"];
        let mut parts: Vec<&str> = names
            .into_iter()
            .zip(self.mods.flags())
            .filter_map(|(n, on)| on.then_some(n))
            .collect();
        parts.push(self.key.words());
        parts.join(" ")
    }

    /// The short text the Settings field shows: `Ctrl+Opt+Shift+Cmd+<key label>` (only the
    /// held modifiers). egui's bundled font has no ⌃ ⌥ ⇧ ⌘ glyphs, so the text uses words.
    #[must_use]
    pub fn label(self) -> String {
        let names = ["Ctrl", "Opt", "Shift", "Cmd"];
        let mut parts: Vec<&str> = names
            .into_iter()
            .zip(self.mods.flags())
            .filter_map(|(n, on)| on.then_some(n))
            .collect();
        parts.push(self.key.label());
        parts.join("+")
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, on) in MOD_TOKENS.into_iter().zip(self.mods.flags()) {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(self.key.as_str())
    }
}

/// One key press the recorder saw (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordInput {
    /// A key of [`Key::ALL`] with the modifiers held.
    Combo {
        /// The modifiers.
        mods: Modifiers,
        /// The key.
        key: Key,
    },
    /// A key outside [`Key::ALL`] (other than Escape and the modifier keys).
    Unsupported,
    /// Escape: ends the recording.
    Escape,
}

/// Why the recorder refused a press (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No modifier.
    NoModifier,
    /// ⇧ only.
    OnlyShift,
    /// One of [`RESERVED`].
    Reserved,
    /// A key outside [`Key::ALL`].
    UnsupportedKey,
    /// The registration call refused it (taken by another app).
    Unavailable,
}

/// `Shortcut unavailable — choose another`.
pub const UNAVAILABLE_TEXT: &str = "Shortcut unavailable — choose another";

impl Refusal {
    /// The message the recorder shows.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::NoModifier => "Add Command, Option or Control to the shortcut",
            Self::OnlyShift => "Shift alone is not enough — add Command, Option or Control",
            Self::Reserved => "Used by macOS — choose another",
            Self::UnsupportedKey => "This key can't be used in a shortcut",
            Self::Unavailable => UNAVAILABLE_TEXT,
        }
    }
}

/// What one recorder press gives (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// A shortcut to try.
    Accept(Shortcut),
    /// Refused, with the reason.
    Refuse(Refusal),
    /// Escape: recording ends.
    Cancel,
}

/// The recorder's rule for one press.
#[must_use]
pub fn record(input: RecordInput) -> Recorded {
    match input {
        RecordInput::Escape => Recorded::Cancel,
        RecordInput::Unsupported => Recorded::Refuse(Refusal::UnsupportedKey),
        RecordInput::Combo { mods, key } => match Shortcut::new(mods, key) {
            Ok(s) => Recorded::Accept(s),
            Err(ShapeError::NoModifier) => Recorded::Refuse(Refusal::NoModifier),
            Err(ShapeError::OnlyShift) => Recorded::Refuse(Refusal::OnlyShift),
            Err(ShapeError::Reserved) => Recorded::Refuse(Refusal::Reserved),
        },
    }
}
