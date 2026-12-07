//! Task 043 T6–T10, T16, T18, T19, T28, T35: the popover's state table, keys, placement, item
//! mapping and size.

use std::time::{Duration, Instant};

use super::*;
use crate::hotkey::Shortcut;
use crate::ipc::TunnelState;
use crate::profile::{Auth, ProfileId, ProfileName};
use crate::ui_model::{AnimFrame, Card, ProfileEntry, ProfileInfo, SwitchVerb, UiModel};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn pid(n: usize) -> ProfileId {
    id(&format!("aaaaaaaa-aaaa-4aaa-8aaa-{n:012}"))
}

fn entries(n: usize) -> Vec<ProfileEntry> {
    (0..n)
        .map(|i| ProfileEntry {
            id: pid(i),
            name: ProfileName::try_from(format!("P{i:02}").as_str()).unwrap(),
            auth: Auth::Password,
            address: None,
        })
        .collect()
}

fn idle_model(n: usize) -> PopoverModel {
    let t = Instant::now();
    let mut m = UiModel::new(entries(n), false, t);
    let _ = m.on_state(TunnelState::Idle {}, t, 0);
    PopoverModel::of(&m.view(t))
}

const ALL_INPUTS: [PopoverInput; 8] = [
    PopoverInput::TrayClick,
    PopoverInput::Activate,
    PopoverInput::Escape,
    PopoverInput::FocusLost,
    PopoverInput::Chosen,
    PopoverInput::SleepWake,
    PopoverInput::DisplayChanged,
    PopoverInput::WindowFailed,
];

/// T6 (AC 3, §13 state pairs): every (state, input) pair against the module table.
#[test]
fn state_table_every_pair() {
    let now = Instant::now();
    let closed = PopoverState::default();
    for input in ALL_INPUTS {
        let mut s = closed;
        let out = s.on(input, now);
        let (want_state, want_out) = match input {
            PopoverInput::TrayClick | PopoverInput::Activate => {
                (PopoverState::Open, PopoverOutput::Open)
            }
            _ => (closed, PopoverOutput::Nothing),
        };
        assert_eq!((s, out), (want_state, want_out), "closed × {input:?}");

        let mut s = PopoverState::Open;
        let out = s.on(input, now);
        let (want_state, want_out) = match input {
            PopoverInput::Activate => (PopoverState::Open, PopoverOutput::Focus),
            PopoverInput::FocusLost => (
                PopoverState::Closed {
                    focus_closed_at: Some(now),
                },
                PopoverOutput::Close,
            ),
            _ => (closed, PopoverOutput::Close),
        };
        assert_eq!((s, out), (want_state, want_out), "open × {input:?}");
    }
    assert!(PopoverState::Open.is_open());
    assert!(!closed.is_open());
}

/// T7 (P1): a click within `REOPEN_GRACE` of a focus-loss close is the closing click; the
/// next one opens; one at the boundary opens.
#[test]
fn click_right_after_focus_loss_close_stays_closed() {
    let t = Instant::now();
    let mut s = PopoverState::Open;
    assert_eq!(s.on(PopoverInput::FocusLost, t), PopoverOutput::Close);
    let just = t + Duration::from_millis(299);
    assert_eq!(REOPEN_GRACE, Duration::from_millis(300));
    assert_eq!(s.on(PopoverInput::TrayClick, just), PopoverOutput::Nothing);
    assert_eq!(s, PopoverState::default());
    assert_eq!(s.on(PopoverInput::TrayClick, just), PopoverOutput::Open);

    let mut s = PopoverState::Open;
    let _ = s.on(PopoverInput::FocusLost, t);
    assert_eq!(
        s.on(PopoverInput::TrayClick, t + REOPEN_GRACE),
        PopoverOutput::Open
    );
    // Activate opens whatever the grace.
    let mut s = PopoverState::Open;
    let _ = s.on(PopoverInput::FocusLost, t);
    assert_eq!(s.on(PopoverInput::Activate, t), PopoverOutput::Open);
    // Esc closes without the grace.
    let mut s = PopoverState::Open;
    let _ = s.on(PopoverInput::Escape, t);
    assert_eq!(s.on(PopoverInput::TrayClick, t), PopoverOutput::Open);
}

fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

fn mon(x: f64, y: f64, w: f64, h: f64, scale: f64) -> Monitor {
    Monitor {
        rect: r(x, y, w, h),
        scale,
    }
}

/// T8 (AC 3): centred under the icon, 4 points below it.
#[test]
fn click_opens_under_the_icon() {
    let p = place(
        Some(r(1000.0, 0.0, 44.0, 48.0)),
        320.0,
        300.0,
        &[mon(0.0, 0.0, 3024.0, 1964.0, 2.0)],
    );
    assert_eq!(
        p,
        Placement {
            x: 351.0,
            y: 28.0,
            h: 300.0
        }
    );
}

fn assert_inside(p: Placement, w: f64, t: Rect, ctx: &str) {
    assert!(p.x >= t.x + MARGIN - 1e-9, "{ctx}: x {p:?}");
    assert!(p.x + w <= t.x + t.w - MARGIN + 1e-9, "{ctx}: right {p:?}");
    assert!(p.y >= t.y - 1e-9, "{ctx}: y {p:?}");
    assert!(
        p.y + p.h <= t.y + t.h - MARGIN + 1e-9,
        "{ctx}: bottom {p:?}"
    );
}

