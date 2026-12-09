//! Task 009 T1–T19, T46 (unit part): the view model without the OS.

use std::time::{Duration, Instant};

use super::*;
use crate::ipc::ExitKind;
use crate::profile::{Fingerprint, ProfileFields, ProfileInput};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const P3: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa3";
const UNKNOWN: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbb9";
const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";
const WALL: u64 = 1_800_000_000;

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn entry(i: &str, name: &str) -> ProfileEntry {
    ProfileEntry {
        id: id(i),
        name: ProfileName::try_from(name).unwrap(),
        auth: crate::profile::Auth::Password,
        address: None,
    }
}

fn work() -> Vec<ProfileEntry> {
    vec![entry(P1, "Work")]
}

fn three() -> Vec<ProfileEntry> {
    vec![entry(P2, "beta"), entry(P1, "Alpha"), entry(P3, "gamma")]
}

fn model(profiles: Vec<ProfileEntry>) -> (UiModel, Instant) {
    let t0 = Instant::now();
    (UiModel::new(profiles, false, t0), t0)
}

fn connecting(i: &str) -> TunnelState {
    TunnelState::Connecting { profile_id: id(i) }
}

fn connected(i: &str, since: u64) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.1".parse().unwrap(),
        since,
    }
}

fn exited(i: &str, reason: ExitReason) -> TunnelState {
    TunnelState::Exited {
        profile_id: id(i),
        reason,
        at: 0,
        was_connected: false,
    }
}

/// The Profile and click id of `effects`, which must be exactly one `Connect`.
fn connect_of(effects: &[Effect]) -> (ProfileId, ClickId) {
    match effects {
        [Effect::Connect(p, c)] => (*p, *c),
        other => panic!("not one Connect: {other:?}"),
    }
}

/// The Profile and click id of `effects`, which must be exactly one `Disconnect`.
fn disconnect_of(effects: &[Effect]) -> (ProfileId, ClickId) {
    match effects {
        [Effect::Disconnect(p, c)] => (*p, *c),
        other => panic!("not one Disconnect: {other:?}"),
    }
}

fn pin() -> Fingerprint {
    Fingerprint::try_from(PIN).unwrap()
}

fn reasons() -> Vec<(ExitReason, &'static str)> {
    vec![
        (ExitReason::AuthFailed, "authentication failed"),
        (
            ExitReason::CertUntrusted { pin: pin() },
            "server certificate not trusted",
        ),
        (
            ExitReason::CertMismatch { pin: pin() },
            "server fingerprint mismatch",
        ),
        (ExitReason::CookieRejected, "session cookie rejected"),
        (
            ExitReason::Exited {
                code_or_signal: ExitKind::Code(1),
            },
            "openconnect exited",
        ),
    ]
}

/// `(enabled, checked, label)` of each Profile item and the extra `disconnect` item, in order.
fn profile_items(v: &View) -> Vec<(String, bool, bool, String)> {
    v.items
        .iter()
        .filter_map(|i| match i {
            ItemSpec::Item {
                id: id @ (MenuId::Profile(_) | MenuId::Disconnect | MenuId::NoProfiles),
                label,
                enabled,
                checked,
            } => Some((id.to_string(), *enabled, *checked, label.clone())),
            _ => None,
        })
        .collect()
}

fn assert_fixed_tail(v: &View) {
    let n = v.items.len();
    assert_eq!(
        v.items[n - 4..],
        [
            ItemSpec::Separator,
            ItemSpec::item(MenuId::Settings, "Settings…", true, false),
            ItemSpec::item(MenuId::ViewLogs, "View logs", true, false),
            ItemSpec::item(MenuId::Quit, "Quit", true, false),
        ]
    );
    assert_eq!(
        v.items[..2],
        [
            ItemSpec::item(MenuId::Status, v.status.clone(), false, false),
            ItemSpec::Separator
        ]
    );
}

/// T1: every link / Tunnel state → exactly one icon kind and status line.
#[test]
fn view_table_every_state() {
    let t = |m: &UiModel, at: Instant| {
        let v = m.view(at);
        (v.icon, v.status)
    };
    let (mut m, t0) = model(work());
    assert_eq!(t(&m, t0), (IconKind::Disconnected, "Starting…".into()));
    m.on_helper_down();
    assert_eq!(t(&m, t0), (IconKind::Error, "Helper not running".into()));
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert_eq!(t(&m, t0), (IconKind::Disconnected, "Disconnected".into()));
    m.on_state(connecting(P1), t0, WALL);
    assert_eq!(
        t(&m, t0),
        (IconKind::Connecting, "Connecting to Work…".into())
    );
    m.on_state(connecting(UNKNOWN), t0, WALL);
    assert_eq!(
        t(&m, t0),
        (IconKind::Connecting, "Connecting (unknown Profile)…".into())
    );
    m.on_state(connected(P1, WALL), t0, WALL);
    assert_eq!(
        t(&m, t0 + Duration::from_mins(83)),
        (IconKind::Connected, "Work · 10.0.0.1 · up 1h 23m".into())
    );
    m.on_state(TunnelState::Disconnecting {}, t0, WALL);
    assert_eq!(t(&m, t0), (IconKind::Disconnected, "Disconnecting…".into()));
    m.on_state(connected(UNKNOWN, WALL), t0, WALL);
    assert_eq!(
        t(&m, t0),
        (IconKind::Connected, "Connected (unknown Profile)".into())
    );
    // Disconnecting with no last active id (reattach straight into it).
    let (mut fresh, _) = model(work());
    fresh.on_state(TunnelState::Disconnecting {}, t0, WALL);
    assert_eq!(
        t(&fresh, t0),
        (IconKind::Disconnected, "Disconnecting…".into())
    );
    for (reason, text) in reasons() {
        m.on_state(exited(P1, reason), t0, WALL);
        assert_eq!(t(&m, t0), (IconKind::Error, format!("Error: {text}")));
    }
}

/// T2: the reason text table; no pin in any status.
#[test]
fn reason_text_table() {
    let (mut m, t0) = model(work());
    for (reason, text) in reasons() {
        assert_eq!(reason_text(&reason), text);
        m.on_state(exited(P1, reason), t0, WALL);
        let v = m.view(t0);
        assert!(!v.status.contains("pin-sha256"), "{}", v.status);
        assert!(!v.status.contains("47DEQ"), "{}", v.status);
    }
    m.on_state(exited(P1, ExitReason::AuthFailed), t0, WALL);
    assert_eq!(m.view(t0).status, "Error: authentication failed");
}

fn item(id_: &str, enabled: bool, checked: bool, label: &str) -> (String, bool, bool, String) {
    (id_.to_owned(), enabled, checked, label.to_owned())
}

fn pid(i: &str) -> String {
    format!("profile:{i}")
}

type Setup = fn(&mut UiModel, Instant);
type Row = (&'static str, Setup, [(bool, bool, &'static str); 3], bool);

const OFF: [(bool, bool, &str); 3] = [
    (false, false, "Alpha"),
    (false, false, "beta"),
    (false, false, "gamma"),
];
const ON: [(bool, bool, &str); 3] = [
    (true, false, "Alpha"),
    (true, false, "beta"),
    (true, false, "gamma"),
];
const BETA: [(bool, bool, &str); 3] = [
    (false, false, "Alpha"),
    (true, true, "Disconnect beta"),
    (false, false, "gamma"),
];

