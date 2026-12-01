//! Task 043.02 AC 1, AC 3, §8 (full bar): the autosave name, the one-shot hidden check and its
//! verdict.

use std::time::{Duration, Instant};

use super::*;

fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

fn notch_mac() -> [Monitor; 1] {
    [Monitor {
        rect: r(0.0, 0.0, 3024.0, 1964.0),
        scale: 2.0,
    }]
}

/// AC 1: the name is pinned; it never changes once shipped.
#[test]
fn autosave_name_is_the_bundle_id_dot_status() {
    assert_eq!(AUTOSAVE_NAME, "dev.ofsazib.openconnect-ui.status");
}

/// §8 full menu bar: the check fires once, at 500 ms after the item is made, never again.
#[test]
fn hidden_check_fires_once() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut c = HiddenCheck::default();
    assert!(!c.due(t0), "idle");
    assert!(!c.due(t0 + Duration::from_secs(3600)), "idle, later");
    assert_eq!(c.due_at(), None, "idle has no instant");
    c.arm(t0);
    assert_eq!(c.due_at(), Some(t0 + HIDDEN_CHECK_AFTER));
    assert_eq!(HIDDEN_CHECK_AFTER, ms(500));
    assert!(!c.due(t0 + ms(499)), "499 ms");
    assert!(c.due(t0 + ms(500)), "500 ms");
    assert!(!c.due(t0 + ms(501)), "done at 501 ms");
    assert!(!c.due(t0 + Duration::from_secs(3600)), "done at 1 h");
    assert_eq!(c.due_at(), None, "done has no instant");
    let t1 = t0 + Duration::from_secs(10);
    c.arm(t1);
    assert!(
        !c.due(t1 + Duration::from_secs(1)),
        "arm after done does nothing"
    );
    assert_eq!(c.due_at(), None);
    // Armed twice before due: the first instant stays.
    let mut c = HiddenCheck::default();
    c.arm(t0);
    c.arm(t0 + Duration::from_secs(5));
    assert!(c.due(t0 + ms(500)), "the first arm counts");
}

/// D3b: the verdict's closed list.
#[test]
fn verdict_closed_list() {
    let m = notch_mac();
    assert_eq!(verdict(None, &m), ItemPlace::Unknown);
    assert_eq!(
        verdict(Some(r(1838.0, 0.0, 76.0, 66.0)), &m),
        ItemPlace::OnBar
    );
    assert_eq!(
        verdict(Some(r(0.0, 1964.0, 76.0, 44.0)), &m),
        ItemPlace::Hidden
    );
    assert_eq!(
        verdict(Some(r(2948.0, 0.0, 76.0, 44.0)), &m),
        ItemPlace::Hidden
    );
    assert_eq!(
        verdict(Some(r(f64::NAN, 0.0, 76.0, 66.0)), &m),
        ItemPlace::Hidden
    );
    assert_eq!(
        verdict(Some(r(1838.0, 0.0, 76.0, 66.0)), &[]),
        ItemPlace::Hidden
    );
    for (p, word) in [
        (ItemPlace::OnBar, "yes"),
        (ItemPlace::Hidden, "no"),
        (ItemPlace::Unknown, "unknown"),
    ] {
        assert_eq!(p.word(), word);
    }
}
