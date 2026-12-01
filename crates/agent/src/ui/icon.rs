//! The menu-bar template icons, drawn in code: one per `IconKind` (five), black on a transparent
//! background (macOS tints template icons for light and dark menu bars).
//!
//! The C1 glyph of `packaging/logo/menubar-*.svg`, on a 44 px canvas (2 px per SVG unit, 4 px
//! margin; tray-icon shows an image taller than 22 px at 22 pt, so this is a 2× image of the
//! 18 pt artwork): disconnected = solid arc + centre ring; connecting = dashed arc + centre
//! dot, frame B with the dashes shifted by 2 units; connected = solid arc + tether + centre and
//! end dots; reconnecting = the connected glyph with the dashed arc; error = the disconnected
//! glyph + a slash. Anti-aliased by signed distance; RGB 0, alpha = coverage.

use std::f64::consts::TAU;

use ocui_core::ui_model::{AnimFrame, IconKind};

/// Icon side, in pixels.
pub const SIZE: u32 = 44;
/// Pixels per SVG unit.
const SCALE: f64 = 2.0;
/// The canvas margin around the 18-unit artwork, in pixels.
const MARGIN: f64 = 4.0;

/// The arc's centre and radius (SVG units).
const C: (f64, f64) = (9.0, 9.0);
const R: f64 = 6.0;
/// The arc's start and end points: `M12.6 4.2 A6 6 0 1 0 14.6 11` (the long way round).
const ARC_START: (f64, f64) = (12.6, 4.2);
const ARC_END: (f64, f64) = (14.6, 11.0);
/// Stroke half-widths.
const ARC_HW: f64 = 0.85;
const TETHER_HW: f64 = 0.7;
const RING_HW: f64 = 0.65;
const SLASH_HW: f64 = 0.75;
/// The dash pattern `2 2`: on length and period.
const DASH_ON: f64 = 2.0;
const DASH_PERIOD: f64 = 4.0;

/// The arc's start angle and its span (sweep towards smaller angles, y down).
fn arc_geometry() -> (f64, f64) {
    let a0 = (ARC_START.1 - C.1).atan2(ARC_START.0 - C.0);
    let a1 = (ARC_END.1 - C.1).atan2(ARC_END.0 - C.0);
    (a0, (a0 - a1).rem_euclid(TAU))
}

/// Distance (SVG units) from `p` to the arc's stroke centre line, solid or dashed with the
/// dashes shifted by `offset` units along the arc.
fn arc_distance(p: (f64, f64), dashed: Option<f64>) -> f64 {
    let (a0, span) = arc_geometry();
    let (dx, dy) = (p.0 - C.0, p.1 - C.1);
    let rho = dx.hypot(dy);
    let radial = (rho - R).abs();
    let length = span * R;
    let d = (a0 - dy.atan2(dx)).rem_euclid(TAU);
    // The point's position along the arc, on both sides of the start.
    let along = [d * R, (d - TAU) * R];
    let intervals: Vec<(f64, f64)> = match dashed {
        None => vec![(0.0, length)],
        Some(offset) => {
            let mut out = Vec::new();
            let mut start = -offset;
            while start < length {
                let (a, b) = (start.max(0.0), (start + DASH_ON).min(length));
                if a < b {
                    out.push((a, b));
                }
                start += DASH_PERIOD;
            }
            out
        }
    };
    along
        .iter()
        .flat_map(|s| {
            intervals
                .iter()
                .map(move |(a, b)| radial.hypot(*s - s.clamp(*a, *b)))
        })
        .fold(f64::INFINITY, f64::min)
}

/// Distance from `p` to the segment `a`–`b`.
fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    (p.0 - (a.0 + t * vx)).hypot(p.1 - (a.1 + t * vy))
}

fn dist(p: (f64, f64), q: (f64, f64)) -> f64 {
    (p.0 - q.0).hypot(p.1 - q.1)
}

/// Coverage (0..=1) of a shape whose signed distance at the pixel centre is `sd` units.
fn coverage(sd: f64) -> f64 {
    (0.5 - sd * SCALE).clamp(0.0, 1.0)
}