fn idle_setup(m: &mut UiModel, t: Instant) {
    m.on_state(TunnelState::Idle {}, t, WALL);
}

/// T3's rows: a setup, the expected items for 3 Profiles (Alpha=P1, beta=P2, gamma=P3), and
/// whether the extra `Disconnect` item shows.
fn menu_rows() -> Vec<Row> {
    vec![
        ("starting", |_, _| {}, OFF, false),
        ("down", |m, _| m.on_helper_down(), OFF, false),
        ("idle", idle_setup, ON, false),
        (
            "connecting",
            |m, t| drop(m.on_state(connecting(P2), t, WALL)),
            BETA,
            false,
        ),
        (
            "connected",
            |m, t| drop(m.on_state(connected(P2, WALL), t, WALL)),
            BETA,
            false,
        ),
        (
            "disconnecting",
            |m, t| {
                m.on_state(connected(P2, WALL), t, WALL);
                m.on_state(TunnelState::Disconnecting {}, t, WALL);
            },
            BETA,
            false,
        ),
        (
            "exited",
            |m, t| drop(m.on_state(exited(P2, ExitReason::AuthFailed), t, WALL)),
            ON,
            false,
        ),
        (
            "pending",
            |m, t| {
                idle_setup(m, t);
                m.on_click(MenuId::Profile(id(P2)), t);
            },
            OFF,
            false,
        ),
        (
            "unknown",
            |m, t| drop(m.on_state(connected(UNKNOWN, WALL), t, WALL)),
            OFF,
            true,
        ),
    ]
}

/// T3: 0, 1 and 3 Profiles in each state.
#[test]
fn menu_spec_0_1_3_profiles_each_state() {
    for (name, setup, want3, extra) in menu_rows() {
        let (mut m, t0) = model(three());
        setup(&mut m, t0);
        let v = m.view(t0);
        assert_fixed_tail(&v);
        let mut want: Vec<_> = [P1, P2, P3]
            .iter()
            .zip(want3)
            .map(|(i, (e, c, l))| item(&pid(i), e, c, l))
            .collect();
        if extra {
            want.push(item("disconnect", true, false, "Disconnect"));
        }
        assert_eq!(profile_items(&v), want, "3 Profiles, {name}");

        // One Profile ("beta" only, P2) in the same state.
        let (mut m1, t1) = model(vec![entry(P2, "beta")]);
        setup(&mut m1, t1);
        let v1 = m1.view(t1);
        assert_fixed_tail(&v1);
        let mut want1 = vec![item(&pid(P2), want3[1].0, want3[1].1, want3[1].2)];
        if extra {
            want1.push(item("disconnect", true, false, "Disconnect"));
        }
        assert_eq!(profile_items(&v1), want1, "1 Profile, {name}");

        // Zero Profiles: the placeholder, plus `Disconnect` for any active id (all unknown).
        let (mut m0, t2) = model(Vec::new());
        setup(&mut m0, t2);
        let v0 = m0.view(t2);
        assert_fixed_tail(&v0);
        let mut want0 = vec![item("no_profiles", false, false, NO_PROFILES)];
        let busy = matches!(
            name,
            "connecting" | "connected" | "disconnecting" | "unknown"
        );
        if busy {
            want0.push(item("disconnect", true, false, "Disconnect"));
        }
        assert_eq!(profile_items(&v0), want0, "0 Profiles, {name}");
    }
}

/// T4: sorted by the lowercased name.
#[test]
fn profiles_sorted_by_name_key() {
    let (m, t0) = model(three());
    let labels: Vec<_> = profile_items(&m.view(t0))
        .into_iter()
        .map(|r| r.3)
        .collect();
    assert_eq!(labels, ["Alpha", "beta", "gamma"]);
}

/// T5 (Guard 3, unit): the first click connects; the next does nothing until its own `Sent`
/// together with the stream's `Connecting` of the Profile.
#[test]
fn idle_click_connects_once_then_disables() {
    let (mut m, t0) = model(three());
    m.on_state(TunnelState::Idle {}, t0, WALL);
    let (p, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    assert_eq!(p, id(P1));
    assert_eq!(m.pending(), Some(Pending::Connect(id(P1))));
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), []);
    // The stream's Connecting alone keeps the click pending (its task has not answered).
    m.on_state(connecting(P1), t0, WALL);
    assert_eq!(m.pending(), Some(Pending::Connect(id(P1))));
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    // Its own `Sent` after that state ends it: the item becomes `Disconnect Alpha`.
    m.on_connect_outcome(click, ConnectOutcome::Sent);
    assert_eq!(m.pending(), None);
    assert_eq!(
        m.view(t0).item(MenuId::Profile(id(P1))),
        Some((true, true, "Disconnect Alpha"))
    );
}

/// T6: clicking the active Profile disconnects it.
#[test]
fn active_click_disconnects() {
    let (mut m, t0) = model(work());
    m.on_state(connected(P1, WALL), t0, WALL);
    assert_eq!(
        m.view(t0).item(MenuId::Profile(id(P1))),
        Some((true, true, "Disconnect Work"))
    );
    let (p, click) = disconnect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    assert_eq!(p, id(P1));
    assert_eq!(m.pending(), Some(Pending::Disconnect(id(P1))));
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    m.on_disconnect_done(click);
    // The command returned; the Tunnel's end (`Idle`) has not arrived yet.
    assert_eq!(m.pending(), Some(Pending::Stopping(id(P1))));
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert_eq!(m.pending(), None);
    assert_eq!(
        m.view(t0).item(MenuId::Profile(id(P1))),
        Some((true, false, "Work"))
    );
}

/// T7: the uptime text at its boundaries.
#[test]
fn uptime_text_boundaries() {
    let m = |s: u64| uptime_text(Duration::from_secs(s));
    assert_eq!(m(0), "up 0m");
    assert_eq!(m(59), "up 0m");
    assert_eq!(m(60), "up 1m");
    assert_eq!(m(59 * 60 + 59), "up 59m");
    assert_eq!(m(60 * 60), "up 1h 0m");
    assert_eq!(m(83 * 60), "up 1h 23m");
    assert_eq!(m(25 * 3600), "up 25h 0m");
}

/// T8: the status text changes at most once a minute; the refresh deadlines are 60 s apart.
#[test]
fn uptime_refresh_at_most_once_a_minute() {
    let (mut m, t0) = model(work());
    m.on_state(connected(P1, WALL), t0, WALL);
    let status = |at: Instant| m.view(at).status;
    assert_eq!(status(t0), "Work · 10.0.0.1 · up 0m");
    assert_eq!(
        status(t0 + Duration::from_mins(59)),
        "Work · 10.0.0.1 · up 59m"
    );
    assert_eq!(
        status(t0 + Duration::from_hours(1)),
        "Work · 10.0.0.1 · up 1h 0m"
    );
    let mut deadline = m.next_deadline(t0).unwrap();
    assert_eq!(deadline, t0 + UPTIME_STEP);
    for _ in 0..10 {
        let next = m.next_deadline(deadline).unwrap();
        assert_eq!(next - deadline, UPTIME_STEP);
        deadline = next;
    }
    let mut last = status(t0);
    let mut last_change = t0;
    let mut changes = 0;
    for s in 1..=(2 * 3600) {
        let at = t0 + Duration::from_secs(s);
        let now = status(at);
        if now != last {
            assert!(at - last_change >= UPTIME_STEP || changes == 0, "{s}");
            changes += 1;
            last_change = at;
            last = now;
        }
    }
    assert_eq!(changes, 120);
}