/// T9 (AC 8, §8 multiple displays and auto-hidden menu bar): clamped on the monitor under the
/// icon at each edge, across monitors and scales, and with no icon or no monitor; a rect outside
/// every menu-bar band (below it, above the top, flush right, between monitors) takes the
/// top-right default (task 043.02 D7).
#[test]
fn placement_clamped_at_each_edge() {
    let main = mon(0.0, 0.0, 2880.0, 1800.0, 2.0); // 1440 × 900 points
    let main_l = r(0.0, 0.0, 1440.0, 900.0);
    let right_1x = mon(2880.0, 0.0, 1920.0, 1080.0, 1.0); // logical (2880.., 1920 × 1080)
    let right_l = r(2880.0, 0.0, 1920.0, 1080.0);
    let left_1x = mon(-1920.0, 0.0, 1920.0, 1080.0, 1.0);
    let left_l = r(-1920.0, 0.0, 1920.0, 1080.0);
    let w = 320.0;
    let cases: [(&str, Rect, Vec<Monitor>, Rect); 6] = [
        ("left edge", r(0.0, 0.0, 40.0, 48.0), vec![main], main_l),
        // "right edge", "bottom edge" and "above the top" lie outside every band: they take the
        // top-right default of `main` (task 043.02 D7), still inside it.
        ("right edge", r(2840.0, 0.0, 40.0, 48.0), vec![main], main_l),
        (
            "bottom edge",
            r(1000.0, 3500.0, 40.0, 48.0),
            vec![main],
            main_l,
        ),
        (
            "above the top (auto-hidden bar)",
            r(1000.0, -60.0, 40.0, 48.0),
            vec![main],
            main_l,
        ),
        (
            "second monitor, 1×, right of a 2× one",
            r(4700.0, 0.0, 22.0, 24.0),
            vec![main, right_1x],
            right_l,
        ),
        (
            "1× monitor left of a 2× one",
            r(-1900.0, 0.0, 22.0, 24.0),
            vec![left_1x, main],
            left_l,
        ),
    ];
    for (ctx, icon, monitors, target) in cases {
        let p = place(Some(icon), w, 400.0, &monitors);
        assert_inside(p, w, target, ctx);
        assert!((p.h - 400.0).abs() < 1e-9, "{ctx}");
    }
    // Between two monitors (a gap, on neither band): the first monitor's top-right default
    // (task 043.02 D7).
    let gap = [main, mon(3000.0, 0.0, 1000.0, 1000.0, 1.0)];
    let p = place(Some(r(2980.0, 0.0, 20.0, 24.0)), w, 300.0, &gap);
    assert_eq!(
        p,
        Placement {
            x: 1440.0 - MARGIN - w,
            y: MENU_BAR_H,
            h: 300.0
        },
        "between"
    );
    // Taller than the monitor: the height shrinks to fit.
    let p = place(Some(r(1000.0, 0.0, 40.0, 48.0)), w, 2000.0, &[main]);
    assert!((p.h - (900.0 - 2.0 * MARGIN)).abs() < 1e-9, "{p:?}");
    assert_inside(p, w, main_l, "tall");
    // Wider than the monitor: its left margin.
    let small = [mon(0.0, 0.0, 300.0, 600.0, 1.0)];
    let p = place(Some(r(100.0, 0.0, 20.0, 24.0)), w, 200.0, &small);
    assert!((p.x - MARGIN).abs() < 1e-9, "{p:?}");
    // No icon rect (Activate before any click): top-right of the first monitor.
    let p = place(None, w, 300.0, &[main, right_1x]);
    assert!((p.x - (1440.0 - MARGIN - w)).abs() < 1e-9, "{p:?}");
    assert!((p.y - MENU_BAR_H).abs() < 1e-9, "{p:?}");
    // No monitor: no band holds the icon, so the no-rect, no-monitor default (task 043.02 D7).
    let p = place(Some(r(500.0, 0.0, 20.0, 24.0)), w, 300.0, &[]);
    assert_eq!(
        p,
        Placement {
            x: MARGIN,
            y: MENU_BAR_H,
            h: 300.0
        }
    );
}

/// T10 (AC 6, G4): all six key pairs.
#[test]
fn key_table_closed() {
    use KeyCommand::{Choose, Close};
    for (key, cmd, want) in [
        (PopKey::Escape, false, Some(Close)),
        (PopKey::Escape, true, Some(Close)),
        (PopKey::Comma, true, Some(Choose(MenuId::Settings))),
        (PopKey::Q, true, Some(Choose(MenuId::Quit))),
        (PopKey::Comma, false, None),
        (PopKey::Q, false, None),
    ] {
        assert_eq!(key_command(key, cmd), want, "{key:?} {cmd}");
    }
}

fn it(id: MenuId, label: &str, enabled: bool, checked: bool) -> ItemSpec {
    ItemSpec::item(id, label, enabled, checked)
}

/// A view holding one item of each `MenuId` (and a separator).
fn every_item_view() -> View {
    let s = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap();
    View {
        icon: IconKind::Connected,
        frame: AnimFrame::A,
        status: "Work · 10.0.0.2 · up 5m".to_owned(),
        items: vec![
            it(MenuId::Status, "Work · 10.0.0.2 · up 5m", false, false),
            it(MenuId::HelperAction, "Update Helper…", true, false),
            it(
                MenuId::HelperNote,
                "Helper install failed (exit 3)",
                false,
                false,
            ),
            it(MenuId::Traffic, "↓ 1 KB  ↑ 2 KB", false, false),
            it(MenuId::Note, "Password not saved", false, false),
            it(MenuId::HotkeyNote, "No default Profile", false, false),
            it(MenuId::CancelSignIn, "Cancel sign-in", true, false),
            it(MenuId::KillSwitchOff, "Turn Off Kill Switch", false, false),
            ItemSpec::Separator,
            it(
                MenuId::NoProfiles,
                "No Profiles — open Settings…",
                false,
                false,
            ),
            it(MenuId::Profile(id(P1)), "Disconnect ★ Work", true, true),
            it(MenuId::Profile(id(P2)), "Home", false, false),
            it(MenuId::Disconnect, "Disconnect", true, false),
            ItemSpec::Separator,
            it(MenuId::Settings, "Settings…", true, false),
            it(MenuId::ViewLogs, "View logs", true, false),
            it(MenuId::Quit, "Quit", true, false),
        ],
        hint: Some((MenuId::Profile(id(P1)), s)),
        card: Card {
            title: "Connected",
            fields: Vec::new(),
            switch: Switch {
                on: true,
                enabled: true,
                target: Some(MenuId::Profile(id(P1))),
                verb: SwitchVerb::Disconnect,
            },
            marked: Some((id(P1), Dot::Up)),
            subtitle: None,
            traffic: None,
            subtitle_label: None,
            action: None,
        },
        empty: Some(EmptyKind::NoProfiles),
        profiles: vec![ProfileInfo {
            id: id(P1),
            shown: "Work".to_owned(),
            trailing: Some("Disconnect"),
            default: true,
            line: Some("vpn.example.com · alice".to_owned()),
        }],
    }
}

fn row(id: MenuId, label: &str, enabled: bool, shortcut: Option<&str>) -> Row {
    Row {
        id,
        label: label.to_owned(),
        enabled,
        shortcut: shortcut.map(str::to_owned),
    }
}

