//! Task 045: structural render tests. Each frame's shapes are read from `egui_kittest`'s
//! output: every text section's size, family and colour, and the colour of what is painted
//! under it (the filled rectangles painted before it that contain its centre, blended over the
//! panel colour). No pixels and no PNG snapshots: the assertions are the AC's values (Known
//! limit 6 of the task).

use std::time::Instant;

use egui::{Color32, FontFamily, Shape};
use egui_kittest::Harness;
use ocui_core::ipc::TunnelState;
use ocui_core::popover::PopoverModel;
use ocui_core::profile::{Auth, Profile, ProfileFields, ProfileId, ProfileInput, ProfileName};
use ocui_core::settings_model::live::LiveCard;
use ocui_core::settings_model::{
    JobResult, Outcome, PasswordStatus, SettingsMsg, SettingsState, SettingsTab, TotpStatus,
};
use ocui_core::theme::{
    Appearance, LARGE_TEXT, MIN_CONTRAST, MIN_CONTRAST_LARGE, Palette, Rgb, TEXT_PAIRS, contrast,
    palette,
};
use ocui_core::ui_model::{ProfileEntry, UiModel};

use super::theme::{self, ICON_FAMILY};
use super::{popover_view, settings_view};

/// Calls `f` on `shape` and, for a `Shape::Vec`, on each shape inside it, in paint order.
pub fn walk(shape: &Shape, f: &mut impl FnMut(&Shape)) {
    match shape {
        Shape::Vec(v) => {
            for s in v {
                walk(s, f);
            }
        }
        other => f(other),
    }
}

/// One text section as drawn.
#[derive(Debug, Clone)]
pub struct DrawnText {
    /// The text.
    pub text: String,
    /// The font size.
    pub size: f32,
    /// The font family.
    pub family: FontFamily,
    /// The text colour (premultiplied; alpha < 255 is a faded, disabled text).
    pub color: Color32,
    /// The colour under the text's centre.
    pub bg: Color32,
    /// The galley was elided (cut with `…` to its width).
    pub elided: bool,
    /// The galley's rect at its paint position (task 045.03).
    pub rect: egui::Rect,
    /// The galley's layout job asks for justified rows and it has more than one row, so egui
    /// stretched its rows to the wrap width (task 045.03).
    pub justified: bool,
}

/// `top` (premultiplied) over the opaque `under`.
fn over(top: Color32, under: Color32) -> Color32 {
    let a = f32::from(top.a()) / 255.0;
    let mix = |t: u8, u: u8| {
        let v = f32::from(t) + (1.0 - a) * f32::from(u);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=255 first"
        )]
        let out = v.round().clamp(0.0, 255.0) as u8;
        out
    };
    Color32::from_rgb(
        mix(top.r(), under.r()),
        mix(top.g(), under.g()),
        mix(top.b(), under.b()),
    )
}

/// Every text section of the frame `h` drew last, with what is under it (module docs).
pub fn drawn_texts<S>(h: &Harness<'_, S>) -> Vec<DrawnText> {
    let base = h.ctx.global_style().visuals.panel_fill;
    let mut fills: Vec<(egui::Rect, egui::Rect, Color32)> = Vec::new();
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        let clip = clipped.clip_rect;
        walk(&clipped.shape, &mut |shape| match shape {
            Shape::Rect(r) if r.fill.a() > 0 => fills.push((r.rect, clip, r.fill)),
            Shape::Text(t) => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                let centre = rect.center();
                if !clip.contains(centre) {
                    return;
                }
                let bg = fills
                    .iter()
                    .filter(|(r, c, _)| r.contains(centre) && c.contains(centre))
                    .fold(base, |acc, (_, _, f)| over(*f, acc));
                // A disabled control's painter fades the galley's vertices, not its job.
                let faded = t.galley.rows.iter().any(|r| {
                    r.row
                        .visuals
                        .mesh
                        .vertices
                        .iter()
                        .any(|v| v.color != Color32::PLACEHOLDER && v.color.a() < 255)
                });
                for sec in &t.galley.job.sections {
                    let text =
                        t.galley.job.text[sec.byte_range.start.0..sec.byte_range.end.0].to_owned();
                    if text.trim().is_empty() {
                        continue;
                    }
                    let mut color = t.override_text_color.unwrap_or(sec.format.color);
                    if color == Color32::PLACEHOLDER {
                        color = t.fallback_color;
                    }
                    if t.opacity_factor < 1.0 {
                        color = color.gamma_multiply(t.opacity_factor);
                    }
                    if faded && color.a() == 255 {
                        color = color.gamma_multiply(0.5);
                    }
                    out.push(DrawnText {
                        text,
                        size: sec.format.font_id.size,
                        family: sec.format.font_id.family.clone(),
                        color,
                        bg,
                        elided: t.galley.elided,
                        rect,
                        justified: t.galley.job.justify && t.galley.rows.len() > 1,
                    });
                }
            }
            _ => {}
        });
    }
    out
}

