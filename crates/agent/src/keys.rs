//! The toggle shortcut's key tables (task 024), OS-neutral: [`Key`] → the `keyboard-types`
//! [`Code`] that `global-hotkey` takes, and the recorder's input from a winit key event. The
//! `keyboard-types` types come through tray-icon's re-export (`tray_icon::menu::accelerator`);
//! no menu type is used (task 043).
//!
//! [`code_of`] and [`winit_code`] are exhaustive matches over [`Key`] (no wildcard arm), so a
//! new key fails to compile until it is placed. [`record_input`] turns a physical key into a
//! [`RecordInput`]: a code that [`winit_code`] gives for a [`Key`] → `Combo`; `Escape` →
//! `Escape`; a modifier key (closed list: Shift, Control, Alt and Super left and right, `Meta`,
//! `Hyper`, `CapsLock`, `Fn`, `FnLock`) → `None` (the recorder keeps waiting); every other key
//! → `Unsupported`.
//!
//! [`window_command`] (task 046) maps a key pressed in an Agent window to its window command:
//! exactly ⌘ with `q` → `Quit`, exactly ⌘ with `w` → `Close` (the character without modifiers,
//! either case, so the keyboard layout's Q and W); every other key or modifier set → `None`.

use ocui_core::hotkey::{Key, Modifiers, RecordInput};
use tray_icon::menu::accelerator::{Code, Modifiers as AccelMods};
use winit::keyboard::{Key as LogicalKey, KeyCode, ModifiersState, PhysicalKey};

/// A command a key gives in an Agent window (closed list, task 046).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    /// Close the window (its close button's message).
    Close,
    /// Quit through the popover's Quit path.
    Quit,
}

/// The command of the key `key` (without modifiers) pressed with `mods` held (module docs).
#[must_use]
pub fn window_command(key: &LogicalKey, mods: ModifiersState) -> Option<WindowCommand> {
    if mods != ModifiersState::SUPER {
        return None;
    }
    let LogicalKey::Character(c) = key else {
        return None;
    };
    match c.as_str() {
        "q" | "Q" => Some(WindowCommand::Quit),
        "w" | "W" => Some(WindowCommand::Close),
        _ => None,
    }
}

/// The `keyboard-types` code of `key`.
#[must_use]
pub const fn code_of(key: Key) -> Code {
    match key {
        Key::KeyA => Code::KeyA,
        Key::KeyB => Code::KeyB,
        Key::KeyC => Code::KeyC,
        Key::KeyD => Code::KeyD,
        Key::KeyE => Code::KeyE,
        Key::KeyF => Code::KeyF,
        Key::KeyG => Code::KeyG,
        Key::KeyH => Code::KeyH,
        Key::KeyI => Code::KeyI,
        Key::KeyJ => Code::KeyJ,
        Key::KeyK => Code::KeyK,
        Key::KeyL => Code::KeyL,
        Key::KeyM => Code::KeyM,
        Key::KeyN => Code::KeyN,
        Key::KeyO => Code::KeyO,
        Key::KeyP => Code::KeyP,
        Key::KeyQ => Code::KeyQ,
        Key::KeyR => Code::KeyR,
        Key::KeyS => Code::KeyS,
        Key::KeyT => Code::KeyT,
        Key::KeyU => Code::KeyU,
        Key::KeyV => Code::KeyV,
        Key::KeyW => Code::KeyW,
        Key::KeyX => Code::KeyX,
        Key::KeyY => Code::KeyY,
        Key::KeyZ => Code::KeyZ,
        Key::Digit0 => Code::Digit0,
        Key::Digit1 => Code::Digit1,
        Key::Digit2 => Code::Digit2,
        Key::Digit3 => Code::Digit3,
        Key::Digit4 => Code::Digit4,
        Key::Digit5 => Code::Digit5,
        Key::Digit6 => Code::Digit6,
        Key::Digit7 => Code::Digit7,
        Key::Digit8 => Code::Digit8,
        Key::Digit9 => Code::Digit9,
        Key::F1 => Code::F1,
        Key::F2 => Code::F2,
        Key::F3 => Code::F3,
        Key::F4 => Code::F4,
        Key::F5 => Code::F5,
        Key::F6 => Code::F6,
        Key::F7 => Code::F7,
        Key::F8 => Code::F8,
        Key::F9 => Code::F9,
        Key::F10 => Code::F10,
        Key::F11 => Code::F11,
        Key::F12 => Code::F12,
        Key::F13 => Code::F13,
        Key::F14 => Code::F14,
        Key::F15 => Code::F15,
        Key::F16 => Code::F16,
        Key::F17 => Code::F17,
        Key::F18 => Code::F18,
        Key::F19 => Code::F19,
        Key::F20 => Code::F20,
        Key::Minus => Code::Minus,
        Key::Equal => Code::Equal,
        Key::BracketLeft => Code::BracketLeft,
        Key::BracketRight => Code::BracketRight,
        Key::Backslash => Code::Backslash,
        Key::Semicolon => Code::Semicolon,
        Key::Quote => Code::Quote,
        Key::Comma => Code::Comma,
        Key::Period => Code::Period,
        Key::Slash => Code::Slash,
        Key::Backquote => Code::Backquote,
        Key::Space => Code::Space,
        Key::ArrowUp => Code::ArrowUp,
        Key::ArrowDown => Code::ArrowDown,
        Key::ArrowLeft => Code::ArrowLeft,
        Key::ArrowRight => Code::ArrowRight,
        Key::Home => Code::Home,
        Key::End => Code::End,
        Key::PageUp => Code::PageUp,
        Key::PageDown => Code::PageDown,
        Key::Delete => Code::Delete,
    }
}

