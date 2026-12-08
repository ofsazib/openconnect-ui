//! Task 047: the README screenshots, rendered from the real view code (`popover_view::draw` and
//! `settings_view::draw_window`, through `render_tests`' harnesses) with one demo Profile, not
//! captured from the screen. `write_readme_screenshots` is ignored: run it by hand with
//! `OCUI_WRITE_SCREENSHOTS=1` (CONTRIBUTING.md) to write `docs/assets/{popover,settings}-{dark,light}.png`
//! at 2 pixels per point.

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use ocui_core::profile::Profile;
use ocui_core::settings_model::SettingsTab;
use ocui_core::theme::Appearance;

use super::render_tests::{
    Pop, Win, drawn_texts, popover_harness_of, profiles_of, settings_harness_of,
};

/// The demo Profile's name, server and username.
const DEMO: (&str, &str, &str) = ("Example VPN", "vpn.example.com", "demo");

/// The pixels per point of the written images.
const PPP: f32 = 2.0;

/// The only Profile the screenshots show.
fn demo_profiles() -> Vec<Profile> {
    profiles_of(&[DEMO])
}

/// One screenshot harness.
enum Shot {
    Popover(Box<Harness<'static, Pop>>),
    Settings(Box<Harness<'static, Win>>),
}

/// The four screenshots: (file stem, the Profile list its harness was built from, the harness).
fn shots() -> Vec<(String, Vec<Profile>, Shot)> {
    let mut out = Vec::new();
    for (word, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let list = demo_profiles();
        out.push((
            format!("popover-{word}"),
            list.clone(),
            Shot::Popover(Box::new(popover_harness_of(&list, appearance, PPP))),
        ));
        out.push((
            format!("settings-{word}"),
            list.clone(),
            Shot::Settings(Box::new(settings_harness_of(
                &list,
                SettingsTab::Profiles,
                appearance,
                PPP,
            ))),
        ));
    }
    out
}

fn texts(shot: &Shot) -> Vec<String> {
    match shot {
        Shot::Popover(h) => drawn_texts(h).into_iter().map(|t| t.text).collect(),
        Shot::Settings(h) => drawn_texts(h).into_iter().map(|t| t.text).collect(),
    }
}

#[test]
fn screenshot_data_is_the_demo_profile_only() {
    let user = std::env::var("USER").unwrap_or_default();
    let shots = shots();
    assert_eq!(shots.len(), 4);
    for (name, list, shot) in &shots {
        assert!(
            list == &demo_profiles(),
            "{name}: built from the demo Profile only"
        );
        let all = texts(shot);
        assert!(
            all.iter().any(|t| t.contains("Example VPN")),
            "{name}: shows the demo Profile name: {all:?}"
        );
        if name.starts_with("settings") {
            assert!(
                all.iter().any(|t| t.contains("vpn.example.com")),
                "{name}: shows the demo server: {all:?}"
            );
        }
        for t in &all {
            assert!(!t.contains("/Users/"), "{name}: a home path is drawn: {t}");
            assert!(!t.contains('@'), "{name}: an address is drawn: {t}");
            if !user.is_empty() {
                assert!(!t.contains(&user), "{name}: the current user is drawn: {t}");
            }
        }
    }
}

/// `docs/assets/` of the repo.
fn assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/assets")
}

/// Encodes `rgba` (`width` × `height`, RGBA, 8 bits) as a PNG file at `path`.
fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(rgba).unwrap();
    w.finish().unwrap();
}

#[test]
#[ignore = "writes docs/assets/*.png; run by hand with OCUI_WRITE_SCREENSHOTS=1 (CONTRIBUTING.md)"]
fn write_readme_screenshots() {
    if std::env::var("OCUI_WRITE_SCREENSHOTS").as_deref() != Ok("1") {
        return;
    }
    let dir = assets_dir();
    std::fs::create_dir_all(&dir).unwrap();
    for (name, _, mut shot) in shots() {
        let (img, logical_w) = match &mut shot {
            Shot::Popover(h) => (h.render().unwrap(), ocui_core::popover::WIDTH),
            Shot::Settings(h) => (h.render().unwrap(), super::settings_view::SIZE[0]),
        };
        // The image is the window at PPP pixels per point.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // reason: the window widths are small positive constants
        let want = (logical_w * PPP).round() as u32;
        assert_eq!(img.width(), want, "{name}");
        let path = dir.join(format!("{name}.png"));
        write_png(&path, img.width(), img.height(), img.as_raw());
        // The written file decodes to the same size.
        let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        let reader = dec.read_info().unwrap();
        assert_eq!(reader.info().width, want, "{name}");
    }
}