/// T16 (AC 6, §13 item line), T18 core part: each item lands in its table place; `Traffic` and
/// separators are dropped; the footer carries ⌘, and ⌘Q; the hint row carries the hotkey.
#[test]
fn item_mapping_closed_table() {
    let v = every_item_view();
    let m = PopoverModel::of(&v);
    assert_eq!(m.title, "Connected");
    assert_eq!(m.icon, IconKind::Connected);
    assert_eq!(m.status, v.status);
    assert_eq!(m.switch, v.card.switch);
    assert_eq!(
        m.actions,
        [
            row(MenuId::HelperAction, "Update Helper…", true, None),
            row(MenuId::CancelSignIn, "Cancel sign-in", true, None),
            row(MenuId::KillSwitchOff, "Turn Off Kill Switch", false, None),
            row(MenuId::Settings, ADD_PROFILE, true, None),
        ]
    );
    assert_eq!(
        m.notes,
        [
            "Helper install failed (exit 3)",
            "Password not saved",
            "No default Profile"
        ]
    );
    let hotkey = Shortcut::parse("ctrl+alt+cmd+KeyV").unwrap().label();
    assert_eq!(
        m.profiles,
        [
            ProfileRow {
                row: row(
                    MenuId::Profile(id(P1)),
                    "Disconnect ★ Work",
                    true,
                    Some(&hotkey)
                ),
                dot: Dot::Up,
                shown: "Work".to_owned(),
                trailing: Some("Disconnect"),
                default: true,
                line: Some("vpn.example.com · alice".to_owned()),
            },
            // No `View::profiles` entry: the label as shown, no pill, no second line.
            ProfileRow {
                row: row(MenuId::Profile(id(P2)), "Home", false, None),
                dot: Dot::Off,
                shown: "Home".to_owned(),
                trailing: None,
                default: false,
                line: None,
            },
            ProfileRow {
                row: row(MenuId::Disconnect, "Disconnect", true, None),
                dot: Dot::Up,
                shown: "Disconnect".to_owned(),
                trailing: None,
                default: false,
                line: None,
            },
        ]
    );
    assert_eq!(
        m.footer,
        [
            row(MenuId::Settings, "Settings…", true, Some("⌘,")),
            row(MenuId::ViewLogs, "View logs", true, None),
            row(MenuId::Quit, "Quit", true, Some("⌘Q")),
        ]
    );
    let all_labels: Vec<&str> = m
        .actions
        .iter()
        .chain(m.footer.iter())
        .chain(m.profiles.iter().map(|p| &p.row))
        .map(|r| r.label.as_str())
        .chain(m.notes.iter().map(String::as_str))
        .collect();
    assert!(!all_labels.contains(&"↓ 1 KB  ↑ 2 KB"), "Traffic dropped");
}

/// T18 (§8 no Profiles): `Add Profile…` sends `Settings`; unreadable Profiles give a note.
#[test]
fn no_profiles_add_profile_row_opens_settings() {
    let t = Instant::now();
    let m = UiModel::new(Vec::new(), false, t);
    let p = PopoverModel::of(&m.view(t));
    assert_eq!(p.actions, [row(MenuId::Settings, ADD_PROFILE, true, None)]);
    assert_eq!(p.profiles.len(), 0);
    assert_eq!(p.notes.len(), 0);
    let m = UiModel::new(Vec::new(), true, t);
    let p = PopoverModel::of(&m.view(t));
    assert_eq!(p.actions.len(), 0);
    assert_eq!(p.notes, ["Profiles could not be read"]);
}

/// T19 (§8 more than 8 Profiles): the height stops growing at 8 Profile rows.
#[test]
fn height_caps_at_eight_profile_rows() {
    let h7 = idle_model(7).height();
    let h8 = idle_model(8).height();
    let h12 = idle_model(12).height();
    assert!(h7 < h8, "{h7} {h8}");
    assert!((h8 - h12).abs() < f32::EPSILON, "{h8} {h12}");
    assert!((h8 - h7 - ROW_H).abs() < 1e-3);
    assert_eq!(idle_model(12).profiles.len(), 12);
}

/// T35: a clamped window shrinks only the list, never below one row; the `Disconnect` row
/// counts as a Profile row.
#[test]
fn clamped_window_shrinks_only_the_list() {
    let m = idle_model(12);
    let full = 8.0 * ROW_H;
    assert!((m.list_height(m.height()) - full).abs() < 1e-3);
    assert!((m.list_height(m.height() + 50.0) - full).abs() < 1e-3);
    assert!((m.list_height(m.height() - 40.0) - (full - 40.0)).abs() < 1e-3);
    assert!((m.list_height(10.0) - ROW_H).abs() < 1e-3);
    assert!(idle_model(0).list_height(10.0).abs() < f32::EPSILON);
    let t = Instant::now();
    let mut u = UiModel::new(entries(2), false, t);
    let _ = u.on_state(
        TunnelState::Connecting {
            profile_id: id("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9"),
        },
        t,
        0,
    );
    let p = PopoverModel::of(&u.view(t));
    assert_eq!(p.profiles.len(), 3);
    assert_eq!(p.profiles[2].row.id, MenuId::Disconnect);
}

/// T28 (§8 opened while connecting): the model follows the view, so the tray redraws on a
/// state change.
#[test]
fn model_follows_view_changes() {
    let t = Instant::now();
    let mut u = UiModel::new(entries(1), false, t);
    let _ = u.on_state(TunnelState::Connecting { profile_id: pid(0) }, t, 0);
    let a = PopoverModel::of(&u.view(t));
    let _ = u.on_state(
        TunnelState::Connected {
            profile_id: pid(0),
            ip: "10.0.0.9".parse().unwrap(),
            since: 0,
        },
        t,
        0,
    );
    let b = PopoverModel::of(&u.view(t));
    assert_ne!(a, b);
    assert_eq!((a.title, b.title), ("Connecting", "Connected"));
    assert_eq!(a.fields.len(), 0);
    assert_eq!(b.fields.len(), 3);
    assert_eq!(b.profiles[0].dot, Dot::Up);
    assert_eq!(a.profiles[0].dot, Dot::Busy);
    // The same view gives the same model (no redraw).
    assert_eq!(b, PopoverModel::of(&u.view(t)));
}

