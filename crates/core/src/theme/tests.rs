use super::*;

/// §13 line 2 (task 042): (Light, →Dark) and (Dark, →Light) re-theme; the same appearance
/// again is a no-op.
#[test]
fn appearance_pairs() {
    use Appearance::{Dark, Light};
    for (from, to, changed) in [
        (Light, Dark, true),
        (Dark, Light, true),
        (Light, Light, false),
        (Dark, Dark, false),
    ] {
        let mut t = ThemeState::new(from);
        assert_eq!(t.current(), from);
        assert_eq!(t.receive(to), changed, "{from:?} -> {to:?}");
        assert_eq!(t.current(), to, "{from:?} -> {to:?}");
    }
}

#[test]
fn default_appearance_is_light() {
    assert_eq!(Appearance::default(), Appearance::Light);
    assert_eq!(ThemeState::default().current(), Appearance::Light);
}

/// AC2 (task 045): both sets exist, follow the appearance, and dark is the canvas's.
#[test]
fn palette_follows_appearance() {
    assert_eq!(palette(Appearance::Light), &LIGHT);
    assert_eq!(palette(Appearance::Dark), &DARK);
    assert_ne!(LIGHT, DARK);
    assert_eq!(DARK.window_bg, Rgb(0x11, 0x14, 0x18));
    assert_eq!(DARK.sidebar_bg, Rgb(0x0D, 0x10, 0x13));
    assert_eq!(DARK.group_bg, Rgb(0x15, 0x1A, 0x20));
    assert_eq!(DARK.text, Rgb(0xE6, 0xE8, 0xEB));
    assert!(luminance(LIGHT.window_bg) > luminance(DARK.window_bg));
}

const ROLES: [TextRole; 11] = [
    TextRole::Text,
    TextRole::Secondary,
    TextRole::Label,
    TextRole::Nav,
    TextRole::Strong,
    TextRole::Ok,
    TextRole::OkText,
    TextRole::Warn,
    TextRole::Error,
    TextRole::DangerText,
    TextRole::AccentText,
];

/// AC2 (task 045): each text/background pair of `TEXT_PAIRS` reaches 4.5:1 in both palettes;
/// every role has a row.
#[test]
fn text_pairs_meet_contrast() {
    for (name, p) in [("light", &LIGHT), ("dark", &DARK)] {
        for (role, surfaces) in TEXT_PAIRS {
            for s in *surfaces {
                let c = contrast(p.text_of(*role), p.surface_of(*s));
                assert!(c >= MIN_CONTRAST, "{name}: {role:?} on {s:?}: {c:.2}");
            }
        }
    }
    for role in ROLES {
        assert!(TEXT_PAIRS.iter().any(|(r, _)| *r == role), "{role:?}");
    }
}

/// The contrast formula: black on white is 21, a colour on itself 1, symmetric.
#[test]
fn contrast_formula() {
    let (b, w) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
    assert!((contrast(b, w) - 21.0).abs() < 1e-9);
    assert!((contrast(w, b) - 21.0).abs() < 1e-9);
    assert!((contrast(w, w) - 1.0).abs() < 1e-9);
    // The canvas accent under white text is below 4.5 (why the accent is darker).
    assert!(contrast(w, Rgb(0x2B, 0x6C, 0xFF)) < MIN_CONTRAST);
}

/// AC1 (task 045): every size ≥ 12; body 15; secondary 13; caption 12; titles 22–24.
#[test]
fn type_scale_minimums() {
    for s in TYPE.all() {
        assert!(s >= 12.0, "{s}");
    }
    assert!((TYPE.body - 15.0).abs() < f32::EPSILON);
    assert!((TYPE.secondary - 13.0).abs() < f32::EPSILON);
    assert!((TYPE.caption - 12.0).abs() < f32::EPSILON);
    for t in [TYPE.title, TYPE.display] {
        assert!((22.0..=24.0).contains(&t), "{t}");
    }
    let all = TYPE.all();
    assert!(all.windows(2).all(|w| w[0] < w[1]), "{all:?}");
}

/// §8 (task 045): the state colours differ in lightness, not only in hue: the dots `ok`,
/// `warn`, `error` and `dot_off` pairwise ≥ 1.2:1; the card tints and the group pairwise
/// distinct and ≥ 1.05:1.
#[test]
fn state_colours_differ_in_lightness() {
    for (name, p) in [("light", &LIGHT), ("dark", &DARK)] {
        let dots = [p.ok, p.warn, p.error, p.dot_off];
        for (i, a) in dots.iter().enumerate() {
            for b in &dots[i + 1..] {
                let c = contrast(*a, *b);
                assert!(c >= 1.2, "{name}: dots {a:?} {b:?}: {c:.2}");
            }
        }
        let cards = [p.tint_ok.bg, p.tint_busy.bg, p.tint_error.bg, p.group_bg];
        for (i, a) in cards.iter().enumerate() {
            for b in &cards[i + 1..] {
                assert_ne!(a, b, "{name}");
                let c = contrast(*a, *b);
                assert!(c >= 1.05, "{name}: cards {a:?} {b:?}: {c:.3}");
            }
        }
        // Each dot stands out from the card it sits on.
        for dot in [p.ok, p.warn, p.error] {
            assert!(contrast(dot, p.group_bg) >= 2.0, "{name}: {dot:?}");
        }
    }
}

/// §8 (task 045): the card tint of each Connection state (closed table).
#[test]
fn card_tint_table() {
    for p in [&LIGHT, &DARK] {
        assert_eq!(card_tint(p, IconKind::Connected), Some(p.tint_ok));
        assert_eq!(card_tint(p, IconKind::Connecting), Some(p.tint_busy));
        assert_eq!(card_tint(p, IconKind::Reconnecting), Some(p.tint_busy));
        assert_eq!(card_tint(p, IconKind::Error), Some(p.tint_error));
        assert_eq!(card_tint(p, IconKind::Disconnected), None);
    }
    assert_eq!(card_surface(IconKind::Connected), Surface::TintOk);
    assert_eq!(card_surface(IconKind::Reconnecting), Surface::TintBusy);
    assert_eq!(card_surface(IconKind::Error), Surface::TintError);
    assert_eq!(card_surface(IconKind::Disconnected), Surface::Group);
}