/// T9: the uptime starts from `since` and ignores a later wall-clock change.
#[test]
fn anchor_ignores_later_wall_clock_change() {
    let (mut m, t0) = model(work());
    m.on_state(connected(P1, WALL - 3600), t0, WALL);
    assert_eq!(m.view(t0).status, "Work · 10.0.0.1 · up 1h 0m");
    let later = t0 + Duration::from_secs(60);
    for wall in [WALL + 86_400, WALL - 86_400] {
        m.on_state(connected(P1, WALL - 3600), later, wall);
        assert_eq!(m.view(later).status, "Work · 10.0.0.1 · up 1h 1m");
    }
    let (mut f, t1) = model(work());
    f.on_state(connected(P1, WALL + 500), t1, WALL);
    assert_eq!(f.view(t1).status, "Work · 10.0.0.1 · up 0m");
    assert_eq!(anchor(t1, WALL, WALL + 500), t1);
}

/// T10: the animation runs only while Connecting.
#[test]
fn connecting_animation_only_while_connecting() {
    let (mut m, t0) = model(work());
    m.on_state(connecting(P1), t0, WALL);
    let ms = |n| t0 + Duration::from_millis(n);
    assert_eq!(m.view(ms(0)).frame, AnimFrame::A);
    assert_eq!(m.view(ms(499)).frame, AnimFrame::A);
    assert_eq!(m.view(ms(500)).frame, AnimFrame::B);
    assert_eq!(m.view(ms(999)).frame, AnimFrame::B);
    assert_eq!(m.view(ms(1000)).frame, AnimFrame::A);
    assert_eq!(m.next_deadline(ms(0)), Some(ms(500)));
    assert_eq!(m.next_deadline(ms(700)), Some(ms(1000)));
    // A second Connecting doesn't restart the animation.
    m.on_state(connecting(P1), ms(700), WALL);
    assert_eq!(m.next_deadline(ms(700)), Some(ms(1000)));
    for state in [
        TunnelState::Idle {},
        TunnelState::Disconnecting {},
        exited(P1, ExitReason::AuthFailed),
    ] {
        m.on_state(state, ms(800), WALL);
        assert_eq!(m.next_deadline(ms(800)), None);
        assert_eq!(m.view(ms(1300)).frame, AnimFrame::A);
    }
    m.on_state(connected(P1, WALL), ms(800), WALL);
    assert_eq!(m.view(ms(1300)).frame, AnimFrame::A);
    assert_eq!(m.next_deadline(ms(800)), Some(ms(800) + UPTIME_STEP));
}

/// T11: Helper down → status, error icon, every Profile item disabled.
#[test]
fn helper_down_status_and_disabled_items() {
    let (mut m, t0) = model(three());
    m.on_state(connected(P1, WALL), t0, WALL);
    m.on_helper_down();
    let v = m.view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (IconKind::Error, "Helper not running")
    );
    assert!(profile_items(&v).iter().all(|r| !r.1 && !r.2), "{v:?}");
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    assert_eq!(m.next_deadline(t0), None);
}

/// T12: the notice table; shown only while no Tunnel runs; cleared by a state event or a click.
#[test]
fn notice_table_and_lifetime() {
    let rows = [
        (
            Notice::KeychainLocked,
            "Keychain locked",
            IconKind::Disconnected,
        ),
        (
            Notice::KeychainDenied,
            "Keychain access denied",
            IconKind::Disconnected,
        ),
        (
            Notice::KeychainError,
            "Keychain error",
            IconKind::Disconnected,
        ),
        (
            Notice::OpenconnectUnavailable,
            "Error: openconnect unavailable",
            IconKind::Error,
        ),
        (
            Notice::SpawnFailed,
            "Error: openconnect could not start",
            IconKind::Error,
        ),
        (
            Notice::FingerprintUnavailable,
            "Error: could not read the server fingerprint",
            IconKind::Error,
        ),
        (
            Notice::PinNotSaved,
            "Error: the server fingerprint could not be saved",
            IconKind::Error,
        ),
        (
            Notice::HelperBusy,
            "Error: the Helper is busy, try again",
            IconKind::Error,
        ),
    ];
    for (n, text, icon) in rows {
        let (mut m, t0) = model(work());
        m.on_state(TunnelState::Idle {}, t0, WALL);
        let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
        m.on_connect_outcome(click, ConnectOutcome::Notice(n));
        assert_eq!(m.pending(), None);
        let v = m.view(t0);
        assert_eq!((v.icon, v.status.as_str()), (icon, text));
        // A click clears it.
        let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
        assert_eq!(m.view(t0).status, "Disconnected");
        m.on_connect_outcome(click, ConnectOutcome::Notice(n));
        // A state event clears it.
        m.on_state(TunnelState::Idle {}, t0, WALL);
        assert_eq!(m.view(t0).status, "Disconnected");
    }
    // Not shown while a Tunnel runs.
    let (mut m, t0) = model(work());
    m.on_state(TunnelState::Idle {}, t0, WALL);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_state(connected(P1, WALL), t0, WALL);
    m.on_connect_outcome(click, ConnectOutcome::Notice(Notice::KeychainLocked));
    assert_eq!(m.pending(), None);
    assert_eq!(m.view(t0).status, "Work · 10.0.0.1 · up 0m");
}

/// T13: the last exit reason stays through `Idle` until the next Connect.
#[test]
fn last_error_sticky_until_connect() {
    let (mut m, t0) = model(work());
    m.on_state(exited(P1, ExitReason::AuthFailed), t0, WALL);
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert_eq!(m.view(t0).status, "Error: authentication failed");
    m.on_state(connecting(P1), t0, WALL);
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert_eq!(m.view(t0).status, "Disconnected");
    m.on_state(exited(P1, ExitReason::AuthFailed), t0, WALL);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_connect_outcome(click, ConnectOutcome::Failed);
    assert_eq!(m.view(t0).status, "Disconnected");
}

/// T14 (Guard 1): an unknown id is never matched by name; `Disconnect` still works.
#[test]
fn unknown_profile_not_matched_by_name() {
    let (mut m, t0) = model(vec![entry(P1, UNKNOWN)]);
    m.on_state(connected(UNKNOWN, WALL), t0, WALL);
    let v = m.view(t0);
    assert_eq!(v.status, "Connected (unknown Profile)");
    assert_eq!(
        v.item(MenuId::Profile(id(P1))),
        Some((false, false, UNKNOWN))
    );
    assert_eq!(
        v.item(MenuId::Disconnect),
        Some((true, false, "Disconnect"))
    );
    assert_eq!(
        disconnect_of(&m.on_click(MenuId::Disconnect, t0)).0,
        id(UNKNOWN)
    );
    // While no Tunnel runs there is no `Disconnect` item, and a click on it does nothing.
    let (mut idle, t1) = model(work());
    idle.on_state(TunnelState::Idle {}, t1, WALL);
    assert_eq!(idle.view(t1).item(MenuId::Disconnect), None);
    assert_eq!(idle.on_click(MenuId::Disconnect, t1), []);
}