/// The `keyboard-types` modifiers of `mods` (⌘ is `META`).
#[must_use]
pub fn accel_mods(mods: Modifiers) -> AccelMods {
    let mut out = AccelMods::empty();
    for (on, m) in [
        (mods.ctrl, AccelMods::CONTROL),
        (mods.alt, AccelMods::ALT),
        (mods.shift, AccelMods::SHIFT),
        (mods.cmd, AccelMods::META),
    ] {
        if on {
            out |= m;
        }
    }
    out
}

/// The winit code of `key`.
#[must_use]
pub const fn winit_code(key: Key) -> KeyCode {
    match key {
        Key::KeyA => KeyCode::KeyA,
        Key::KeyB => KeyCode::KeyB,
        Key::KeyC => KeyCode::KeyC,
        Key::KeyD => KeyCode::KeyD,
        Key::KeyE => KeyCode::KeyE,
        Key::KeyF => KeyCode::KeyF,
        Key::KeyG => KeyCode::KeyG,
        Key::KeyH => KeyCode::KeyH,
        Key::KeyI => KeyCode::KeyI,
        Key::KeyJ => KeyCode::KeyJ,
        Key::KeyK => KeyCode::KeyK,
        Key::KeyL => KeyCode::KeyL,
        Key::KeyM => KeyCode::KeyM,
        Key::KeyN => KeyCode::KeyN,
        Key::KeyO => KeyCode::KeyO,
        Key::KeyP => KeyCode::KeyP,
        Key::KeyQ => KeyCode::KeyQ,
        Key::KeyR => KeyCode::KeyR,
        Key::KeyS => KeyCode::KeyS,
        Key::KeyT => KeyCode::KeyT,
        Key::KeyU => KeyCode::KeyU,
        Key::KeyV => KeyCode::KeyV,
        Key::KeyW => KeyCode::KeyW,
        Key::KeyX => KeyCode::KeyX,
        Key::KeyY => KeyCode::KeyY,
        Key::KeyZ => KeyCode::KeyZ,
        Key::Digit0 => KeyCode::Digit0,
        Key::Digit1 => KeyCode::Digit1,
        Key::Digit2 => KeyCode::Digit2,
        Key::Digit3 => KeyCode::Digit3,
        Key::Digit4 => KeyCode::Digit4,
        Key::Digit5 => KeyCode::Digit5,
        Key::Digit6 => KeyCode::Digit6,
        Key::Digit7 => KeyCode::Digit7,
        Key::Digit8 => KeyCode::Digit8,
        Key::Digit9 => KeyCode::Digit9,
        Key::F1 => KeyCode::F1,
        Key::F2 => KeyCode::F2,
        Key::F3 => KeyCode::F3,
        Key::F4 => KeyCode::F4,
        Key::F5 => KeyCode::F5,
        Key::F6 => KeyCode::F6,
        Key::F7 => KeyCode::F7,
        Key::F8 => KeyCode::F8,
        Key::F9 => KeyCode::F9,
        Key::F10 => KeyCode::F10,
        Key::F11 => KeyCode::F11,
        Key::F12 => KeyCode::F12,
        Key::F13 => KeyCode::F13,
        Key::F14 => KeyCode::F14,
        Key::F15 => KeyCode::F15,
        Key::F16 => KeyCode::F16,
        Key::F17 => KeyCode::F17,
        Key::F18 => KeyCode::F18,
        Key::F19 => KeyCode::F19,
        Key::F20 => KeyCode::F20,
        Key::Minus => KeyCode::Minus,
        Key::Equal => KeyCode::Equal,
        Key::BracketLeft => KeyCode::BracketLeft,
        Key::BracketRight => KeyCode::BracketRight,
        Key::Backslash => KeyCode::Backslash,
        Key::Semicolon => KeyCode::Semicolon,
        Key::Quote => KeyCode::Quote,
        Key::Comma => KeyCode::Comma,
        Key::Period => KeyCode::Period,
        Key::Slash => KeyCode::Slash,
        Key::Backquote => KeyCode::Backquote,
        Key::Space => KeyCode::Space,
        Key::ArrowUp => KeyCode::ArrowUp,
        Key::ArrowDown => KeyCode::ArrowDown,
        Key::ArrowLeft => KeyCode::ArrowLeft,
        Key::ArrowRight => KeyCode::ArrowRight,
        Key::Home => KeyCode::Home,
        Key::End => KeyCode::End,
        Key::PageUp => KeyCode::PageUp,
        Key::PageDown => KeyCode::PageDown,
        Key::Delete => KeyCode::Delete,
    }
}

