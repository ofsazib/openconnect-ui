//! The menu-bar template icon, drawn in code: a black ring on a transparent background (macOS
//! tints template icons for light and dark menu bars).

/// Icon side, in pixels.
pub const SIZE: u32 = 22;

/// The icon as RGBA bytes, with its width and height.
#[must_use]
pub fn template_icon_rgba() -> (Vec<u8>, u32, u32) {
    let center = (f64::from(SIZE) - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = (f64::from(x) - center).hypot(f64::from(y) - center);
            let alpha = if (5.5..=9.5).contains(&d) { 255 } else { 0 };
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    (rgba, SIZE, SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_icon_is_22px_rgba_with_alpha() {
        let (rgba, w, h) = template_icon_rgba();
        assert_eq!((w, h), (22, 22));
        assert_eq!(rgba.len(), 22 * 22 * 4);
        let pixels: Vec<&[u8]> = rgba.chunks(4).collect();
        assert!(
            pixels
                .iter()
                .all(|p| p[..3] == [0, 0, 0] && (p[3] == 0 || p[3] == 255))
        );
        assert!(pixels.iter().any(|p| p[3] == 255));
        assert!(pixels.iter().any(|p| p[3] == 0));
    }
}
