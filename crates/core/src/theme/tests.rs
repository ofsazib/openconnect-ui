use super::*;

/// §13 line 2: (Light, →Dark) and (Dark, →Light) re-theme; the same appearance again is a no-op.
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

/// WCAG relative luminance of one colour.
fn luminance(c: Rgb) -> f64 {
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

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The palette follows the appearance; text reads on every background of both palettes.
#[test]
fn palette_follows_appearance() {
    assert_eq!(palette(Appearance::Light), &LIGHT);
    assert_eq!(palette(Appearance::Dark), &DARK);
    assert_ne!(LIGHT, DARK);
    for p in [&LIGHT, &DARK] {
        for bg in [p.window_bg, p.sidebar_bg, p.group_bg, p.field_bg] {
            let c = contrast(p.text, bg);
            assert!(c >= 4.5, "text on {bg:?}: {c}");
        }
        let c = contrast(p.accent_text, p.accent);
        assert!(c >= 3.0, "accent text: {c}");
        // Task 043: the status dots stand out from the popover's group background.
        for dot in [p.ok, p.warn, p.error] {
            let c = contrast(dot, p.group_bg);
            assert!(c >= 2.0, "dot {dot:?}: {c}");
        }
    }
    // Light backgrounds are lighter than dark ones.
    assert!(luminance(LIGHT.window_bg) > luminance(DARK.window_bg));
}