/// The glyph's coverage at `p` (SVG units).
fn glyph(kind: IconKind, frame: AnimFrame, p: (f64, f64)) -> f64 {
    let solid_arc = || coverage(arc_distance(p, None) - ARC_HW);
    let dashed_arc = |offset| coverage(arc_distance(p, Some(offset)) - ARC_HW);
    let centre_ring = || coverage((dist(p, C) - 1.6).abs() - RING_HW);
    let disc = |c, r| coverage(dist(p, c) - r);
    let tether = || coverage(segment_distance(p, C, (15.0, 7.6)) - TETHER_HW);
    let connected_parts = || tether().max(disc(C, 2.0)).max(disc((15.2, 7.5), 1.6));
    match (kind, frame) {
        (IconKind::Disconnected, _) => solid_arc().max(centre_ring()),
        (IconKind::Connecting, AnimFrame::A) => dashed_arc(0.0).max(disc(C, 1.8)),
        (IconKind::Connecting, AnimFrame::B) => dashed_arc(2.0).max(disc(C, 1.8)),
        (IconKind::Connected, _) => solid_arc().max(connected_parts()),
        (IconKind::Reconnecting, _) => dashed_arc(0.0).max(connected_parts()),
        (IconKind::Error, _) => solid_arc().max(centre_ring()).max(coverage(
            segment_distance(p, (3.0, 15.0), (15.0, 3.0)) - SLASH_HW,
        )),
    }
}

