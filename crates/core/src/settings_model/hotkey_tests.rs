//! Task 024 T19, T20 (and plan fix PF4): the Settings window's `Toggle VPN shortcut` recorder.

use super::hotkey::{EMPTY_TEXT, HotkeyMsg, HotkeySection, Op, RECORDING_TEXT};
use super::*;
use crate::hotkey::{
    HotkeyError, HotkeyStatus, Key, Modifiers, RecordInput, Shortcut, UNAVAILABLE_TEXT,
};
use crate::settings::{AppSettings, SettingsLoadError};

fn hk(text: &str) -> Shortcut {
    Shortcut::parse(text).unwrap()
}

fn combo(text: &str) -> RecordInput {
    let s = hk(text);
    RecordInput::Combo {
        mods: s.mods(),
        key: s.key(),
    }
}

fn snap(stored: Option<Shortcut>, read_only: bool) -> AppSnapshot {
    AppSnapshot::of(
        AppSettings::default().with_hotkey(stored),
        read_only.then_some(SettingsLoadError::Syntax),
    )
}

fn section(stored: Option<Shortcut>) -> HotkeySection {
    let mut s = HotkeySection::default();
    s.on_snapshot(snap(stored, false));
    s
}

fn app_job(fx: &[SettingsEffect]) -> Option<(AppSeq, Option<Shortcut>)> {
    fx.iter().find_map(|e| match e {
        SettingsEffect::App(AppJob::SetHotkey { seq, shortcut }) => Some((*seq, *shortcut)),
        _ => None,
    })
}

fn answer(s: &mut HotkeySection, seq: AppSeq, stored: Option<Shortcut>) {
    let mut a = snap(stored, false);
    a.answered = Some(seq);
    s.on_snapshot(a);
}

/// T19: the recorder's flow and texts.
#[test]
fn recorder() {
    let s1 = hk("ctrl+alt+cmd+KeyV");
    let mut s = section(None);
    assert_eq!(s.view().field, EMPTY_TEXT);
    assert!(s.view().record_enabled);
    assert!(!s.view().clear_enabled);
    // A key while not recording does nothing.
    assert!(
        s.update(HotkeyMsg::Key(combo("ctrl+alt+cmd+KeyV")))
            .is_empty()
    );
    assert!(s.update(HotkeyMsg::Record).is_empty());
    assert!(s.recording());
    assert_eq!(s.view().field, RECORDING_TEXT);
    // Refusals keep recording, with their texts.
    let none = RecordInput::Combo {
        mods: Modifiers::default(),
        key: Key::KeyV,
    };
    let shift = RecordInput::Combo {
        mods: Modifiers::new(false, false, true, false),
        key: Key::KeyV,
    };
    let reserved = RecordInput::Combo {
        mods: Modifiers::new(false, false, false, true),
        key: Key::KeyQ,
    };
    for (input, text) in [
        (none, "Add Command, Option or Control to the shortcut"),
        (
            shift,
            "Shift alone is not enough — add Command, Option or Control",
        ),
        (reserved, "Used by macOS — choose another"),
        (
            RecordInput::Unsupported,
            "This key can't be used in a shortcut",
        ),
    ] {
        assert!(s.update(HotkeyMsg::Key(input)).is_empty(), "{input:?}");
        assert!(s.recording());
        assert_eq!(s.view().message.as_deref(), Some(text));
    }
    // A valid shape → the probe.
    let fx = s.update(HotkeyMsg::Key(combo("ctrl+alt+cmd+KeyV")));
    assert!(matches!(fx.as_slice(), [SettingsEffect::TryHotkey(x)] if *x == s1));
    assert_eq!(s.view().message, None);
    // A taken one → the message; recording goes on.
    assert!(
        s.update(HotkeyMsg::Tried(s1, Err(HotkeyError::Unavailable)))
            .is_empty()
    );
    assert!(s.recording());
    assert_eq!(s.view().message.as_deref(), Some(UNAVAILABLE_TEXT));
    // A late answer for it is ignored now.
    assert!(s.update(HotkeyMsg::Tried(s1, Ok(()))).is_empty());
    assert!(s.recording());
    // Try again: Ok → saved, recording ends.
    s.update(HotkeyMsg::Key(combo("ctrl+alt+cmd+KeyV")));
    let fx = s.update(HotkeyMsg::Tried(s1, Ok(())));
    let (seq, saved) = app_job(&fx).unwrap();
    assert_eq!(saved, Some(s1));
    assert!(!s.recording());
    // While the job runs, Record and Clear are off.
    assert!(!s.view().record_enabled);
    answer(&mut s, seq, Some(s1));
    let v = s.view();
    assert_eq!(v.field, "Ctrl+Opt+Cmd+V");
    assert_eq!(
        v.accessible_value.as_deref(),
        Some("Control Option Command V")
    );
    assert!(v.clear_enabled);
    // Escape cancels.
    s.update(HotkeyMsg::Record);
    s.update(HotkeyMsg::Key(none));
    assert!(s.update(HotkeyMsg::Key(RecordInput::Escape)).is_empty());
    assert!(!s.recording());
    assert_eq!(s.view().message, None);
    assert_eq!(s.view().field, "Ctrl+Opt+Cmd+V");
    // Clear → SetHotkey(None).
    let fx = s.update(HotkeyMsg::Clear);
    assert_eq!(app_job(&fx).map(|(_, x)| x), Some(None));
}