/// Task 043 round 2 F1: with a 2× laptop and a 1× external display, the icon (tray-icon's rect:
/// logical × its own screen's scale) is placed on its own display in every layout, whatever the
/// monitor order (layouts A–G of the round 1 review; winit's monitor rects are logical × their
/// own scale).
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table of display layouts")]
fn mixed_scale_layouts_place_on_the_icon_display() {
    // `rect` in logical points on a monitor of `scale`, as physical pixels.
    let phys =
        |x: f64, y: f64, w: f64, h: f64, scale: f64| r(x * scale, y * scale, w * scale, h * scale);
    let screen = |x: f64, y: f64, w: f64, h: f64, scale: f64| Monitor {
        rect: phys(x, y, w, h, scale),
        scale,
    };
    let laptop = screen(0.0, 0.0, 1440.0, 900.0, 2.0);
    let laptop_l = r(0.0, 0.0, 1440.0, 900.0);
    let below = screen(0.0, 900.0, 1920.0, 1080.0, 1.0);
    let right_small = screen(1440.0, 0.0, 1280.0, 1024.0, 1.0);
    let right_wide = screen(1440.0, 0.0, 1920.0, 1080.0, 1.0);
    let above = screen(0.0, -1080.0, 1920.0, 1080.0, 1.0);
    let icon1 = |x: f64, y: f64| phys(x, y, 22.0, 24.0, 1.0);
    let icon2 = |x: f64, y: f64| phys(x, y, 22.0, 24.0, 2.0);
    let cases: Vec<(&str, Rect, Vec<Monitor>, Rect)> = vec![
        (
            "A below",
            icon1(1800.0, 900.0),
            vec![laptop, below],
            r(0.0, 900.0, 1920.0, 1080.0),
        ),
        (
            "B right 1280",
            icon1(2600.0, 0.0),
            vec![laptop, right_small],
            r(1440.0, 0.0, 1280.0, 1024.0),
        ),
        (
            "C right 1920",
            icon1(3200.0, 0.0),
            vec![laptop, right_wide],
            r(1440.0, 0.0, 1920.0, 1080.0),
        ),
        (
            "D above",
            icon1(1800.0, -1080.0),
            vec![laptop, above],
            r(0.0, -1080.0, 1920.0, 1080.0),
        ),
        (
            "E on the laptop",
            icon2(1300.0, 0.0),
            vec![laptop, right_wide],
            laptop_l,
        ),
        (
            "E on the laptop, external first",
            icon2(1300.0, 0.0),
            vec![right_wide, laptop],
            laptop_l,
        ),
        (
            "F A, external first",
            icon1(1800.0, 900.0),
            vec![below, laptop],
            r(0.0, 900.0, 1920.0, 1080.0),
        ),
        (
            "B, external first",
            icon1(2600.0, 0.0),
            vec![right_small, laptop],
            r(1440.0, 0.0, 1280.0, 1024.0),
        ),
        (
            "G 2× between two 1×",
            icon2(3000.0, 0.0),
            vec![
                screen(0.0, 0.0, 1920.0, 1080.0, 1.0),
                screen(1920.0, 0.0, 1440.0, 900.0, 2.0),
                screen(3360.0, 0.0, 1920.0, 1080.0, 1.0),
            ],
            r(1920.0, 0.0, 1440.0, 900.0),
        ),
    ];
    for (ctx, icon, monitors, target) in cases {
        let p = place(Some(icon), 320.0, 300.0, &monitors);
        assert_inside(p, 320.0, target, ctx);
        // Directly under the icon: its bottom plus the gap (the band top is the display's top).
        assert!(
            (p.y - (target.y + 24.0 + ICON_GAP)).abs() < 1e-9,
            "{ctx}: {p:?}"
        );
    }
    // The review's probe, verbatim.
    let laptop = Monitor {
        rect: Rect {
            x: 0.0,
            y: 0.0,
            w: 2880.0,
            h: 1800.0,
        },
        scale: 2.0,
    };
    let below = Monitor {
        rect: Rect {
            x: 0.0,
            y: 900.0,
            w: 1920.0,
            h: 1080.0,
        },
        scale: 1.0,
    };
    let p = place(
        Some(Rect {
            x: 1800.0,
            y: 900.0,
            w: 22.0,
            h: 24.0,
        }),
        320.0,
        300.0,
        &[laptop, below],
    );
    assert!(p.y >= 900.0, "{p:?}");
}

/// Task 043.01 D3 (AC 2): on the primary screen the popover's top stays below the menu bar
/// (both sides of the boundary), its bottom inside the visible area; other screens are unchanged.
#[test]
fn inside_visible_area_top_and_other_screens() {
    let primary = r(0.0, 0.0, 1512.0, 982.0);
    let visible = r(0.0, 37.0, 1512.0, 945.0); // bar 37, Dock hidden
    let at = |y: f64, h: f64| Placement { x: 1184.0, y, h };
    // bar 37 → the lowest top is 37 + ICON_GAP = 41.
    for (y, want) in [(26.0, 41.0), (40.9, 41.0), (41.0, 41.0), (60.0, 60.0)] {
        assert_eq!(
            inside_visible_area(at(y, 242.0), 320.0, primary, visible),
            at(want, 242.0),
            "y {y}"
        );
    }
    // The height is cut so the bottom stays MARGIN inside the visible area.
    let tall = inside_visible_area(at(26.0, 2000.0), 320.0, primary, visible);
    assert_eq!(tall, at(41.0, 982.0 - MARGIN - 41.0));
    // A placement whose left edge is off the primary screen, or a non-primary area: unchanged.
    let off = Placement {
        x: 1600.0,
        y: 26.0,
        h: 242.0,
    };
    for (what, area, p) in [
        ("right of primary", primary, off),
        ("area right", r(1512.0, 0.0, 1920.0, 1080.0), off),
        (
            "area above",
            r(0.0, -1080.0, 1920.0, 1080.0),
            at(-1000.0, 242.0),
        ),
    ] {
        assert_eq!(inside_visible_area(p, 320.0, area, visible), p, "{what}");
    }
}