/// Every filled rectangle of the frame `h` drew last, in paint order, with its fill
/// (task 045.03: a card is found by its fill).
pub fn filled_rects<S>(h: &Harness<'_, S>) -> Vec<(egui::Rect, Color32)> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, &mut |shape| {
            if let Shape::Rect(r) = shape
                && r.fill.a() > 0
            {
                out.push((r.rect, r.fill));
            }
        });
    }
    out
}

const fn rgb(c: Color32) -> Rgb {
    Rgb(c.r(), c.g(), c.b())
}

/// Asserts the type scale and the contrast of every text in `texts` drawn with `p` (AC1, AC2):
/// size ≥ 12; contrast ≥ 4.5, or ≥ 3.0 at 24 points; each (text, background) pair is a pair of
/// `TEXT_PAIRS`. Exempt (closed list): faded text (alpha < 255: a disabled control, WCAG 1.4.3
/// exception) and the icon family (non-text glyphs).
fn assert_scale_and_contrast(name: &str, p: &Palette, texts: &[DrawnText]) {
    assert!(!texts.is_empty(), "{name}: no text");
    for t in texts {
        assert!(t.size >= 12.0, "{name}: {:?} at {}", t.text, t.size);
        if t.color.a() < 255 || t.family == FontFamily::Name(ICON_FAMILY.into()) {
            continue;
        }
        let c = contrast(rgb(t.color), rgb(t.bg));
        let min = if t.size >= LARGE_TEXT {
            MIN_CONTRAST_LARGE
        } else {
            MIN_CONTRAST
        };
        assert!(
            c >= min,
            "{name}: {:?} {:?} on {:?}: {c:.2}",
            t.text,
            t.color,
            t.bg
        );
        let listed = TEXT_PAIRS.iter().any(|(role, surfaces)| {
            theme::color(p.text_of(*role)) == t.color
                && surfaces
                    .iter()
                    .any(|s| theme::color(p.surface_of(*s)) == t.bg)
        });
        assert!(
            listed,
            "{name}: {:?} {:?} on {:?} is not a TEXT_PAIRS pair",
            t.text, t.color, t.bg
        );
    }
}

fn pid(n: usize) -> ProfileId {
    ProfileId::parse(&format!("aaaaaaaa-aaaa-4aaa-8aaa-{n:012}")).unwrap()
}

fn profiles() -> Vec<Profile> {
    profiles_of(&[
        ("Work", "vpn.example.com", "alice"),
        ("Home", "vpn.home.example", "alice"),
    ])
}

/// One Profile per `(name, server, username)` row, ids `pid(0)`, `pid(1)`, … in row order.
pub fn profiles_of(rows: &[(&str, &str, &str)]) -> Vec<Profile> {
    rows.iter()
        .enumerate()
        .map(|(i, (name, server, user))| {
            let fields = ProfileFields::parse(&ProfileInput {
                name: (*name).into(),
                server_url: (*server).into(),
                username: (*user).into(),
                reconnect_timeout_secs: Some(300),
                ..ProfileInput::default()
            })
            .unwrap();
            Profile::new(pid(i), fields)
        })
        .collect()
}

/// The menu model over both Profiles, `Work` connected.
fn connected_menu() -> (UiModel, Instant) {
    connected_menu_of(&profiles())
}

/// The menu model over `list`, its first Profile connected.
fn connected_menu_of(list: &[Profile]) -> (UiModel, Instant) {
    let t = Instant::now();
    let entries = list
        .iter()
        .map(|p| ProfileEntry {
            id: p.id(),
            name: ProfileName::try_from(p.fields().name().as_str()).unwrap(),
            auth: Auth::Password,
            address: None,
        })
        .collect();
    let mut m = UiModel::new(entries, false, t);
    let _ = m.on_state(
        TunnelState::Connected {
            profile_id: pid(0),
            ip: "10.0.0.7".parse().unwrap(),
            since: 0,
        },
        t,
        0,
    );
    (m, t)
}