/// T15 (Guard 4): menu ids are a closed list.
#[test]
fn menu_id_parse_closed() {
    let all = [
        MenuId::Status,
        MenuId::NoProfiles,
        MenuId::Profile(id(P1)),
        MenuId::Disconnect,
        MenuId::Settings,
        MenuId::ViewLogs,
        MenuId::Quit,
    ];
    for m in all {
        assert_eq!(MenuId::parse(&m.to_string()), Some(m), "{m}");
    }
    let upper = format!("profile:{}", P1.to_uppercase());
    let braced = format!("profile:{{{P1}}}");
    let simple = format!("profile:{}", P1.replace('-', ""));
    let trailing = format!("profile:{P1}x");
    let refused = [
        "TestOnlyItemXyz",
        "",
        "Quit",
        "quit ",
        " quit",
        "profile:",
        "profile:not-a-uuid",
        "Profile:aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1",
        upper.as_str(),
        braced.as_str(),
        simple.as_str(),
        trailing.as_str(),
    ];
    for s in refused {
        assert_eq!(MenuId::parse(s), None, "{s:?}");
    }
    // A well-formed id of no Profile is not in the view: the click does nothing.
    let (mut m, t0) = model(work());
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert_eq!(m.on_click(MenuId::Profile(id(UNKNOWN)), t0), []);
    for disabled in [MenuId::Status, MenuId::NoProfiles] {
        assert_eq!(m.on_click(disabled, t0), []);
    }
    assert_eq!(m.on_click(MenuId::ViewLogs, t0), [Effect::OpenLogs]);
}

/// T16: Quit in every state, and each answer.
#[test]
fn quit_matrix() {
    let quit_in = |setup: &dyn Fn(&mut UiModel, Instant)| {
        let (mut m, t0) = model(work());
        setup(&mut m, t0);
        m.on_click(MenuId::Quit, t0)
    };
    assert_eq!(quit_in(&|_, _| {}), [Effect::Exit(0)]);
    assert_eq!(quit_in(&|m, _| m.on_helper_down()), [Effect::Exit(0)]);
    for state in [
        TunnelState::Idle {},
        TunnelState::Disconnecting {},
        exited(P1, ExitReason::AuthFailed),
    ] {
        let s = state.clone();
        assert_eq!(
            quit_in(&move |m, t| {
                m.on_state(s.clone(), t, WALL);
            }),
            [Effect::Exit(0)],
            "{state:?}"
        );
    }
    for state in [connecting(P1), connected(P1, WALL)] {
        let s = state.clone();
        assert_eq!(
            quit_in(&move |m, t| {
                m.on_state(s.clone(), t, WALL);
            }),
            [Effect::AskQuit]
        );
    }

    let up = || {
        let (mut m, t0) = model(work());
        m.on_state(connected(P1, WALL), t0, WALL);
        (m, t0)
    };
    // Disconnect and Quit, then Idle.
    let (mut m, t0) = up();
    let (p, _) = disconnect_of(&m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0));
    assert_eq!(p, id(P1));
    assert_eq!(m.pending(), None);
    assert_eq!(m.on_click(MenuId::Quit, t0), []);
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    assert_eq!(m.on_state(TunnelState::Disconnecting {}, t0, WALL), []);
    assert_eq!(
        m.on_state(TunnelState::Idle {}, t0, WALL),
        [Effect::Exit(0)]
    );
    // ... then Exited.
    let (mut m, t0) = up();
    m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    assert_eq!(
        m.on_state(exited(P1, ExitReason::AuthFailed), t0, WALL),
        [Effect::Exit(0)]
    );
    // ... then nothing: the 20 s deadline.
    let (mut m, t0) = up();
    m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0);
    assert_eq!(m.next_deadline(t0), Some(t0 + QUIT_WAIT));
    assert_eq!(m.on_tick(t0 + Duration::from_millis(19_999)), []);
    assert_eq!(
        m.on_tick(t0 + QUIT_WAIT),
        [Effect::WarnQuitTimeout, Effect::Exit(0)]
    );
    // Keep running; Cancel.
    let (mut m, t0) = up();
    assert_eq!(
        m.on_quit_answer(QuitChoice::KeepRunning, t0),
        [Effect::Exit(0)]
    );
    let (mut m, t0) = up();
    assert_eq!(m.on_quit_answer(QuitChoice::Cancel, t0), []);
    assert_eq!(m.on_tick(t0 + QUIT_WAIT), []);
    // The Tunnel dropped while the question was open.
    let (mut m, t0) = up();
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert_eq!(
        m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0),
        [Effect::Exit(0)]
    );
    // Already disconnecting: wait without a second Disconnect.
    let (mut m, t0) = up();
    m.on_state(TunnelState::Disconnecting {}, t0, WALL);
    assert_eq!(m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0), []);
    assert_eq!(
        m.on_state(TunnelState::Idle {}, t0, WALL),
        [Effect::Exit(0)]
    );
}

/// T17 (§8, F7): zero Profiles, and Profiles that could not be read.
#[test]
fn zero_profiles_menu() {
    let t0 = Instant::now();
    for (unreadable, label) in [(false, NO_PROFILES), (true, PROFILES_UNREADABLE)] {
        let mut m = UiModel::new(Vec::new(), unreadable, t0);
        m.on_state(TunnelState::Idle {}, t0, WALL);
        let v = m.view(t0);
        assert_eq!(
            v.items,
            [
                ItemSpec::item(MenuId::Status, "Disconnected", false, false),
                ItemSpec::Separator,
                ItemSpec::item(MenuId::NoProfiles, label, false, false),
                ItemSpec::Separator,
                ItemSpec::item(MenuId::Settings, "Settings…", true, false),
                ItemSpec::item(MenuId::ViewLogs, "View logs", true, false),
                ItemSpec::item(MenuId::Quit, "Quit", true, false),
            ]
        );
    }
}

/// T18: `AlreadyConnected` shows no error and clears the pending click.
#[test]
fn already_connected_outcome_shows_no_error() {
    let (mut m, t0) = model(work());
    m.on_state(TunnelState::Idle {}, t0, WALL);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_connect_outcome(click, ConnectOutcome::AlreadyConnected);
    assert_eq!(m.pending(), None);
    assert_eq!(m.view(t0).status, "Disconnected");
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_connect_outcome(click, ConnectOutcome::Sent);
    assert_eq!(m.pending(), Some(Pending::Started(id(P1))));
}

/// T19 (Guard 3): a click on an item the current view disables does nothing.
#[test]
fn stale_click_on_disabled_item_ignored() {
    let (mut m, t0) = model(three());
    m.on_state(connected(P1, WALL), t0, WALL);
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), []);
    assert_eq!(m.pending(), None);
}