/// Task 043.01 review r1 F2 (AC 2): with the Dock left, right or at the bottom, the item parked
/// (K1), shown or without a rect, and a short or tall popover, the placed popover lies inside the
/// primary screen's visible area with `MARGIN` (top: `ICON_GAP` under the bar).
#[test]
fn popover_inside_the_visible_area_with_the_dock_on_any_edge() {
    let mon = [mon(0.0, 0.0, 3024.0, 1964.0, 2.0)];
    let primary = r(0.0, 0.0, 1512.0, 982.0);
    let docks = [
        ("Dock left", r(70.0, 37.0, 1442.0, 945.0)),
        ("Dock right", r(0.0, 37.0, 1442.0, 945.0)),
        ("Dock bottom", r(0.0, 37.0, 1512.0, 875.0)),
    ];
    let icons = [
        ("parked", Some(r(2948.0, 0.0, 76.0, 44.0))),
        ("shown", Some(r(1838.0, 0.0, 76.0, 66.0))),
        ("no rect", None),
    ];
    for (dock, v) in docks {
        for (icon, rect) in icons {
            for h in [242.0, 900.0] {
                let ctx = format!("{dock}, {icon}, h {h}");
                let p = inside_visible_area(place(rect, 320.0, h, &mon), 320.0, primary, v);
                assert!(p.x >= v.x + MARGIN - 1e-9, "{ctx}: left {p:?}");
                assert!(
                    p.x + 320.0 <= v.x + v.w - MARGIN + 1e-9,
                    "{ctx}: right {p:?}"
                );
                assert!(p.y >= v.y + ICON_GAP - 1e-9, "{ctx}: top {p:?}");
                assert!(
                    p.y + p.h <= v.y + v.h - MARGIN + 1e-9,
                    "{ctx}: bottom {p:?}"
                );
                assert!(p.h > 0.0, "{ctx}: height {p:?}");
                if h < 300.0 {
                    assert!(
                        (p.h - h).abs() < 1e-9,
                        "{ctx}: a short popover keeps its height"
                    );
                }
            }
        }
    }
}

/// The developer's notch Mac: 3024 × 1964 pixels at 2× (1512 × 982 points).
fn notch_mac() -> Monitor {
    mon(0.0, 0.0, 3024.0, 1964.0, 2.0)
}

/// Task 043.02 D3 (AC 3, AC 5): the menu-bar band rule, both sides of each edge, every field
/// NaN, bad scales, no monitor, and the display layouts of task 043.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table of rects")]
fn in_menu_bar_table() {
    let m = [notch_mac()];
    // A rect given in points on the 2× monitor, as physical pixels.
    let pt = |x: f64, y: f64, w: f64, h: f64| r(x * 2.0, y * 2.0, w * 2.0, h * 2.0);
    let nan = f64::NAN;
    let cases: Vec<(&str, Rect, bool)> = vec![
        ("shown (R2)", r(1838.0, 0.0, 76.0, 66.0), true),
        (
            "parked below the bar (R4)",
            r(0.0, 1964.0, 76.0, 44.0),
            false,
        ),
        (
            "parked below the bar (R1)",
            r(0.0, 1932.0, 76.0, 44.0),
            false,
        ),
        ("parked flush right (R3)", r(2948.0, 0.0, 76.0, 44.0), false),
        (
            "right edge 1512 - 1.01",
            pt(1512.0 - 1.01 - 38.0, 0.0, 38.0, 22.0),
            true,
        ),
        (
            "right edge 1512 - 0.99",
            pt(1512.0 - 0.99 - 38.0, 0.0, 38.0, 22.0),
            false,
        ),
        ("left -1.0", pt(-1.0, 0.0, 38.0, 22.0), true),
        ("left -1.01", pt(-1.01, 0.0, 38.0, 22.0), false),
        ("top -1.0", pt(900.0, -1.0, 38.0, 22.0), true),
        ("top -1.01", pt(900.0, -1.01, 38.0, 22.0), false),
        ("bottom 45.0", pt(900.0, 7.0, 38.0, 38.0), true),
        ("bottom 45.01", pt(900.0, 7.01, 38.0, 38.0), false),
        ("w 0", r(1838.0, 0.0, 0.0, 66.0), false),
        ("h 0", r(1838.0, 0.0, 76.0, 0.0), false),
        ("w -1", r(1838.0, 0.0, -1.0, 66.0), false),
        ("x NaN", r(nan, 0.0, 76.0, 66.0), false),
        ("y NaN", r(1838.0, nan, 76.0, 66.0), false),
        ("w NaN", r(1838.0, 0.0, nan, 66.0), false),
        ("h NaN", r(1838.0, 0.0, 76.0, nan), false),
        ("off every monitor", r(9000.0, 9000.0, 76.0, 44.0), false),
    ];
    for (ctx, icon, want) in cases {
        assert_eq!(in_menu_bar(icon, &m), want, "{ctx}");
    }
    // No monitor, or a monitor of a bad scale.
    let shown = r(1838.0, 0.0, 76.0, 66.0);
    assert!(!in_menu_bar(shown, &[]), "no monitor");
    for scale in [0.0, -1.0, nan, f64::INFINITY] {
        let bad = [mon(0.0, 0.0, 3024.0, 1964.0, scale)];
        assert!(!in_menu_bar(shown, &bad), "scale {scale}");
    }
    // A NaN monitor rect.
    assert!(
        !in_menu_bar(shown, &[mon(nan, 0.0, 3024.0, 1964.0, 2.0)]),
        "monitor x NaN"
    );
    // §8 external display: a 2× laptop and a 1× external right of it (winit's rects: logical ×
    // their own scale, as in `mixed_scale_layouts_place_on_the_icon_display`).
    let laptop = mon(0.0, 0.0, 2880.0, 1800.0, 2.0);
    let external = mon(1440.0, 0.0, 1920.0, 1080.0, 1.0);
    let both = [laptop, external];
    assert!(
        in_menu_bar(r(3200.0, 0.0, 22.0, 24.0), &both),
        "external top"
    );
    assert!(in_menu_bar(r(2600.0, 0.0, 44.0, 48.0), &both), "laptop top");
    assert!(
        !in_menu_bar(r(3200.0, 500.0, 22.0, 24.0), &both),
        "external middle"
    );
    // Every icon of task 043's layouts A–G lies on a band.
    let screen = |x: f64, y: f64, w: f64, h: f64, s: f64| mon(x * s, y * s, w * s, h * s, s);
    let laptop = screen(0.0, 0.0, 1440.0, 900.0, 2.0);
    let layouts: [(Rect, Vec<Monitor>); 5] = [
        (
            r(1800.0, 900.0, 22.0, 24.0),
            vec![laptop, screen(0.0, 900.0, 1920.0, 1080.0, 1.0)],
        ),
        (
            r(2600.0, 0.0, 22.0, 24.0),
            vec![laptop, screen(1440.0, 0.0, 1280.0, 1024.0, 1.0)],
        ),
        (
            r(1800.0, -1080.0, 22.0, 24.0),
            vec![laptop, screen(0.0, -1080.0, 1920.0, 1080.0, 1.0)],
        ),
        (
            r(2600.0, 0.0, 44.0, 48.0),
            vec![screen(1440.0, 0.0, 1920.0, 1080.0, 1.0), laptop],
        ),
        (
            r(6000.0, 0.0, 44.0, 48.0),
            vec![
                screen(0.0, 0.0, 1920.0, 1080.0, 1.0),
                screen(1920.0, 0.0, 1440.0, 900.0, 2.0),
                screen(3360.0, 0.0, 1920.0, 1080.0, 1.0),
            ],
        ),
    ];
    for (i, (icon, monitors)) in layouts.into_iter().enumerate() {
        assert!(in_menu_bar(icon, &monitors), "layout {i}");
    }
}