/// The icon as RGBA bytes, with its width and height.
#[must_use]
pub fn icon_rgba(kind: IconKind, frame: AnimFrame) -> (Vec<u8>, u32, u32) {
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = (
                (f64::from(x) + 0.5 - MARGIN) / SCALE,
                (f64::from(y) + 0.5 - MARGIN) / SCALE,
            );
            // reason: coverage is in 0..=1, so the product is in 0..=255.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let alpha = (glyph(kind, frame, p) * 255.0).round() as u8;
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    (rgba, SIZE, SIZE)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const KINDS: [IconKind; 5] = [
        IconKind::Disconnected,
        IconKind::Connecting,
        IconKind::Connected,
        IconKind::Reconnecting,
        IconKind::Error,
    ];

    fn alpha(kind: IconKind, frame: AnimFrame, x: u32, y: u32) -> u8 {
        let (rgba, _, _) = icon_rgba(kind, frame);
        rgba[((y * SIZE + x) * 4 + 3) as usize]
    }

    /// The pixel of SVG point (`u`, `v`).
    fn px(u: f64, v: f64) -> (u32, u32) {
        // reason: test points lie on the canvas.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let to = |w: f64| (w * SCALE + MARGIN) as u32;
        (to(u), to(v))
    }

    fn set(kind: IconKind, frame: AnimFrame, (u, v): (f64, f64)) -> bool {
        let (x, y) = px(u, v);
        alpha(kind, frame, x, y) >= 128
    }

    /// The alpha mask (≥ 128) of a committed 36 px template PNG.
    fn asset_mask(state: &str) -> Vec<bool> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/logo/menubar")
            .join(format!("StatusBar-{state}Template@2x.png"));
        let file = std::io::BufReader::new(std::fs::File::open(&path).unwrap());
        let mut decoder = png::Decoder::new(file);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (36, 36), "{state}");
        let channels = info.color_type.samples();
        buf[..info.buffer_size()]
            .chunks(channels)
            .map(|p| p[channels - 1] >= 128)
            .collect()
    }

    /// The drawn glyph's mask over the canvas' middle 36 px (the artwork's area).
    fn drawn_mask(kind: IconKind, frame: AnimFrame) -> Vec<bool> {
        let (rgba, _, _) = icon_rgba(kind, frame);
        let mut out = Vec::new();
        for y in 4..40 {
            for x in 4..40 {
                out.push(rgba[((y * SIZE + x) * 4 + 3) as usize] >= 128);
            }
        }
        out
    }

    fn iou(a: &[bool], b: &[bool]) -> f64 {
        let both = a.iter().zip(b).filter(|(x, y)| **x && **y).count();
        let any = a.iter().zip(b).filter(|(x, y)| **x || **y).count();
        // reason: pixel counts ≤ 1296, exact in an f64.
        #[allow(clippy::cast_precision_loss)]
        let r = both as f64 / any as f64;
        r
    }

    /// Task 043 T3 (AC 2, §13 icon line): every kind and frame is a 44 px template: RGB 0,
    /// some pixels opaque, some transparent.
    #[test]
    fn every_kind_and_frame_is_a_44px_template() {
        for kind in KINDS {
            for frame in [AnimFrame::A, AnimFrame::B] {
                let (rgba, w, h) = icon_rgba(kind, frame);
                assert_eq!((w, h), (44, 44));
                assert_eq!(rgba.len(), 44 * 44 * 4);
                assert!(rgba.chunks(4).all(|p| p[..3] == [0, 0, 0]), "{kind:?}");
                assert!(rgba.chunks(4).any(|p| p[3] == 255), "{kind:?}");
                assert!(rgba.chunks(4).any(|p| p[3] == 0), "{kind:?}");
            }
        }
    }

    /// Task 043 T4 (AC 2): the drawn disconnected, connecting and connected glyphs match the
    /// committed C1 assets (intersection over union ≥ 0.80), each better than it matches the other two.
    #[test]
    fn drawn_glyphs_match_the_c1_assets() {
        let assets = [
            ("disconnected", IconKind::Disconnected),
            ("connecting", IconKind::Connecting),
            ("connected", IconKind::Connected),
        ];
        let masks: Vec<Vec<bool>> = assets.iter().map(|(s, _)| asset_mask(s)).collect();
        for (i, (state, kind)) in assets.iter().enumerate() {
            let drawn = drawn_mask(*kind, AnimFrame::A);
            let own = iou(&drawn, &masks[i]);
            assert!(own >= 0.80, "{state}: IoU {own}");
            for (j, other) in masks.iter().enumerate() {
                if j != i {
                    let o = iou(&drawn, other);
                    assert!(own > o, "{state} vs {}: {own} ≤ {o}", assets[j].0);
                }
            }
        }
    }

    /// Task 043 T5 (AC 2): the six images are pairwise distinct; reconnecting keeps the
    /// connected tether and dashes its arc; error is the disconnected glyph plus a slash.
    #[test]
    fn five_kinds_pairwise_distinct_and_derived() {
        let a = AnimFrame::A;
        let images = [
            icon_rgba(IconKind::Disconnected, a).0,
            icon_rgba(IconKind::Connecting, a).0,
            icon_rgba(IconKind::Connecting, AnimFrame::B).0,
            icon_rgba(IconKind::Connected, a).0,
            icon_rgba(IconKind::Reconnecting, a).0,
            icon_rgba(IconKind::Error, a).0,
        ];
        for (i, x) in images.iter().enumerate() {
            for y in &images[i + 1..] {
                assert_ne!(x, y);
            }
        }
        // The tether's middle is set in connected and reconnecting.
        for k in [IconKind::Connected, IconKind::Reconnecting] {
            assert!(set(k, a, (12.0, 8.3)), "{k:?} tether");
        }
        // Some arc point is set in connected but in a dash gap of reconnecting.
        let (a0, span) = arc_geometry();
        let gap = (0..200)
            .map(|i| a0 - span * f64::from(i) / 200.0)
            .map(|t| (C.0 + R * t.cos(), C.1 + R * t.sin()))
            .find(|p| set(IconKind::Connected, a, *p) && !set(IconKind::Reconnecting, a, *p));
        assert!(gap.is_some(), "reconnecting's arc is dashed");
        // Error ⊇ disconnected, plus the slash.
        let (d, e) = (&images[0], &images[5]);
        assert!(d.chunks(4).zip(e.chunks(4)).all(|(p, q)| q[3] >= p[3]));
        for p in [(4.0, 14.0), (14.0, 4.0)] {
            assert!(set(IconKind::Error, a, p), "slash at {p:?}");
            assert!(!set(IconKind::Disconnected, a, p), "no slash at {p:?}");
        }
        // Connecting frames differ by the dash shift only: same centre dot.
        assert!(set(IconKind::Connecting, a, C) && set(IconKind::Connecting, AnimFrame::B, C));
    }
}