/// T46 (unit): the `Starting` view and the tray deadline.
#[test]
fn starting_view_and_tray_deadline() {
    let (mut m, t0) = model(three());
    let v = m.view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (IconKind::Disconnected, "Starting…")
    );
    assert!(profile_items(&v).iter().all(|r| !r.1 && !r.2));
    assert_fixed_tail(&v);
    // Task 043.01 D2: 800 ms, so the item exists under 1 s from launch with a silent Helper.
    assert_eq!(TRAY_DEADLINE, Duration::from_millis(800));
    assert!(!m.tray_due(t0 + Duration::from_millis(799)));
    assert!(m.tray_due(t0 + TRAY_DEADLINE));
    assert_eq!(m.next_deadline(t0), Some(t0 + TRAY_DEADLINE));
    assert_eq!(m.next_deadline(t0 + TRAY_DEADLINE), None);
    assert_eq!(m.on_click(MenuId::Quit, t0), [Effect::Exit(0)]);
    m.on_helper_down();
    assert!(m.tray_due(t0));
    let (mut up, t1) = model(three());
    up.on_state(TunnelState::Idle {}, t1, WALL);
    assert!(up.tray_due(t1));
}

/// A view's structure ignores the status text only.
#[test]
fn same_structure_ignores_status_only() {
    let (mut m, t0) = model(work());
    m.on_state(connected(P1, WALL), t0, WALL);
    let a = m.view(t0);
    let b = m.view(t0 + Duration::from_secs(120));
    assert_ne!(a.status, b.status);
    assert!(a.same_structure(&b));
    m.on_state(TunnelState::Idle {}, t0, WALL);
    assert!(!a.same_structure(&m.view(t0)));
}

/// `ProfileEntry::of` takes the id, the name, the server and the username of a Profile (task
/// 045.01 T22: its `Debug` holds neither the host nor the user).
#[test]
fn profile_entry_of_profile() {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "vpn.example.com".into(),
        username: "u".into(),
        ..ProfileInput::default()
    })
    .unwrap();
    let p = Profile::new(id(P1), fields);
    let e = ProfileEntry::of(&p);
    let want = ProfileEntry {
        address: Some(ProfileAddress {
            server: crate::profile::ServerUrl::try_from("vpn.example.com").unwrap(),
            username: crate::profile::Username::try_from("u").unwrap(),
        }),
        ..entry(P1, "Work")
    };
    assert_eq!(e, want);
    let dbg = format!("{e:?}");
    assert!(
        !dbg.contains("vpn.example.com") && !dbg.contains("\"u\""),
        "{dbg}"
    );
}

/// Whose id a result in a T50–T52 row carries.
#[derive(Debug, Clone, Copy)]
enum Who {
    /// The pending click's own id.
    Own,
    /// `ClickId(u64::MAX)`: an id the model never issued (it counts up from 1).
    Foreign,
}

/// A message to the model in a T50–T52 row.
#[derive(Debug, Clone, Copy)]
enum Msg {
    /// A stream state.
    State(fn() -> TunnelState),
    /// `HelperDown`.
    Down,
    /// A `ConnectOutcome` with this id.
    Outcome(Who, ConnectOutcome),
    /// A `DisconnectDone` with this id.
    Done(Who),
    /// A tick.
    Tick,
}

fn apply(m: &mut UiModel, msg: Msg, own: ClickId, t: Instant) {
    let id_of = |w| match w {
        Who::Own => own,
        Who::Foreign => ClickId(u64::MAX),
    };
    match msg {
        Msg::State(s) => {
            m.on_state(s(), t, WALL);
        }
        Msg::Down => m.on_helper_down(),
        Msg::Outcome(w, o) => {
            m.on_connect_outcome(id_of(w), o);
        }
        Msg::Done(w) => m.on_disconnect_done(id_of(w)),
        Msg::Tick => {
            m.on_tick(t);
        }
    }
}

fn idle() -> TunnelState {
    TunnelState::Idle {}
}
fn disconnecting() -> TunnelState {
    TunnelState::Disconnecting {}
}
fn connecting_p1() -> TunnelState {
    connecting(P1)
}
fn connecting_p2() -> TunnelState {
    connecting(P2)
}
fn connected_p1() -> TunnelState {
    connected(P1, WALL)
}
fn connected_p2() -> TunnelState {
    connected(P2, WALL)
}
fn exited_p1() -> TunnelState {
    exited(P1, ExitReason::AuthFailed)
}
fn exited_p2() -> TunnelState {
    exited(P2, ExitReason::AuthFailed)
}
/// A state of the test-made id `UNKNOWN`, which no Profile and no click has.
fn connecting_unknown() -> TunnelState {
    connecting(UNKNOWN)
}
/// A state of the test-made id `UNKNOWN`, which no Profile and no click has.
fn exited_unknown() -> TunnelState {
    exited(UNKNOWN, ExitReason::AuthFailed)
}

const SENT: Msg = Msg::Outcome(Who::Own, ConnectOutcome::Sent);
const DONE: Msg = Msg::Done(Who::Own);

/// The states a Connect can start from (the view enables a Connect only on these).
const CONNECT_STARTS: [fn() -> TunnelState; 3] = [idle, exited_p1, exited_p2];

/// A model showing `start`, with a pending `Connect` of P1 (no outcome yet).
fn connect_from(start: fn() -> TunnelState) -> (UiModel, Instant, ClickId) {
    let (mut m, t0) = model(three());
    m.on_state(start(), t0, WALL);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    (m, t0, click)
}