/// Task 043.02 D7 (AC 5, repro): an item rect outside every menu-bar band (parked below the bar,
/// flush right, off every screen, of no height, NaN) opens the popover at the top-right default,
/// below the menu bar; a rect on the bar keeps it under the icon.
#[test]
fn off_band_icon_falls_back_to_top_right() {
    let m = [notch_mac()];
    let primary = r(0.0, 0.0, 1512.0, 982.0);
    let visible = r(0.0, 33.0, 1512.0, 949.0);
    let top_right = Placement {
        x: 1184.0,
        y: 24.0,
        h: 242.0,
    };
    for (ctx, icon) in [
        ("R4 x 0, y 1964", r(0.0, 1964.0, 76.0, 44.0)),
        ("R1 x 0, y 1932", r(0.0, 1932.0, 76.0, 44.0)),
        ("R3 flush right", r(2948.0, 0.0, 76.0, 44.0)),
        ("off every screen", r(9000.0, 9000.0, 76.0, 44.0)),
        ("no height", r(1000.0, 0.0, 76.0, 0.0)),
        ("x NaN", r(f64::NAN, 0.0, 76.0, 44.0)),
    ] {
        let p = place(Some(icon), 320.0, 242.0, &m);
        assert_eq!(p, top_right, "{ctx}");
        assert_eq!(p, place(None, 320.0, 242.0, &m), "{ctx}");
        assert_eq!(
            inside_visible_area(p, 320.0, primary, visible),
            Placement {
                x: 1184.0,
                y: 37.0,
                h: 242.0
            },
            "{ctx}"
        );
    }
    // On the bar: under the icon (919 + 19 − 160; 33 + 4), as before.
    let p = place(Some(r(1838.0, 0.0, 76.0, 66.0)), 320.0, 242.0, &m);
    assert_eq!(
        p,
        Placement {
            x: 778.0,
            y: 37.0,
            h: 242.0
        }
    );
}

/// Task 043.02 D8 (window centring AC): `centre` puts a window's centre on the visible area's
/// centre, on the main notch screen (scale 2), an external display as main, a monitor without a
/// visible area, and keeps a larger window's top-left on the area's top-left.
#[test]
fn centre_on_the_visible_area() {
    let notch = notch_mac();
    let notch_visible = r(0.0, 33.0, 1512.0, 949.0);
    // Main notch screen, scale 2, with AppKit's visible area.
    assert_eq!(
        centre(780.0, 520.0, &notch, Some(notch_visible)),
        (366.0, 247.5)
    );
    // Same monitor, no visible area: the monitor less a MENU_BAR_H bar.
    assert_eq!(centre(780.0, 520.0, &notch, None), (366.0, 243.0));
    // External display as main.
    let external = mon(0.0, 0.0, 2560.0, 1440.0, 1.0);
    assert_eq!(
        centre(780.0, 520.0, &external, Some(r(0.0, 25.0, 2560.0, 1415.0))),
        (890.0, 472.5)
    );
    // A monitor away from the origin, no visible area.
    let right = mon(2880.0, 0.0, 1920.0, 1080.0, 1.0);
    assert_eq!(centre(780.0, 520.0, &right, None), (3450.0, 292.0));
    // Larger than the visible area: the area's top-left; only too wide: left edge, centred down.
    assert_eq!(
        centre(2000.0, 1200.0, &notch, Some(notch_visible)),
        (0.0, 33.0)
    );
    assert_eq!(
        centre(2000.0, 300.0, &notch, Some(notch_visible)),
        (0.0, 357.5)
    );
    assert_eq!(
        centre(1512.0, 949.0, &notch, Some(notch_visible)),
        (0.0, 33.0)
    );
    // Every window that fits lies inside the area.
    for w in [100.0, 380.0, 560.0, 780.0, 1511.0, 1512.0] {
        for h in [100.0, 200.0, 280.0, 520.0, 948.0, 949.0] {
            let (x, y) = centre(w, h, &notch, Some(notch_visible));
            assert!(x >= 0.0 && x + w <= 1512.0, "{w}×{h}: x {x}");
            assert!(y >= 33.0 && y + h <= 982.0, "{w}×{h}: y {y}");
        }
    }
    // A bad scale reads as 1; a NaN visible area doesn't panic.
    for scale in [0.0, f64::NAN] {
        let m = mon(0.0, 0.0, 1512.0, 982.0, scale);
        assert_eq!(centre(780.0, 520.0, &m, None), (366.0, 243.0), "{scale}");
    }
    let _ = centre(780.0, 520.0, &notch, Some(r(f64::NAN, 0.0, 1.0, 1.0)));
}

/// Task 043.03: the two-monitor layout of the window tests: the notch Mac (scale 2) at the
/// origin and a 1920×1080 display (scale 1) to its right.
fn notch_and_external() -> [Monitor; 2] {
    [notch_mac(), mon(3024.0, 0.0, 1920.0, 1080.0, 1.0)]
}

/// The notch Mac's visible area under its 33 pt menu bar (task 043.03 §13).
const NOTCH_VISIBLE: Rect = Rect {
    x: 0.0,
    y: 33.0,
    w: 1512.0,
    h: 949.0,
};

/// The window sizes of task 043.03: Settings, password and OTP prompts, Trusted network prompt.
const WINDOW_SIZES: [(f64, f64); 3] = [(780.0, 520.0), (380.0, 200.0), (560.0, 280.0)];

