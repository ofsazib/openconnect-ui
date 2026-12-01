//! Task 043 T1 (AC 1, §13 bundle line): `packaging/app-icon.sh` builds the app icon from the C1
//! logo `packaging/logo/app-icon-1024.png`, and the old `packaging/icon-1024.png` is gone.
//! Runs `sips` and `iconutil` (macOS); `make bundle` runs the same script (T2).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The RGBA pixels and size of a PNG.
fn rgba(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let samples = info.color_type.samples();
    let px: Vec<u8> = buf[..info.buffer_size()]
        .chunks(samples)
        .flat_map(|p| match samples {
            4 => [p[0], p[1], p[2], p[3]],
            3 => [p[0], p[1], p[2], 255],
            other => panic!("{other} samples"),
        })
        .collect();
    (info.width, info.height, px)
}

#[test]
fn app_icon_script_builds_icns_from_c1_logo() {
    let root = repo();
    assert!(
        !root.join("packaging/icon-1024.png").exists(),
        "the old icon is replaced"
    );
    let tmp = tempfile::tempdir().unwrap();
    let icns = tmp.path().join("AppIcon.icns");
    let out = Command::new("bash")
        .arg(root.join("packaging/app-icon.sh"))
        .arg(&icns)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    // Round trip: the icns holds the ten iconset images at their sizes.
    let set = tmp.path().join("round.iconset");
    let out = Command::new("iconutil")
        .args(["-c", "iconset", "-o"])
        .arg(&set)
        .arg(&icns)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    for size in [16_u32, 32, 128, 256, 512] {
        for (name, px) in [
            (format!("icon_{size}x{size}.png"), size),
            (format!("icon_{size}x{size}@2x.png"), size * 2),
        ] {
            let (w, h, _) = rgba(&set.join(&name));
            assert_eq!((w, h), (px, px), "{name}");
        }
    }
    // The 1024 px image is the logo: each channel within 2 of it on average.
    let (w, h, built) = rgba(&set.join("icon_512x512@2x.png"));
    let (sw, sh, source) = rgba(&root.join("packaging/logo/app-icon-1024.png"));
    assert_eq!((w, h), (sw, sh));
    let diff: u64 = built
        .iter()
        .zip(&source)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let mean = diff / built.len() as u64;
    assert!(mean <= 2, "mean channel difference {mean}");
}

/// A missing argument is a usage error (exit 2) with nothing written.
#[test]
fn app_icon_script_needs_its_output_path() {
    let out = Command::new("bash")
        .arg(repo().join("packaging/app-icon.sh"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}