/// T50 (Guard 3, r1 F1 and r2 F1 class): a `Connect` click ends only on its own result, and a
/// `Sent` only together with a fresh state (`Connecting`/`Connected` of P1). Each row runs from
/// every Connect start state (`Idle`, `Exited` of P1, `Exited` of P2), applies its messages,
/// then checks the pending value and, when one is left, that a click on P1 and P2 does nothing.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one table of rows; splitting it hides the class"
)]
fn pending_connect_kept_until_its_own_result() {
    use Msg::{Done, Down, Outcome, State, Tick};
    let kept = Some(Pending::Connect(id(P1)));
    let started = Some(Pending::Started(id(P1)));
    let rows: [(&str, &[Msg], Option<Pending>); 34] = [
        // r1 F1 shapes: the stream re-sends a state, or fails and comes back.
        ("Idle re-sent", &[State(idle)], kept),
        (
            "Lagged / TooManySubscribers resubscribe → Idle",
            &[State(idle), State(idle)],
            kept,
        ),
        ("HelperDown", &[Down], kept),
        (
            "HelperDown → resubscribe → Idle",
            &[Down, State(idle)],
            kept,
        ),
        ("Exited of P1 re-sent", &[State(exited_p1)], kept),
        ("Connecting of P2", &[State(connecting_p2)], kept),
        ("Connected of P2", &[State(connected_p2)], kept),
        ("Connecting of P1", &[State(connecting_p1)], kept),
        ("Disconnecting", &[State(disconnecting)], kept),
        (
            "an outcome with a never-issued id",
            &[Outcome(Who::Foreign, ConnectOutcome::Failed)],
            kept,
        ),
        (
            "a Sent with a never-issued id after a fresh state",
            &[
                State(connecting_p1),
                Outcome(Who::Foreign, ConnectOutcome::Sent),
            ],
            kept,
        ),
        ("DisconnectDone with its own id", &[Done(Who::Own)], kept),
        ("a tick", &[Tick], kept),
        // Its own terminal outcome.
        (
            "own AlreadyConnected",
            &[Outcome(Who::Own, ConnectOutcome::AlreadyConnected)],
            None,
        ),
        (
            "own Failed",
            &[Outcome(Who::Own, ConnectOutcome::Failed)],
            None,
        ),
        (
            "own Notice",
            &[Outcome(
                Who::Own,
                ConnectOutcome::Notice(Notice::KeychainLocked),
            )],
            None,
        ),
        // Its own Sent with no fresh state: the r2 F1 shapes and their siblings.
        ("own Sent, no state yet", &[SENT], started),
        ("Idle re-sent, own Sent", &[State(idle), SENT], started),
        (
            "Exited of P1 re-sent (retry after a failure), own Sent",
            &[State(exited_p1), SENT],
            started,
        ),
        (
            "Lagged → resubscribe → Exited of P1, own Sent",
            &[State(exited_p1), State(exited_p1), SENT],
            started,
        ),
        (
            "HelperDown → resubscribe → Exited of P1, own Sent",
            &[Down, State(exited_p1), SENT],
            started,
        ),
        (
            "Exited of P2 re-sent, own Sent",
            &[State(exited_p2), SENT],
            started,
        ),
        (
            "Connecting of P2, own Sent",
            &[State(connecting_p2), SENT],
            started,
        ),
        (
            "Connected of P2, own Sent",
            &[State(connected_p2), SENT],
            started,
        ),
        (
            "Disconnecting, own Sent",
            &[State(disconnecting), SENT],
            started,
        ),
        (
            "a test-made id's Connecting, own Sent",
            &[State(connecting_unknown), SENT],
            started,
        ),
        (
            "a test-made id's Exited, own Sent",
            &[State(exited_unknown), SENT],
            started,
        ),
        ("Started, own Sent again", &[SENT, SENT], started),
        (
            "Started, own Failed after it",
            &[SENT, Outcome(Who::Own, ConnectOutcome::Failed)],
            started,
        ),
        // A fresh state, then its own Sent.
        (
            "Connecting of P1, own Sent",
            &[State(connecting_p1), SENT],
            None,
        ),
        (
            "Connected of P1, own Sent",
            &[State(connected_p1), SENT],
            None,
        ),
        (
            "Connecting of P1, Exited of P1 (a fast failure), own Sent",
            &[State(connecting_p1), State(exited_p1), SENT],
            None,
        ),
        (
            "Connecting of P1, HelperDown, own Sent",
            &[State(connecting_p1), Down, SENT],
            None,
        ),
        (
            "Connecting of P1, then its own Failed",
            &[
                State(connecting_p1),
                Outcome(Who::Own, ConnectOutcome::Failed),
            ],
            None,
        ),
    ];
    for start in CONNECT_STARTS {
        for (name, msgs, want) in rows {
            let (mut m, t0, click) = connect_from(start);
            for msg in msgs {
                apply(&mut m, *msg, click, t0);
            }
            assert_eq!(m.pending(), want, "{name} from {:?}", start());
            if want.is_some() {
                assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), [], "{name}");
                assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), [], "{name}");
            }
        }
    }
}

/// T51 (Guard 3, r2 F1): a `Started` click ends only on a fresh state (`Connecting`/`Connected`
/// of P1) or `HelperDown`; every other state, from every Connect start state, keeps the Profile
/// items disabled. An earlier click's id does not end a later click.
#[test]
fn sent_and_started_release_rows() {
    let stale: [fn() -> TunnelState; 8] = [
        idle,
        exited_p1,
        exited_p2,
        connecting_p2,
        connected_p2,
        disconnecting,
        connecting_unknown,
        exited_unknown,
    ];
    let enders = [
        Msg::State(connecting_p1),
        Msg::State(connected_p1),
        Msg::Down,
    ];
    for start in CONNECT_STARTS {
        for ender in enders {
            let (mut m, t0, click) = connect_from(start);
            m.on_connect_outcome(click, ConnectOutcome::Sent);
            for state in stale {
                m.on_state(state(), t0, WALL);
                assert_eq!(
                    m.pending(),
                    Some(Pending::Started(id(P1))),
                    "{:?} from {:?}",
                    state(),
                    start()
                );
                assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
                assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), []);
            }
            apply(&mut m, ender, click, t0);
            assert_eq!(m.pending(), None, "{ender:?} from {:?}", start());
        }
    }
    // An earlier click's id does not end a later click.
    let (mut m, t0) = model(three());
    m.on_state(idle(), t0, WALL);
    let (_, old) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_connect_outcome(old, ConnectOutcome::AlreadyConnected);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P2)), t0));
    assert_ne!(old, click);
    m.on_connect_outcome(old, ConnectOutcome::Failed);
    assert_eq!(m.pending(), Some(Pending::Connect(id(P2))));
    m.on_connect_outcome(click, ConnectOutcome::Failed);
    assert_eq!(m.pending(), None);
}

/// The states a Disconnect of P1 can start from, as setups (the view enables it only there).
fn disconnect_starts() -> [(&'static str, Vec<TunnelState>); 3] {
    [
        ("Connected of P1", vec![connected_p1()]),
        ("Connecting of P1", vec![connecting_p1()]),
        ("Disconnecting", vec![connected_p1(), disconnecting()]),
    ]
}

/// T52 (Guard 3, the same rule for Disconnect): a Disconnect click of P1 ends only on its own
/// `DisconnectDone` together with a fresh state (`Idle`, `Exited` of P1), or a `Stopping` click
/// on `HelperDown`; the Quit path's Disconnect has its own id and does not end it.
#[test]
fn pending_disconnect_kept_until_its_own_done() {
    use Msg::{Done, Down, Outcome, State, Tick};
    let pending = Some(Pending::Disconnect(id(P1)));
    let stopping = Some(Pending::Stopping(id(P1)));
    let rows: [(&str, &[Msg], Option<Pending>); 22] = [
        ("Connected of P1 re-sent", &[State(connected_p1)], pending),
        ("Connecting of P1", &[State(connecting_p1)], pending),
        ("Disconnecting", &[State(disconnecting)], pending),
        ("Idle", &[State(idle)], pending),
        ("HelperDown", &[Down], pending),
        (
            "HelperDown → resubscribe → Connected of P1",
            &[Down, State(connected_p1)],
            pending,
        ),
        (
            "a ConnectOutcome with its id",
            &[Outcome(Who::Own, ConnectOutcome::AlreadyConnected)],
            pending,
        ),
        ("a never-issued id's done", &[Done(Who::Foreign)], pending),
        ("a tick", &[Tick], pending),
        // Its own done with no fresh state.
        ("own done, no state yet", &[DONE], stopping),
        (
            "Connected of P1 re-sent, own done",
            &[State(connected_p1), DONE],
            stopping,
        ),
        (
            "Disconnecting, own done",
            &[State(disconnecting), DONE],
            stopping,
        ),
        (
            "Exited of P2, own done",
            &[State(exited_p2), DONE],
            stopping,
        ),
        (
            "a test-made id's Exited, own done",
            &[State(exited_unknown), DONE],
            stopping,
        ),
        (
            "Stopping, Connected of P1 re-sent",
            &[DONE, State(connected_p1)],
            stopping,
        ),
        (
            "Stopping, Disconnecting",
            &[DONE, State(disconnecting)],
            stopping,
        ),
        ("Stopping, own done again", &[DONE, DONE], stopping),
        // A fresh state with its own done, in either order, or HelperDown after the done.
        ("Idle, own done", &[State(idle), DONE], None),
        ("Exited of P1, own done", &[State(exited_p1), DONE], None),
        ("own done, Idle", &[DONE, State(idle)], None),
        ("own done, Exited of P1", &[DONE, State(exited_p1)], None),
        ("own done, HelperDown", &[DONE, Down], None),
    ];
    for (start, setup) in disconnect_starts() {
        for (name, msgs, want) in rows {
            let (mut m, t0) = model(work());
            for s in &setup {
                m.on_state(s.clone(), t0, WALL);
            }
            let (_, click) = disconnect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
            for msg in msgs {
                apply(&mut m, *msg, click, t0);
            }
            assert_eq!(m.pending(), want, "{name} from {start}");
            if want.is_some() {
                m.on_state(connected_p1(), t0, WALL);
                assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), [], "{name}");
            }
        }
    }
    // The Quit path's Disconnect carries a new id; its done leaves the user's click pending.
    let (mut m, t0) = model(work());
    m.on_state(connected_p1(), t0, WALL);
    let (_, user) = disconnect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    let (_, quit) = disconnect_of(&m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0));
    assert_ne!(user, quit);
    m.on_disconnect_done(quit);
    assert_eq!(m.pending(), Some(Pending::Disconnect(id(P1))));
    m.on_disconnect_done(user);
    assert_eq!(m.pending(), Some(Pending::Stopping(id(P1))));
}

