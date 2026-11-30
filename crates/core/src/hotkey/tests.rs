//! T1–T3, T13: the shortcut type, the recorder rule and the debounce.

use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;

#[allow(clippy::fn_params_excessive_bools, reason = "the four modifier keys")]
const fn m(ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Modifiers {
    Modifiers::new(ctrl, alt, shift, cmd)
}

const fn combo(mods: Modifiers, key: Key) -> RecordInput {
    RecordInput::Combo { mods, key }
}

/// T1: the recorder's accept / refuse table.
#[test]
fn record_table() {
    let Recorded::Accept(s) = record(combo(m(true, true, false, true), Key::KeyV)) else {
        panic!("not accepted");
    };
    assert_eq!(s.to_string(), "ctrl+alt+cmd+KeyV");
    for mods in [
        m(true, false, false, false),
        m(false, true, false, false),
        m(false, false, false, true),
        m(false, false, true, true),
        m(true, true, true, true),
    ] {
        assert!(
            matches!(record(combo(mods, Key::KeyK)), Recorded::Accept(_)),
            "{mods:?}"
        );
    }
    let rows = [
        (
            combo(m(false, false, false, false), Key::KeyV),
            Refusal::NoModifier,
        ),
        (
            combo(m(false, false, true, false), Key::KeyV),
            Refusal::OnlyShift,
        ),
        (RecordInput::Unsupported, Refusal::UnsupportedKey),
    ];
    for (input, why) in rows {
        assert_eq!(record(input), Recorded::Refuse(why), "{input:?}");
    }
    assert_eq!(record(RecordInput::Escape), Recorded::Cancel);
    for (mods, key) in RESERVED {
        assert_eq!(
            record(combo(mods, key)),
            Recorded::Refuse(Refusal::Reserved),
            "{mods:?} {key:?}"
        );
    }
    let texts: Vec<_> = [
        Refusal::NoModifier,
        Refusal::OnlyShift,
        Refusal::Reserved,
        Refusal::UnsupportedKey,
        Refusal::Unavailable,
    ]
    .into_iter()
    .map(Refusal::text)
    .collect();
    assert_eq!(
        texts,
        [
            "Add Command, Option or Control to the shortcut",
            "Shift alone is not enough — add Command, Option or Control",
            "Used by macOS — choose another",
            "This key can't be used in a shortcut",
            "Shortcut unavailable — choose another",
        ]
    );
}

/// T2: every key × every modifier set; the text round trip; words and labels.
#[test]
fn every_key_and_mod_set() {
    let mut ok = 0;
    for key in Key::ALL {
        assert_eq!(Key::parse(key.as_str()), Some(key));
        for mods in Modifiers::all() {
            let want = mods.has_main() && !RESERVED.contains(&(mods, key));
            match Shortcut::new(mods, key) {
                Ok(s) => {
                    assert!(want, "{mods:?} {key:?}");
                    ok += 1;
                    assert_eq!(Shortcut::parse(&s.to_string()), Ok(s));
                    assert!(s.words().ends_with(key.words()));
                    assert!(s.label().ends_with(key.label()));
                }
                Err(_) => assert!(!want, "{mods:?} {key:?}"),
            }
        }
    }
    assert_eq!(Key::ALL.len(), 77);
    assert_eq!(ok, 77 * 14 - RESERVED.len());
    let s = Shortcut::new(m(true, true, false, true), Key::KeyV).unwrap();
    assert_eq!(s.words(), "Control Option Command V");
    assert_eq!(s.label(), "Ctrl+Opt+Cmd+V");
    let all = Shortcut::new(m(true, true, true, true), Key::Delete).unwrap();
    assert_eq!(all.words(), "Control Option Shift Command Forward Delete");
    assert_eq!(all.label(), "Ctrl+Opt+Shift+Cmd+Fwd Del");
    assert_eq!(all.to_string(), "ctrl+alt+shift+cmd+Delete");
    assert_eq!(Key::Delete.words(), "Forward Delete");
    assert_eq!(Key::Delete.label(), "Fwd Del");
}

/// T3: refused texts.
#[test]
fn parse_table() {
    use ParseError as E;
    let long = format!("ctrl+{}", "x".repeat(60));
    let rows: Vec<(&str, ParseError)> = vec![
        ("", E::UnknownKey),
        ("KeyV", E::Shape(ShapeError::NoModifier)),
        ("shift+KeyV", E::Shape(ShapeError::OnlyShift)),
        ("cmd+KeyQ", E::Shape(ShapeError::Reserved)),
        ("cmd+ctrl+KeyV", E::NotCanonical),
        ("ctrl+ctrl+KeyV", E::NotCanonical),
        ("ctrl+keyv", E::UnknownKey),
        ("ctrl+Enter", E::UnknownKey),
        ("ctrl+MediaPlayPause", E::UnknownKey),
        ("ctrl+KeyÉ", E::UnknownKey),
        ("ctrl+Fn", E::UnknownKey),
        ("hyper+KeyV", E::UnknownModifier),
        ("Ctrl+KeyV", E::UnknownModifier),
        ("ctrl+KeyV+", E::UnknownKey),
        ("+KeyV", E::UnknownModifier),
        (" ctrl+KeyV", E::UnknownModifier),
        (&long, E::TooLong),
    ];
    for (text, err) in rows {
        assert_eq!(Shortcut::parse(text), Err(err), "{text:?}");
    }
    assert_eq!(long.len(), 65);
    // 64 bytes is read (and fails only on its content).
    let at_limit = format!("ctrl+{}", "x".repeat(59));
    assert_eq!(at_limit.len(), 64);
    assert_eq!(Shortcut::parse(&at_limit), Err(E::UnknownKey));
    // The error text holds no part of the input.
    let e = Shortcut::parse("ctrl+SECRETKEY").unwrap_err();
    assert!(!e.to_string().contains("SECRET"));
}

proptest! {
    /// T3: any string is refused, or reads back as exactly itself.
    #[test]
    fn parse_is_canonical(text in "\\PC{0,40}") {
        if let Ok(s) = Shortcut::parse(&text) {
            prop_assert_eq!(s.to_string(), text);
        }
    }

    /// T3: strings built from the token alphabet (more of them parse).
    #[test]
    fn parse_is_canonical_tokens(
        toks in proptest::collection::vec(
            prop_oneof![
                Just("ctrl"), Just("alt"), Just("shift"), Just("cmd"),
                Just("KeyV"), Just("F5"), Just("x")
            ],
            0..6,
        )
    ) {
        let text = toks.join("+");
        if let Ok(s) = Shortcut::parse(&text) {
            prop_assert_eq!(s.to_string(), text);
        }
    }

    /// T13: accepted presses are pairwise ≥ 500 ms apart; a refused one is < 500 ms after the
    /// last accepted one.
    #[test]
    fn debounce_property(mut times in proptest::collection::vec(0u64..3000, 1..30)) {
        times.sort_unstable();
        let t0 = Instant::now();
        let mut d = Debounce::new();
        let mut last: Option<u64> = None;
        for ms in times {
            let ok = d.accept(t0 + Duration::from_millis(ms));
            match last {
                None => prop_assert!(ok),
                Some(l) => prop_assert_eq!(ok, ms - l >= 500),
            }
            if ok {
                last = Some(ms);
            }
        }
    }
}

/// T13: the debounce table.
#[test]
fn debounce() {
    let t0 = Instant::now();
    let rows: [(&[u64], &[bool]); 4] = [
        (&[0, 100, 200], &[true, false, false]),
        (&[0, 499, 500], &[true, false, true]),
        (&[0, 450, 950], &[true, false, true]),
        (&[0, 300, 600, 900], &[true, false, true, false]),
    ];
    for (times, want) in rows {
        let mut d = Debounce::new();
        let got: Vec<bool> = times
            .iter()
            .map(|ms| d.accept(t0 + Duration::from_millis(*ms)))
            .collect();
        assert_eq!(got, want, "{times:?}");
    }
    assert_eq!(DEBOUNCE, Duration::from_millis(500));
}