/// The recorder's modifiers from winit's.
#[must_use]
pub fn mods_of(state: ModifiersState) -> Modifiers {
    Modifiers::new(
        state.control_key(),
        state.alt_key(),
        state.shift_key(),
        state.super_key(),
    )
}

/// The recorder's input for a pressed physical key with `state` held (module docs).
#[must_use]
pub fn record_input(physical: PhysicalKey, state: ModifiersState) -> Option<RecordInput> {
    let PhysicalKey::Code(code) = physical else {
        return Some(RecordInput::Unsupported);
    };
    match code {
        KeyCode::Escape => Some(RecordInput::Escape),
        KeyCode::ShiftLeft
        | KeyCode::ShiftRight
        | KeyCode::ControlLeft
        | KeyCode::ControlRight
        | KeyCode::AltLeft
        | KeyCode::AltRight
        | KeyCode::SuperLeft
        | KeyCode::SuperRight
        | KeyCode::Meta
        | KeyCode::Hyper
        | KeyCode::CapsLock
        | KeyCode::Fn
        | KeyCode::FnLock => None,
        _ => Some(
            Key::ALL
                .into_iter()
                .find(|k| winit_code(*k) == code)
                .map_or(RecordInput::Unsupported, |key| RecordInput::Combo {
                    mods: mods_of(state),
                    key,
                }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocui_core::hotkey::Shortcut;

    /// Task 046 T36 (G2): only ⌘Q and ⌘W are window commands; other modifiers, keys and named
    /// keys (one defined here) give none.
    #[test]
    fn window_command_table() {
        use winit::keyboard::NamedKey;
        let ch = |s: &str| LogicalKey::Character(s.into());
        let cmd = ModifiersState::SUPER;
        for (key, mods, want) in [
            (ch("q"), cmd, Some(WindowCommand::Quit)),
            (ch("Q"), cmd, Some(WindowCommand::Quit)),
            (ch("w"), cmd, Some(WindowCommand::Close)),
            (ch("W"), cmd, Some(WindowCommand::Close)),
            (ch("q"), cmd | ModifiersState::SHIFT, None),
            (ch("q"), cmd | ModifiersState::ALT, None),
            (ch("q"), ModifiersState::CONTROL, None),
            (ch("q"), ModifiersState::empty(), None),
            (ch("w"), cmd | ModifiersState::CONTROL, None),
            (ch("e"), cmd, None),
            (ch("qq"), cmd, None),
            (LogicalKey::Named(NamedKey::Escape), cmd, None),
            (LogicalKey::Dead(Some('q')), cmd, None),
        ] {
            assert_eq!(window_command(&key, mods), want, "{key:?} {mods:?}");
        }
    }

    /// T8 (G4): the winit table, the modifier keys and the refusing default.
    #[test]
    fn record_input_table() {
        let state = ModifiersState::CONTROL | ModifiersState::SUPER;
        for k in Key::ALL {
            assert_eq!(format!("{:?}", winit_code(k)), k.as_str());
            assert_eq!(
                record_input(PhysicalKey::Code(winit_code(k)), state),
                Some(RecordInput::Combo {
                    mods: Modifiers::new(true, false, false, true),
                    key: k
                })
            );
        }
        assert_eq!(
            record_input(PhysicalKey::Code(KeyCode::Escape), state),
            Some(RecordInput::Escape)
        );
        for m in [
            KeyCode::ShiftLeft,
            KeyCode::ShiftRight,
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::AltLeft,
            KeyCode::AltRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
            KeyCode::Meta,
            KeyCode::Hyper,
            KeyCode::CapsLock,
            KeyCode::Fn,
            KeyCode::FnLock,
        ] {
            assert_eq!(record_input(PhysicalKey::Code(m), state), None, "{m:?}");
        }
        for other in [
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Backspace,
            KeyCode::NumpadAdd,
            KeyCode::MediaPlayPause,
            KeyCode::AudioVolumeUp,
            KeyCode::F21,
            KeyCode::IntlBackslash,
        ] {
            assert_eq!(
                record_input(PhysicalKey::Code(other), state),
                Some(RecordInput::Unsupported),
                "{other:?}"
            );
        }
        assert_eq!(
            record_input(
                PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Unidentified),
                state
            ),
            Some(RecordInput::Unsupported)
        );
        for (st, want) in [
            (
                ModifiersState::CONTROL,
                Modifiers::new(true, false, false, false),
            ),
            (
                ModifiersState::ALT,
                Modifiers::new(false, true, false, false),
            ),
            (
                ModifiersState::SHIFT,
                Modifiers::new(false, false, true, false),
            ),
            (
                ModifiersState::SUPER,
                Modifiers::new(false, false, false, true),
            ),
            (ModifiersState::empty(), Modifiers::default()),
        ] {
            assert_eq!(mods_of(st), want);
        }
    }

    /// T9: the `keyboard-types` table and the modifiers (task 043: no menu accelerator).
    #[test]
    fn code_and_modifiers() {
        for k in Key::ALL {
            assert_eq!(code_of(k).to_string(), k.as_str());
        }
        let s = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
        assert_eq!(
            accel_mods(s.mods()),
            AccelMods::CONTROL | AccelMods::ALT | AccelMods::META
        );
        assert_eq!(code_of(s.key()), Code::KeyV);
        let s = Shortcut::parse("shift+cmd+F5").unwrap();
        assert_eq!(accel_mods(s.mods()), AccelMods::SHIFT | AccelMods::META);
        assert_eq!(code_of(s.key()), Code::F5);
    }
}