/// T57 (Guard 3 default branch): `is_fresh` over every pending kind × every state kind, with
/// P1, P2 and the test-made id `UNKNOWN`. Only the closed list in the module docs is fresh;
/// every other pair, including every state of the test-made id, is not.
#[test]
fn fresh_state_list_is_closed() {
    type Named = (&'static str, fn() -> TunnelState);
    let states: [Named; 11] = [
        ("idle", idle),
        ("disconnecting", disconnecting),
        ("connecting_p1", connecting_p1),
        ("connecting_p2", connecting_p2),
        ("connecting_unknown", connecting_unknown),
        ("connected_p1", connected_p1),
        ("connected_p2", connected_p2),
        ("connected_unknown", || connected(UNKNOWN, WALL)),
        ("exited_p1", exited_p1),
        ("exited_p2", exited_p2),
        ("exited_unknown", exited_unknown),
    ];
    let p1 = id(P1);
    let table: [(Pending, &[&str]); 4] = [
        (Pending::Connect(p1), &["connecting_p1", "connected_p1"]),
        (Pending::Started(p1), &["connecting_p1", "connected_p1"]),
        (Pending::Disconnect(p1), &["idle", "exited_p1"]),
        (Pending::Stopping(p1), &["idle", "exited_p1"]),
    ];
    for (what, fresh) in table {
        for (name, state) in states {
            assert_eq!(
                is_fresh(what, &state()),
                fresh.contains(&name),
                "{what:?} × {name}"
            );
        }
    }
}

/// A state set-up step of a table row.
type Step = Box<dyn Fn(&mut UiModel, Instant)>;

/// Task 011 T26: `Settings…` is enabled in every state and opens the window; while a Quit
/// waits a click does nothing.
#[test]
fn settings_item_enabled_and_opens() {
    let setups: Vec<(&str, Step)> = vec![
        ("starting", Box::new(|_, _| {})),
        ("down", Box::new(|m, _| m.on_helper_down())),
        (
            "idle",
            Box::new(|m, t| drop(m.on_state(TunnelState::Idle {}, t, WALL))),
        ),
        (
            "connected",
            Box::new(|m, t| drop(m.on_state(connected(P1, WALL), t, WALL))),
        ),
        (
            "pending click",
            Box::new(|m, t| {
                m.on_state(TunnelState::Idle {}, t, WALL);
                let _ = connect_of(&m.on_click(MenuId::Profile(id(P1)), t));
            }),
        ),
    ];
    for (name, setup) in setups {
        let (mut m, t0) = model(work());
        setup(&mut m, t0);
        assert_eq!(
            m.view(t0).item(MenuId::Settings),
            Some((true, false, "Settings…")),
            "{name}"
        );
        assert_eq!(
            m.on_click(MenuId::Settings, t0),
            [Effect::OpenSettings],
            "{name}"
        );
    }
    let (mut m, t0) = model(work());
    m.on_state(connected(P1, WALL), t0, WALL);
    assert_eq!(m.on_click(MenuId::Quit, t0), [Effect::AskQuit]);
    let _ = disconnect_of(&m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0));
    assert_eq!(m.on_click(MenuId::Settings, t0), []);
}

/// The id of the Profile item the view marks checked, if any.
fn checked_profile(v: &View) -> Option<ProfileId> {
    v.items.iter().find_map(|i| match i {
        ItemSpec::Item {
            id: MenuId::Profile(p),
            checked: true,
            ..
        } => Some(*p),
        _ => None,
    })
}

/// Task 011 T27: `active_profile` is the Profile the view marks active, in each state.
#[test]
fn active_profile_matches_view() {
    let cases: Vec<(&str, Step, Option<&str>)> = vec![
        ("starting", Box::new(|_, _| {}), None),
        (
            "idle",
            Box::new(|m, t| drop(m.on_state(TunnelState::Idle {}, t, WALL))),
            None,
        ),
        (
            "connecting P1",
            Box::new(|m, t| drop(m.on_state(connecting(P1), t, WALL))),
            Some(P1),
        ),
        (
            "connected P1",
            Box::new(|m, t| drop(m.on_state(connected(P1, WALL), t, WALL))),
            Some(P1),
        ),
        (
            "pending connect of P2",
            Box::new(|m, t| {
                m.on_state(TunnelState::Idle {}, t, WALL);
                let _ = connect_of(&m.on_click(MenuId::Profile(id(P2)), t));
            }),
            None,
        ),
        (
            "disconnecting after connected P1",
            Box::new(|m, t| {
                m.on_state(connected(P1, WALL), t, WALL);
                m.on_state(TunnelState::Disconnecting {}, t, WALL);
            }),
            Some(P1),
        ),
        (
            "exited P1",
            Box::new(|m, t| drop(m.on_state(exited(P1, ExitReason::AuthFailed), t, WALL))),
            None,
        ),
        ("down", Box::new(|m, _| m.on_helper_down()), None),
    ];
    for (name, setup, want) in cases {
        let (mut m, t0) = model(three());
        setup(&mut m, t0);
        assert_eq!(m.active_profile(), want.map(id), "{name}");
        assert_eq!(m.active_profile(), checked_profile(&m.view(t0)), "{name}");
    }
}