/// The Settings state over `list` (ids `pid(0)`, … as [`profiles_of`] makes them): `pid(1)`
/// (when listed) has nothing stored; `pid(0)` is selected with a stored password and TOTP
/// secret; on `tab`.
pub fn settings_state_of(list: &[Profile], tab: SettingsTab) -> SettingsState {
    let list = list.to_vec();
    let (mut s, _) = SettingsState::new(list.clone(), Some(pid(0)));
    let worker = |outcome| {
        SettingsMsg::Worker(JobResult {
            list: list.clone(),
            read_only: None,
            outcome,
        })
    };
    let _ = s.update(worker(Outcome::Loaded));
    // The list is sorted by name: `Home` is selected first.
    let _ = s.update(worker(Outcome::Status {
        id: pid(1),
        status: PasswordStatus::NotStored,
        totp: TotpStatus::NotStored,
    }));
    let _ = s.update(SettingsMsg::Select(pid(0)));
    let _ = s.update(worker(Outcome::Status {
        id: pid(0),
        status: PasswordStatus::Stored,
        totp: TotpStatus::Stored,
    }));
    if tab != SettingsTab::Profiles {
        let _ = s.update(SettingsMsg::Tab(tab));
    }
    s
}

/// The Settings harness state.
pub struct Win {
    state: SettingsState,
    live: LiveCard,
}

fn settings_harness(tab: SettingsTab, appearance: Appearance) -> Harness<'static, Win> {
    settings_harness_of(&profiles(), tab, appearance, 1.0)
}

/// The Settings window over `list` (its first Profile connected and selected) on `tab`, in
/// `appearance`, at `ppp` pixels per point.
pub fn settings_harness_of(
    list: &[Profile],
    tab: SettingsTab,
    appearance: Appearance,
    ppp: f32,
) -> Harness<'static, Win> {
    let (m, t) = connected_menu_of(list);
    let live = LiveCard::of(&m.view(t));
    let mut h = Harness::builder()
        .with_size(egui::vec2(settings_view::SIZE[0], settings_view::SIZE[1]))
        .with_pixels_per_point(ppp)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, w: &mut Win| {
                let view = w.state.view();
                let live = w.live.clone();
                let _ = settings_view::draw_window(ui, &view, w.state.edit(), Some(true), &live);
            },
            Win {
                state: settings_state_of(list, tab),
                live,
            },
        );
    // The harness sets its own theme while building: the appearance goes on after it.
    let _ = theme::apply(&h.ctx, appearance);
    h.run();
    h
}

/// The popover harness state.
pub struct Pop {
    model: PopoverModel,
}

fn popover_harness(appearance: Appearance) -> Harness<'static, Pop> {
    popover_harness_of(&profiles(), appearance, 1.0)
}

/// The popover over `list` (its first Profile connected) in `appearance`, at `ppp` pixels per
/// point.
pub fn popover_harness_of(
    list: &[Profile],
    appearance: Appearance,
    ppp: f32,
) -> Harness<'static, Pop> {
    let (mut m, t) = connected_menu_of(list);
    // Task 045.01: the rows' second lines and the `Default` pill are in the frame.
    m.set_profiles(list.iter().map(ProfileEntry::of).collect(), false);
    m.set_default(Some(pid(0)));
    let model = PopoverModel::of(&m.view(t));
    let height = model.height();
    let mut h = Harness::builder()
        .with_size(egui::vec2(ocui_core::popover::WIDTH, height))
        .with_pixels_per_point(ppp)
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, s: &mut Pop| {
                let h = s.model.list_height(s.model.height());
                let _ = popover_view::draw(ui, &s.model, h);
            },
            Pop { model },
        );
    let _ = theme::apply(&h.ctx, appearance);
    h.run();
    h
}

const APPEARANCES: [Appearance; 2] = [Appearance::Dark, Appearance::Light];

/// AC1, §13 line 2: in the Profiles, General and popover frames, dark and light, no text is
/// under 12 points, body text is 15, and the titles are 24 (detail, General) and 22 (list).
#[test]
fn frame_text_scale() {
    for a in APPEARANCES {
        let profiles = drawn_texts(&settings_harness(SettingsTab::Profiles, a));
        let general = drawn_texts(&settings_harness(SettingsTab::General, a));
        let pop = drawn_texts(&popover_harness(a));
        for (name, texts) in [
            ("profiles", &profiles),
            ("general", &general),
            ("popover", &pop),
        ] {
            assert!(texts.iter().all(|t| t.size >= 12.0), "{name} {a:?}");
            assert!(
                texts.iter().any(|t| (t.size - 15.0).abs() < 0.01),
                "{name} {a:?}: no body text"
            );
        }
        let size_of =
            |texts: &[DrawnText], s: &str| texts.iter().find(|t| t.text == s).map(|t| t.size);
        assert_eq!(size_of(&profiles, "Work"), Some(15.0), "{a:?}");
        assert!(
            profiles
                .iter()
                .any(|t| t.text == "Work" && (t.size - 24.0).abs() < 0.01),
            "{a:?}: detail title"
        );
        assert_eq!(
            size_of(&profiles, "Profiles"),
            Some(15.0),
            "{a:?}: sidebar item"
        );
        assert!(
            profiles
                .iter()
                .any(|t| t.text == "Profiles" && (t.size - 22.0).abs() < 0.01),
            "{a:?}: list title"
        );
        assert_eq!(size_of(&general, "STARTUP"), Some(12.0), "{a:?}");
        assert!(
            general
                .iter()
                .any(|t| t.text == "General" && (t.size - 24.0).abs() < 0.01),
            "{a:?}: General title"
        );
        assert_eq!(size_of(&pop, "PROFILES"), Some(12.0), "{a:?}");
    }
}

