//! The menu-bar template icons, drawn in code: one per `IconKind` (five), black on a transparent
//! background (macOS tints template icons for light and dark menu bars).
//!
//! Shapes, on a 22 px square around its centre: outline ring (radius 8.0..=9.5) = disconnected;
//! the outline ring kept in 8 of 16 sectors (a dot ring) = the connecting icon's second frame;
//! a filled disc (radius ≤ 9.5) = connected; the ring kept in 6 of 12 sectors (dashed) =
//! reconnecting; the outline ring plus a diagonal slash (`|x − y| ≤ 1` inside radius 9.5) =
//! error.

use std::f64::consts::TAU;

use ocui_core::ui_model::{AnimFrame, IconKind};

/// Icon side, in pixels.
pub const SIZE: u32 = 22;

const INNER: f64 = 8.0;
const OUTER: f64 = 9.5;

/// Whether pixel (`x`, `y`) is set in `kind` / `frame`.
fn set(kind: IconKind, frame: AnimFrame, col: u32, row: u32) -> bool {
    let center = (f64::from(SIZE) - 1.0) / 2.0;
    let (dx, dy) = (f64::from(col) - center, f64::from(row) - center);
    let dist = dx.hypot(dy);
    let ring = (INNER..=OUTER).contains(&dist);
    // The sector of the pixel's angle, out of `sectors`.
    let sector = |sectors: f64| {
        let angle = dy.atan2(dx).rem_euclid(TAU);
        // reason: `angle / TAU * sectors` is in 0.0..sectors (≤ 16), so the cast can't truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let index = (angle / TAU * sectors) as u32;
        index
    };
    match (kind, frame) {
        (IconKind::Disconnected, _) | (IconKind::Connecting, AnimFrame::A) => ring,
        (IconKind::Connecting, AnimFrame::B) => ring && sector(16.0).is_multiple_of(2),
        (IconKind::Connected, _) => dist <= OUTER,
        (IconKind::Reconnecting, _) => ring && sector(12.0).is_multiple_of(2),
        (IconKind::Error, _) => ring || (dist <= OUTER && col.abs_diff(row) <= 1),
    }
}

/// The icon as RGBA bytes, with its width and height.
#[must_use]
pub fn icon_rgba(kind: IconKind, frame: AnimFrame) -> (Vec<u8>, u32, u32) {
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let alpha = if set(kind, frame, x, y) { 255 } else { 0 };
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    (rgba, SIZE, SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [IconKind; 5] = [
        IconKind::Disconnected,
        IconKind::Connecting,
        IconKind::Connected,
        IconKind::Reconnecting,
        IconKind::Error,
    ];

    fn px(kind: IconKind, frame: AnimFrame, x: u32, y: u32) -> bool {
        let (rgba, _, _) = icon_rgba(kind, frame);
        rgba[((y * SIZE + x) * 4 + 3) as usize] == 255
    }

    /// T20: five distinct 22 px template icons, two connecting frames.
    #[test]
    fn icon_kinds_are_distinct_templates() {
        for kind in KINDS {
            for frame in [AnimFrame::A, AnimFrame::B] {
                let (rgba, w, h) = icon_rgba(kind, frame);
                assert_eq!((w, h), (22, 22));
                assert_eq!(rgba.len(), 22 * 22 * 4);
                assert!(
                    rgba.chunks(4)
                        .all(|p| p[..3] == [0, 0, 0] && (p[3] == 0 || p[3] == 255))
                );
                assert!(rgba.chunks(4).any(|p| p[3] == 255));
                assert!(rgba.chunks(4).any(|p| p[3] == 0));
            }
        }
        let img = |k, f| icon_rgba(k, f).0;
        // The connecting icon's first frame is the outline ring.
        assert_eq!(
            img(IconKind::Connecting, AnimFrame::A),
            img(IconKind::Disconnected, AnimFrame::A)
        );
        let distinct = [
            img(IconKind::Disconnected, AnimFrame::A),
            img(IconKind::Connecting, AnimFrame::B),
            img(IconKind::Connected, AnimFrame::A),
            img(IconKind::Reconnecting, AnimFrame::A),
            img(IconKind::Error, AnimFrame::A),
        ];
        for (i, a) in distinct.iter().enumerate() {
            for b in &distinct[i + 1..] {
                assert_ne!(a, b);
            }
        }
        let a = AnimFrame::A;
        for (x, y) in [(10, 10), (11, 11)] {
            assert!(px(IconKind::Connected, a, x, y) && px(IconKind::Error, a, x, y));
            for k in [IconKind::Disconnected, IconKind::Reconnecting] {
                assert!(!px(k, a, x, y), "{k:?} ({x},{y})");
            }
        }
        assert!(px(IconKind::Error, a, 7, 7) && px(IconKind::Connected, a, 7, 7));
        for (k, f) in [
            (IconKind::Disconnected, a),
            (IconKind::Reconnecting, a),
            (IconKind::Connecting, AnimFrame::A),
            (IconKind::Connecting, AnimFrame::B),
        ] {
            assert!(!px(k, f, 7, 7), "{k:?} {f:?}");
        }
        assert!(px(IconKind::Connected, a, 6, 14));
        for k in [
            IconKind::Disconnected,
            IconKind::Reconnecting,
            IconKind::Error,
        ] {
            assert!(!px(k, a, 6, 14), "{k:?}");
        }
        assert_ne!(
            icon_rgba(IconKind::Connecting, AnimFrame::A),
            icon_rgba(IconKind::Connecting, AnimFrame::B)
        );
    }
}