/// Task 013 T21: `AwaitingTrust` ends the click with no notice; while the trust flow is open
/// the Profile items are disabled and `Settings…`, `View logs`, `Quit` stay enabled;
/// `set_notice` shows a notice with no click.
#[test]
fn awaiting_trust_and_trust_busy() {
    let (mut m, t0) = model(three());
    m.on_state(TunnelState::Idle {}, t0, WALL);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_connect_outcome(click, ConnectOutcome::AwaitingTrust);
    assert_eq!(m.pending(), None);
    assert_eq!(m.view(t0).status, "Disconnected");
    m.set_trust_busy(true);
    let v = m.view(t0);
    assert!(profile_items(&v).iter().all(|r| !r.1), "{v:?}");
    for item in [MenuId::Settings, MenuId::ViewLogs, MenuId::Quit] {
        assert_eq!(v.item(item).map(|i| i.0), Some(true), "{item:?}");
    }
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), []);
    m.set_trust_busy(false);
    assert!(profile_items(&m.view(t0)).iter().all(|r| r.1));
    m.set_notice(Notice::PinNotSaved);
    let v = m.view(t0);
    assert_eq!(
        (v.icon, v.status.as_str()),
        (
            IconKind::Error,
            "Error: the server fingerprint could not be saved"
        )
    );
    // Connected elsewhere: trust_busy also freezes the active Profile's Disconnect item.
    m.on_state(connected(P1, WALL), t0, WALL);
    m.set_trust_busy(true);
    assert_eq!(
        m.view(t0).item(MenuId::Profile(id(P1))).map(|i| i.0),
        Some(false)
    );
}

fn sso_entry(i: &str, name: &str) -> ProfileEntry {
    ProfileEntry {
        auth: crate::profile::Auth::Sso,
        address: None,
        ..entry(i, name)
    }
}

/// An SSO model, idle, with its sign-in started for a click of `Work`.
fn signing_in() -> (UiModel, Instant, ClickId) {
    let (mut m, t) = model(vec![sso_entry(P1, "Work"), entry(P2, "Home")]);
    m.on_state(TunnelState::Idle {}, t, WALL);
    let (_, c) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t));
    m.on_sign_in_started(c);
    (m, t, c)
}

/// T30 (§4c): the sign-in status, the `Cancel sign-in` item and the end of each outcome; the
/// sign-in row wins over every link state.
#[test]
fn sign_in_status_and_cancel_item() {
    let (mut m, t, c) = signing_in();
    let v = m.view(t);
    assert_eq!(v.status, "Signing in to Work in your browser…");
    assert_eq!(v.icon, IconKind::Connecting);
    assert_eq!(
        v.item(MenuId::CancelSignIn),
        Some((true, false, "Cancel sign-in"))
    );
    for p in [P1, P2] {
        assert_eq!(
            v.item(MenuId::Profile(id(p))).map(|i| i.0),
            Some(false),
            "{p}"
        );
    }
    assert_eq!(m.signing_in(), Some(id(P1)));
    assert_eq!(
        m.on_click(MenuId::CancelSignIn, t),
        vec![Effect::CancelSignIn(c)]
    );
    // The sign-in row wins over a Helper outage.
    m.on_helper_down();
    assert_eq!(m.view(t).status, "Signing in to Work in your browser…");
    m.on_state(TunnelState::Idle {}, t, WALL);
    assert_eq!(
        m.on_connect_outcome(c, ConnectOutcome::SignInCancelled),
        vec![]
    );
    let v = m.view(t);
    assert_eq!(v.status, "Disconnected");
    assert_eq!(v.item(MenuId::CancelSignIn), None);
    assert_eq!(m.signing_in(), None);
    assert_eq!(m.on_click(MenuId::CancelSignIn, t), vec![]);
    for (notice, text) in [
        (Notice::SignInFailed, "Error: sign-in failed"),
        (Notice::SignInTimedOut, "Error: sign-in timed out"),
    ] {
        let (mut m, t, c) = signing_in();
        m.on_connect_outcome(c, ConnectOutcome::Notice(notice));
        let v = m.view(t);
        assert_eq!((v.status.as_str(), v.icon), (text, IconKind::Error));
        assert_eq!(v.item(MenuId::CancelSignIn), None);
    }
    // A sign-in ending in `Sent` leaves the status to the Tunnel states.
    let (mut m, t, c) = signing_in();
    m.on_connect_outcome(c, ConnectOutcome::Sent);
    m.on_state(connecting(P1), t, WALL);
    assert_eq!(m.view(t).status, "Connecting to Work…");
}

/// T30: `Cancel sign-in` is disabled while a Quit waits (no click is taken then).
#[test]
fn cancel_sign_in_disabled_while_quit_waits() {
    let (mut m, t, _c) = signing_in();
    m.quitting = Some(t + QUIT_WAIT);
    assert_eq!(
        m.view(t).item(MenuId::CancelSignIn),
        Some((false, false, "Cancel sign-in"))
    );
    assert_eq!(m.on_click(MenuId::CancelSignIn, t), vec![]);
}

/// T31 (§8): a second click while signing in does nothing.
#[test]
fn second_click_while_signing_in_does_nothing() {
    let (mut m, t, _c) = signing_in();
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t), vec![]);
    assert_eq!(m.on_click(MenuId::Profile(id(P2)), t), vec![]);
}

/// T32: a `SignInStarted` of another click, or with no pending Connect, changes nothing.
#[test]
fn sign_in_started_of_another_click_is_ignored() {
    let (mut m, t) = model(vec![sso_entry(P1, "Work")]);
    m.on_state(TunnelState::Idle {}, t, WALL);
    m.on_sign_in_started(ClickId::for_test(99));
    assert_eq!(m.signing_in(), None);
    let (_, c) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t));
    m.on_sign_in_started(ClickId::for_test(99));
    assert_eq!(m.signing_in(), None);
    assert_eq!(m.view(t).item(MenuId::CancelSignIn), None);
    m.on_sign_in_started(c);
    assert_eq!(m.signing_in(), Some(id(P1)));
}

/// T33b: the `cancel_sign_in` id both ways; look-alikes refused.
#[test]
fn cancel_sign_in_menu_id() {
    assert_eq!(MenuId::parse("cancel_sign_in"), Some(MenuId::CancelSignIn));
    assert_eq!(MenuId::CancelSignIn.to_string(), "cancel_sign_in");
    for bad in [
        "cancel_sign_in ",
        "Cancel_sign_in",
        "cancel-sign-in",
        "cancel_sign_in:x",
    ] {
        assert_eq!(MenuId::parse(bad), None, "{bad}");
    }
}

/// Task 045.02 T3 (Guard G1): `edit_profile:<uuid>` round trips; every other shape is refused.
#[test]
fn menu_id_edit_profile_round_trip() {
    let m = MenuId::EditProfile(id(P1));
    assert_eq!(m.to_string(), format!("edit_profile:{P1}"));
    assert_eq!(MenuId::parse(&m.to_string()), Some(m));
    let upper = format!("edit_profile:{}", P1.to_uppercase());
    let trailing = format!("edit_profile:{P1} ");
    // A construct defined here, which no parser arm knows.
    let unknown = format!("open_window:{P1}");
    for s in [
        "edit_profile:",
        "edit_profile:x",
        upper.as_str(),
        trailing.as_str(),
        unknown.as_str(),
    ] {
        assert_eq!(MenuId::parse(s), None, "{s:?}");
    }
}