/// Task 043.03 AC 1, §13 L1–L2: each window's centre is the notch Mac's visible area's centre
/// (±1 pt) and the window lies inside it, with the icon on its bar and with no icon rect.
#[test]
fn window_at_centres_on_the_icon_monitor() {
    let monitors = notch_and_external();
    for icon in [Some(r(1838.0, 0.0, 76.0, 66.0)), None] {
        assert_eq!(target_monitor(icon, &monitors), Some(0), "{icon:?}");
        for (w, h) in WINDOW_SIZES {
            let (x, y) = window_at(w, h, icon, &monitors, Some(NOTCH_VISIBLE)).unwrap();
            let ctx = format!("{icon:?} {w}×{h}: ({x}, {y})");
            assert!((x + w / 2.0 - 756.0).abs() <= 1.0, "{ctx}");
            assert!((y + h / 2.0 - 507.5).abs() <= 1.0, "{ctx}");
            assert!(x >= 0.0 && x + w <= 1512.0, "{ctx}");
            assert!(y >= 33.0 && y + h <= 982.0, "{ctx}");
        }
    }
    assert_eq!(
        window_at(780.0, 520.0, None, &monitors, Some(NOTCH_VISIBLE)),
        Some((366.0, 247.5))
    );
}

/// Task 043.03 AC 2, §13 L3, §8 mixed scales: the icon on the second monitor (scale 1 beside
/// scale 2) opens the windows centred there (its rect less `MENU_BAR_H`; the primary screen's
/// visible area is not used); the popover's `place` targets the same monitor; an icon rect off
/// every band (parked flush right, NaN) or none falls back to the first monitor.
#[test]
fn window_at_follows_the_icon_monitor() {
    let monitors = notch_and_external();
    let on_b = r(4500.0, 0.0, 30.0, 24.0);
    assert_eq!(target_monitor(Some(on_b), &monitors), Some(1));
    // Area (3024, 24, 1920, 1056); its centre (3984, 552).
    for (w, h) in WINDOW_SIZES {
        let (x, y) = window_at(w, h, Some(on_b), &monitors, Some(NOTCH_VISIBLE)).unwrap();
        let ctx = format!("{w}×{h}: ({x}, {y})");
        assert!((x + w / 2.0 - 3984.0).abs() <= 1.0, "{ctx}");
        assert!((y + h / 2.0 - 552.0).abs() <= 1.0, "{ctx}");
        assert!(x >= 3024.0 && x + w <= 4944.0, "{ctx}");
        assert!(y >= 24.0 && y + h <= 1080.0, "{ctx}");
    }
    assert_eq!(
        window_at(780.0, 520.0, Some(on_b), &monitors, None),
        Some((3594.0, 292.0))
    );
    // The popover goes to the same monitor.
    let p = place(Some(on_b), 320.0, 242.0, &monitors);
    assert!(p.x >= 3024.0 && p.x + 320.0 <= 4944.0, "{p:?}");
    // Off every band, NaN or no rect: the first monitor.
    for icon in [
        Some(r(4914.0, 0.0, 30.0, 24.0)),
        Some(r(f64::NAN, 0.0, 30.0, 24.0)),
        Some(r(4500.0, 500.0, 30.0, 24.0)),
        None,
    ] {
        assert_eq!(target_monitor(icon, &monitors), Some(0), "{icon:?}");
        assert_eq!(
            window_at(780.0, 520.0, icon, &monitors, Some(NOTCH_VISIBLE)),
            Some((366.0, 247.5)),
            "{icon:?}"
        );
    }
    // The second monitor listed first: the first monitor is the fallback, not the origin one.
    let swapped = [monitors[1], monitors[0]];
    assert_eq!(target_monitor(None, &swapped), Some(0));
    assert_eq!(
        window_at(780.0, 520.0, None, &swapped, Some(NOTCH_VISIBLE)),
        Some((3594.0, 292.0))
    );
}

/// Task 043.03 AC 3, §13 L4, §8 (a monitor smaller than the window): a window larger than the
/// target's visible area opens at the area's top-left, on either monitor.
#[test]
fn window_at_larger_than_the_monitor() {
    let monitors = notch_and_external();
    assert_eq!(
        window_at(2000.0, 1200.0, None, &monitors, Some(NOTCH_VISIBLE)),
        Some((0.0, 33.0))
    );
    assert_eq!(
        window_at(
            2000.0,
            1200.0,
            Some(r(4500.0, 0.0, 30.0, 24.0)),
            &monitors,
            Some(NOTCH_VISIBLE)
        ),
        Some((3024.0, MENU_BAR_H))
    );
}

/// Task 043.03 §8, §13 L5: no monitors → no monitor and no position, with or without an icon
/// rect or a visible area.
#[test]
fn window_at_without_monitors_is_none() {
    for icon in [None, Some(r(1838.0, 0.0, 76.0, 66.0))] {
        assert_eq!(target_monitor(icon, &[]), None, "{icon:?}");
        for visible in [None, Some(NOTCH_VISIBLE)] {
            assert_eq!(
                window_at(780.0, 520.0, icon, &[], visible),
                None,
                "{icon:?}"
            );
        }
    }
}

/// Task 045: the height adds the card, the `PROFILES` caption only with Profile rows, the
/// connected fields only while connected, and one footer line (task 045.01: the empty idle card
/// has no subtitle, so it leaves out `SUBTITLE_H`; task 045.04: the idle card with Profiles and
/// no Default Profile has the hint, so it keeps it).
#[test]
fn height_parts_task_045() {
    let base = 2.0 * PAD + CARD_H + FOOTER_H + 2.0 * GAP;
    let empty = idle_model(0);
    assert_eq!(empty.subtitle, None);
    let want =
        base - SUBTITLE_H + rows(empty.actions.len()) * ROW_H + rows(empty.notes.len()) * NOTE_H;
    assert!((empty.height() - want).abs() < 1e-3, "{}", empty.height());
    // Task 045.04: three Profiles and no Default Profile: the hint is the subtitle.
    let three = idle_model(3);
    assert_eq!(
        three.subtitle.as_deref(),
        Some(crate::ui_model::text::NO_DEFAULT_HINT)
    );
    let want = base
        + rows(three.actions.len()) * ROW_H
        + rows(three.notes.len()) * NOTE_H
        + LABEL_H
        + 3.0 * ROW_H;
    assert!((three.height() - want).abs() < 1e-3, "{}", three.height());
    let t = Instant::now();
    let mut m = UiModel::new(entries(3), false, t);
    let _ = m.on_state(
        TunnelState::Connected {
            profile_id: pid(0),
            ip: "10.0.0.2".parse().unwrap(),
            since: 0,
        },
        t,
        0,
    );
    let up = PopoverModel::of(&m.view(t));
    assert_ne!(up.fields.len(), 0);
    let want = base
        + FIELDS_H
        + rows(up.actions.len()) * ROW_H
        + rows(up.notes.len()) * NOTE_H
        + LABEL_H
        + rows(up.profiles.len()) * ROW_H;
    assert!((up.height() - want).abs() < 1e-3, "{}", up.height());
    assert!((WIDTH - 380.0).abs() < f32::EPSILON);
}