/// AC2: every text of the three frames, dark and light, reaches 4.5:1 (3:1 at 24 points) on
/// what is drawn under it, and each pair is a `TEXT_PAIRS` pair of that palette.
#[test]
fn frame_text_contrast() {
    for a in APPEARANCES {
        let p = palette(a);
        assert_scale_and_contrast(
            "profiles",
            p,
            &drawn_texts(&settings_harness(SettingsTab::Profiles, a)),
        );
        assert_scale_and_contrast(
            "general",
            p,
            &drawn_texts(&settings_harness(SettingsTab::General, a)),
        );
        assert_scale_and_contrast("popover", p, &drawn_texts(&popover_harness(a)));
    }
}

/// AC5, §13 line 5: one harness per view; `apply` of the other appearance repaints the same
/// context with the other palette (no new window).
#[test]
fn appearance_switch_repaints_without_reopen() {
    let mut h = settings_harness(SettingsTab::Profiles, Appearance::Dark);
    assert!(h.ctx.global_style().visuals.dark_mode);
    let dark = palette(Appearance::Dark);
    let light = palette(Appearance::Light);
    let colours = |h: &Harness<'_, Win>| -> Vec<Color32> {
        drawn_texts(h).into_iter().map(|t| t.color).collect()
    };
    assert_eq!(
        h.ctx.global_style().visuals.panel_fill,
        theme::color(dark.window_bg)
    );
    assert!(colours(&h).contains(&theme::color(dark.text)));
    assert!(theme::apply(&h.ctx, Appearance::Light));
    h.run();
    assert_eq!(
        h.ctx.global_style().visuals.panel_fill,
        theme::color(light.window_bg)
    );
    assert!(colours(&h).contains(&theme::color(light.text)));
    assert!(!colours(&h).contains(&theme::color(dark.text)));

    let mut h = popover_harness(Appearance::Light);
    let colours = |h: &Harness<'_, Pop>| -> Vec<Color32> {
        drawn_texts(h).into_iter().map(|t| t.color).collect()
    };
    assert!(colours(&h).contains(&theme::color(light.text)));
    assert!(theme::apply(&h.ctx, Appearance::Dark));
    h.run();
    assert!(colours(&h).contains(&theme::color(dark.text)));
    assert!(!colours(&h).contains(&theme::color(light.text)));
}

/// Task 045.01 (T15, plan review N2): the new popover texts, dark and light: the `Last
/// connected` subtitle (13 pt), the `Default` pill (12 pt), the monospace second lines (13 pt),
/// each at least 12 points and at its contrast on what is drawn under it.
#[test]
fn popover_045_01_texts_scale_and_contrast() {
    let (mut m, t) = connected_menu();
    m.set_profiles(profiles().iter().map(ProfileEntry::of).collect(), false);
    m.set_default(Some(pid(0)));
    let _ = m.on_state(TunnelState::Idle {}, t, 0);
    let model = PopoverModel::of(&m.view(t));
    assert_eq!(
        model.subtitle.as_deref(),
        Some("Last connected just now · Work")
    );
    for a in APPEARANCES {
        let mut h = Harness::builder()
            .with_size(egui::vec2(ocui_core::popover::WIDTH, model.height()))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, s: &mut Pop| {
                    let h = s.model.list_height(s.model.height());
                    let _ = popover_view::draw(ui, &s.model, h);
                },
                Pop {
                    model: model.clone(),
                },
            );
        let _ = theme::apply(&h.ctx, a);
        h.run();
        let texts = drawn_texts(&h);
        let size_of = |s: &str| texts.iter().find(|t| t.text == s).map(|t| t.size);
        assert_eq!(
            size_of("Last connected just now · Work"),
            Some(13.0),
            "{a:?}"
        );
        assert_eq!(size_of(popover_view::DEFAULT_PILL), Some(12.0), "{a:?}");
        let line = texts
            .iter()
            .find(|t| t.text == "vpn.example.com · alice")
            .expect("second line");
        assert_eq!(line.family, FontFamily::Monospace, "{a:?}");
        assert!((line.size - 13.0).abs() < 0.01, "{a:?}");
        assert_scale_and_contrast("popover 045.01", palette(a), &texts);
    }
}