/// T17 (view part): the registration status shows the unavailable text for the stored one.
#[test]
fn status_message() {
    let s1 = hk("ctrl+alt+cmd+KeyV");
    let s2 = hk("ctrl+KeyK");
    let mut s = section(Some(s1));
    s.update(HotkeyMsg::Status(HotkeyStatus::Unavailable(s1)));
    assert_eq!(s.view().message.as_deref(), Some(UNAVAILABLE_TEXT));
    s.update(HotkeyMsg::Status(HotkeyStatus::Unavailable(s2)));
    assert_eq!(s.view().message, None);
    s.update(HotkeyMsg::Status(HotkeyStatus::Registered(s1)));
    assert_eq!(s.view().message, None);
}

/// PF4 / G1: Record, Clear and Save are refused in the handler by the view's own rule.
#[test]
fn refused_in_model() {
    let s1 = hk("ctrl+alt+cmd+KeyV");
    // No snapshot.
    let mut none = HotkeySection::default();
    // Read-only.
    let mut ro = HotkeySection::default();
    ro.on_snapshot(snap(Some(s1), true));
    // A job of its own in flight (a Clear).
    let mut busy = section(Some(s1));
    assert!(app_job(&busy.update(HotkeyMsg::Clear)).is_some());
    // Nothing stored.
    let mut empty = section(None);
    for (name, s) in [
        ("none", &mut none),
        ("ro", &mut ro),
        ("busy", &mut busy),
        ("empty", &mut empty),
    ] {
        let v = s.view();
        assert_eq!(v.record_enabled, s.allowed(Op::Record), "{name}");
        assert_eq!(v.clear_enabled, s.allowed(Op::Clear), "{name}");
        assert!(s.update(HotkeyMsg::Clear).is_empty(), "{name} clear");
        if name == "empty" {
            continue;
        }
        assert!(s.update(HotkeyMsg::Record).is_empty(), "{name}");
        assert!(!s.recording(), "{name} record");
        assert!(
            s.update(HotkeyMsg::Tried(s1, Ok(()))).is_empty(),
            "{name} tried"
        );
    }
    // Tried(s, Ok) after the snapshot turned read-only mid-recording.
    let mut s = section(None);
    s.update(HotkeyMsg::Record);
    s.update(HotkeyMsg::Key(combo("ctrl+alt+cmd+KeyV")));
    s.on_snapshot(snap(None, true));
    assert!(s.update(HotkeyMsg::Tried(s1, Ok(()))).is_empty());
    assert!(!s.recording());
    assert_eq!(
        s.view().message,
        Some(text::settings_unreadable(&SettingsLoadError::Syntax))
    );
    // Tried(other, Ok) while recording on a writable file: ignored, still recording.
    let other = hk("ctrl+KeyK");
    let mut s = section(None);
    s.update(HotkeyMsg::Record);
    s.update(HotkeyMsg::Key(RecordInput::Unsupported));
    let before = s.view().message;
    s.update(HotkeyMsg::Key(combo("ctrl+alt+cmd+KeyV")));
    assert!(s.update(HotkeyMsg::Tried(other, Ok(()))).is_empty());
    assert!(s.recording());
    assert_ne!(before, None);
    assert_eq!(s.view().message, None);
    // Tried(s, Ok) when not recording.
    let mut s = section(None);
    assert!(s.update(HotkeyMsg::Tried(s1, Ok(()))).is_empty());
}

/// A failed save shows the not-saved text.
#[test]
fn failed_save_shows_error() {
    let mut s = section(Some(hk("ctrl+KeyK")));
    let (seq, _) = app_job(&s.update(HotkeyMsg::Clear)).unwrap();
    let mut a = snap(Some(hk("ctrl+KeyK")), false);
    a.answered = Some(seq);
    a.error = Some(AppJobError::Io(std::io::ErrorKind::PermissionDenied));
    s.on_snapshot(a);
    assert!(s.view().message.unwrap().starts_with("Settings not saved:"));
    assert!(s.view().clear_enabled);
}

fn recording_window() -> SettingsState {
    let (mut st, _) = SettingsState::new(Vec::new(), None);
    st.update(SettingsMsg::Worker(JobResult {
        outcome: Outcome::Loaded,
        list: Vec::new(),
        read_only: None,
    }));
    st.update(SettingsMsg::App(Box::new(snap(None, false))));
    st.update(SettingsMsg::Hotkey(HotkeyMsg::Record));
    assert!(st.hotkey_recording());
    st
}

/// T20: another control's message ends the recording; the window's background messages don't.
#[test]
fn other_messages_end_recording() {
    let ending = [
        SettingsMsg::Add,
        SettingsMsg::Save,
        SettingsMsg::SetConnectOnLaunch(true),
        SettingsMsg::Trusted(super::TrustedMsg::Add),
        SettingsMsg::Tab(SettingsTab::History),
        SettingsMsg::CloseRequested,
        SettingsMsg::SetOpenAtLogin(true),
    ];
    for msg in ending {
        let mut st = recording_window();
        st.update(msg.clone());
        assert!(!st.hotkey_recording(), "{msg:?}");
    }
    let keeping = [
        SettingsMsg::App(Box::new(snap(None, false))),
        SettingsMsg::Hotkey(HotkeyMsg::Status(HotkeyStatus::None)),
        SettingsMsg::Hotkey(HotkeyMsg::Key(RecordInput::Unsupported)),
        SettingsMsg::Location(crate::trust::LocationAuth::Authorized),
        SettingsMsg::Active(None),
    ];
    for msg in keeping {
        let mut st = recording_window();
        st.update(msg.clone());
        assert!(st.hotkey_recording(), "{msg:?}");
    }
    // The window routes the recorder: an accepted press → TryHotkey.
    let mut st = recording_window();
    let fx = st.update(SettingsMsg::Hotkey(HotkeyMsg::Key(combo("ctrl+KeyK"))));
    assert!(matches!(fx.as_slice(), [SettingsEffect::TryHotkey(_)]));
    assert_eq!(st.view().hotkey.field, RECORDING_TEXT);
}