/// Task 045.01 T21: each Profile row carries its plain label, Default flag and second line from
/// the view; a card with a subtitle keeps `SUBTITLE_H`, one without leaves it out.
#[test]
fn profile_rows_carry_shown_default_line() {
    use crate::profile::{ServerUrl, Username};
    let t = Instant::now();
    let mut list = entries(2);
    list[0].address = Some(crate::ui_model::ProfileAddress {
        server: ServerUrl::try_from("https://vpn.example.com").unwrap(),
        username: Username::try_from("alice").unwrap(),
    });
    let mut m = UiModel::new(list, false, t);
    m.set_default(Some(pid(0)));
    let _ = m.on_state(TunnelState::Idle {}, t, 0);
    let p = PopoverModel::of(&m.view(t));
    assert_eq!(p.profiles[0].row.label, "★ P00");
    assert_eq!(p.profiles[0].shown, "P00");
    assert!(p.profiles[0].default);
    assert_eq!(
        p.profiles[0].line.as_deref(),
        Some("vpn.example.com · alice")
    );
    assert_eq!(p.profiles[1].shown, "P01");
    assert!(!p.profiles[1].default);
    assert_eq!(p.profiles[1].line, None);
    assert_eq!(p.profiles[0].trailing, None);
    assert_eq!(p.profiles[1].trailing, None);
    // Connected to the Default Profile (task 045.04): `Disconnect ★ P00` shown as `P00` with
    // the trailing `Disconnect`; the other row has none.
    let _ = m.on_state(
        TunnelState::Connected {
            profile_id: pid(0),
            ip: "10.0.0.2".parse().unwrap(),
            since: 0,
        },
        t,
        0,
    );
    let p = PopoverModel::of(&m.view(t));
    assert_eq!(p.profiles[0].row.label, "Disconnect ★ P00");
    assert_eq!(p.profiles[0].shown, "P00");
    assert_eq!(p.profiles[0].trailing, Some("Disconnect"));
    assert_eq!(p.profiles[1].shown, "P01");
    assert_eq!(p.profiles[1].trailing, None);
    // A name that itself holds `★ ` keeps it (not cut by a text replace).
    let mut star = entries(1);
    star[0].name = ProfileName::try_from("★ X").unwrap();
    let m = UiModel::new(star, false, t);
    let p = PopoverModel::of(&m.view(t));
    assert_eq!(p.profiles[0].shown, "★ X");
}

/// Task 045.01 T21: the height leaves out `SUBTITLE_H` only when the card has neither fields
/// nor a subtitle.
#[test]
fn height_without_subtitle() {
    let t = Instant::now();
    let mut m = UiModel::new(entries(1), false, t);
    m.set_default(Some(pid(0)));
    let starting = PopoverModel::of(&m.view(t));
    assert_eq!(starting.subtitle.as_deref(), Some("Starting…"));
    let _ = m.on_state(TunnelState::Idle {}, t, 0);
    let idle = PopoverModel::of(&m.view(t));
    assert_eq!(idle.subtitle, None);
    assert!((starting.height() - idle.height() - SUBTITLE_H).abs() < 1e-3);
}

/// Task 045.02 T8 (Q5): with the Helper missing, `Install Helper…` is the card's action and no
/// action row; with it outdated, `Update Helper…` stays a row and the card has no action.
#[test]
fn helper_missing_action_moves_to_card() {
    use crate::helper_setup::HelperHealth as H;
    let t = Instant::now();
    let mut m = UiModel::new(entries(1), false, t);
    m.on_helper_down();
    m.on_helper_check(H::Missing);
    let pop = PopoverModel::of(&m.view(t));
    let a = pop.action.clone().expect("action");
    assert_eq!(a.label, "Install Helper…");
    assert_eq!(a.target, Some(MenuId::HelperAction));
    assert!(a.enabled && a.closes);
    assert!(!pop.actions.iter().any(|r| r.id == MenuId::HelperAction));
    let mut m = UiModel::new(entries(1), false, t);
    let _ = m.on_state(TunnelState::Idle {}, t, 0);
    m.on_helper_check(H::Outdated {
        helper: None,
        app: crate::ipc::Version {
            major: 0,
            minor: 1,
            patch: 0,
        },
    });
    let pop = PopoverModel::of(&m.view(t));
    assert_eq!(pop.action, None);
    assert!(
        pop.actions
            .iter()
            .any(|r| r.id == MenuId::HelperAction && r.label == "Update Helper…")
    );
}

/// Task 045.02 T29 (§4c sizes): the traffic line and each reason row add their height; the
/// width is unchanged.
#[test]
fn height_with_traffic_and_reason_rows() {
    let base = idle_model(1);
    let mut with = base.clone();
    with.traffic = Some(("↑".to_owned(), "Sent".to_owned()));
    assert!((with.height() - base.height() - TRAFFIC_H).abs() < f32::EPSILON);
    let mut one = base.clone();
    one.subtitle = Some("x".to_owned());
    one.subtitle_rows = 1;
    for (rows, add) in [(2u8, REASON_ROW_H), (3, 2.0 * REASON_ROW_H)] {
        let mut m = one.clone();
        m.subtitle_rows = rows;
        assert!((m.height() - one.height() - add).abs() < 1e-4, "{rows}");
    }
    assert_eq!(reason_rows(""), 1);
    assert_eq!(reason_rows(&"a".repeat(REASON_CHARS_PER_ROW)), 1);
    assert_eq!(reason_rows(&"a".repeat(REASON_CHARS_PER_ROW + 1)), 2);
    assert_eq!(reason_rows(&"a".repeat(2 * REASON_CHARS_PER_ROW + 1)), 3);
    assert_eq!(reason_rows(&"a".repeat(400)), REASON_MAX_ROWS);
    assert!((WIDTH - 380.0).abs() < f32::EPSILON);
}
