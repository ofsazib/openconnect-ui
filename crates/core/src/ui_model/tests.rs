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
            ItemSpec::item(MenuId::Settings, "Settings…", false, false),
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

/// T5 (Guard 3, unit): the first click connects, the next does nothing until a state or outcome.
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
    assert_eq!(m.pending(), Some(Pending::Disconnect));
    assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), []);
    m.on_disconnect_done(click);
    assert_eq!(m.pending(), None);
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
            Notice::NoSavedPassword(id(P1)),
            "No saved password for Work",
            IconKind::Disconnected,
        ),
        (
            Notice::NoSavedPassword(id(UNKNOWN)),
            "No saved password for unknown Profile",
            IconKind::Disconnected,
        ),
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
    for disabled in [MenuId::Status, MenuId::Settings, MenuId::NoProfiles] {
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
                ItemSpec::item(MenuId::Settings, "Settings…", false, false),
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
    assert!(!m.tray_due(t0 + Duration::from_millis(4_999)));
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

/// `ProfileEntry::of` takes the id and the name of a Profile.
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
    assert_eq!(ProfileEntry::of(&p), entry(P1, "Work"));
}

/// A message to the model in a T50 row: what it does to `m`, given the pending click's id.
type Step = fn(&mut UiModel, ClickId, Instant);

/// An id the model never issued (it counts up from 1).
const FOREIGN: ClickId = ClickId(u64::MAX);

/// T50 (Guard 3, r1 F1 class): only the click's own result ends the pending click. Each row
/// starts from `Idle` with a pending `Connect` of P1 (no outcome yet), applies its messages, then
/// checks the pending value and that a second click on P1 and P2 does nothing.
#[test]
fn pending_connect_kept_until_its_own_result() {
    let idle: Step = |m, _, t| {
        m.on_state(TunnelState::Idle {}, t, WALL);
    };
    let down: Step = |m, _, _| m.on_helper_down();
    let rows: [(&str, &[Step], Option<Pending>); 20] = [
        // r1 F1 shapes: the stream re-sends a state, or fails and comes back.
        ("Idle re-sent", &[idle], Some(Pending::Connect(id(P1)))),
        (
            "Lagged / TooManySubscribers resubscribe → Idle",
            &[idle, idle],
            Some(Pending::Connect(id(P1))),
        ),
        ("HelperDown", &[down], Some(Pending::Connect(id(P1)))),
        (
            "HelperDown → resubscribe → Idle",
            &[down, idle],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "Exited of P1 re-sent",
            &[|m, _, t| {
                m.on_state(exited(P1, ExitReason::AuthFailed), t, WALL);
            }],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "Connecting of P2",
            &[|m, _, t| {
                m.on_state(connecting(P2), t, WALL);
            }],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "Connected of P2",
            &[|m, _, t| {
                m.on_state(connected(P2, WALL), t, WALL);
            }],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "Connecting of P1",
            &[|m, _, t| {
                m.on_state(connecting(P1), t, WALL);
            }],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "Disconnecting",
            &[|m, _, t| {
                m.on_state(TunnelState::Disconnecting {}, t, WALL);
            }],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "an outcome with an id the model never issued",
            &[|m, _, _| m.on_connect_outcome(FOREIGN, ConnectOutcome::Failed)],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "DisconnectDone with its own id",
            &[|m, c, _| m.on_disconnect_done(c)],
            Some(Pending::Connect(id(P1))),
        ),
        (
            "a tick",
            &[|m, _, t| {
                m.on_tick(t);
            }],
            Some(Pending::Connect(id(P1))),
        ),
        // Its own outcome.
        (
            "own AlreadyConnected",
            &[|m, c, _| m.on_connect_outcome(c, ConnectOutcome::AlreadyConnected)],
            None,
        ),
        (
            "own Failed",
            &[|m, c, _| m.on_connect_outcome(c, ConnectOutcome::Failed)],
            None,
        ),
        (
            "own Notice",
            &[|m, c, _| m.on_connect_outcome(c, ConnectOutcome::Notice(Notice::KeychainLocked))],
            None,
        ),
        (
            "own Sent, no state yet",
            &[|m, c, _| m.on_connect_outcome(c, ConnectOutcome::Sent)],
            Some(Pending::Started(id(P1))),
        ),
        (
            "Idle re-sent, own Sent",
            &[idle, |m, c, _| {
                m.on_connect_outcome(c, ConnectOutcome::Sent)
            }],
            Some(Pending::Started(id(P1))),
        ),
        (
            "Connecting of P2, own Sent",
            &[
                |m, _, t| {
                    m.on_state(connecting(P2), t, WALL);
                },
                |m, c, _| m.on_connect_outcome(c, ConnectOutcome::Sent),
            ],
            Some(Pending::Started(id(P1))),
        ),
        (
            "Started, own Sent again",
            &[
                |m, c, _| m.on_connect_outcome(c, ConnectOutcome::Sent),
                |m, c, _| m.on_connect_outcome(c, ConnectOutcome::Sent),
            ],
            Some(Pending::Started(id(P1))),
        ),
        (
            "Started, own Failed after it",
            &[
                |m, c, _| m.on_connect_outcome(c, ConnectOutcome::Sent),
                |m, c, _| m.on_connect_outcome(c, ConnectOutcome::Failed),
            ],
            Some(Pending::Started(id(P1))),
        ),
    ];
    for (name, steps, want) in rows {
        let (mut m, t0) = model(three());
        m.on_state(TunnelState::Idle {}, t0, WALL);
        let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
        for step in steps {
            step(&mut m, click, t0);
        }
        assert_eq!(m.pending(), want, "{name}");
        if want.is_some() {
            assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), [], "{name}");
            assert_eq!(m.on_click(MenuId::Profile(id(P2)), t0), [], "{name}");
        }
    }
}

/// T51 (Guard 3): a stream state of the click's Tunnel before its `Sent` ends the click on
/// `Sent`; a `Started` click ends on the next state or `HelperDown`, and never on a stale id.
#[test]
fn sent_and_started_release_rows() {
    let of_click: [fn() -> TunnelState; 4] = [
        || connecting(P1),
        || connected(P1, WALL),
        || exited(P1, ExitReason::AuthFailed),
        || TunnelState::Disconnecting {},
    ];
    for state in of_click {
        let (mut m, t0) = model(three());
        m.on_state(TunnelState::Idle {}, t0, WALL);
        let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
        m.on_state(state(), t0, WALL);
        assert_eq!(m.pending(), Some(Pending::Connect(id(P1))), "{:?}", state());
        m.on_connect_outcome(click, ConnectOutcome::Sent);
        assert_eq!(m.pending(), None, "{:?}", state());
    }
    let started_ends: [(&str, Step); 5] = [
        ("Idle", |m, _, t| {
            m.on_state(TunnelState::Idle {}, t, WALL);
        }),
        ("Connecting of P1", |m, _, t| {
            m.on_state(connecting(P1), t, WALL);
        }),
        ("Connected of P2", |m, _, t| {
            m.on_state(connected(P2, WALL), t, WALL);
        }),
        ("Exited of P1", |m, _, t| {
            m.on_state(exited(P1, ExitReason::AuthFailed), t, WALL);
        }),
        ("HelperDown", |m, _, _| m.on_helper_down()),
    ];
    for (name, step) in started_ends {
        let (mut m, t0) = model(three());
        m.on_state(TunnelState::Idle {}, t0, WALL);
        let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
        m.on_connect_outcome(click, ConnectOutcome::Sent);
        assert_eq!(m.pending(), Some(Pending::Started(id(P1))), "{name}");
        assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), [], "{name}");
        step(&mut m, click, t0);
        assert_eq!(m.pending(), None, "{name}");
    }
    // An earlier click's id does not end a later click.
    let (mut m, t0) = model(three());
    m.on_state(TunnelState::Idle {}, t0, WALL);
    let (_, old) = connect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    m.on_connect_outcome(old, ConnectOutcome::AlreadyConnected);
    let (_, click) = connect_of(&m.on_click(MenuId::Profile(id(P2)), t0));
    assert_ne!(old, click);
    m.on_connect_outcome(old, ConnectOutcome::Failed);
    assert_eq!(m.pending(), Some(Pending::Connect(id(P2))));
    m.on_connect_outcome(click, ConnectOutcome::Failed);
    assert_eq!(m.pending(), None);
}

/// T52 (Guard 3, the same class for Disconnect): a pending Disconnect ends only on its own
/// `DisconnectDone`; the Quit path's Disconnect has its own id and does not end it.
#[test]
fn pending_disconnect_kept_until_its_own_done() {
    let rows: [(&str, Step); 8] = [
        ("Connected of P1 re-sent", |m, _, t| {
            m.on_state(connected(P1, WALL), t, WALL);
        }),
        ("Disconnecting", |m, _, t| {
            m.on_state(TunnelState::Disconnecting {}, t, WALL);
        }),
        ("Idle", |m, _, t| {
            m.on_state(TunnelState::Idle {}, t, WALL);
        }),
        ("HelperDown", |m, _, _| m.on_helper_down()),
        ("HelperDown → Connected of P1", |m, _, t| {
            m.on_helper_down();
            m.on_state(connected(P1, WALL), t, WALL);
        }),
        ("a ConnectOutcome with its id", |m, c, _| {
            m.on_connect_outcome(c, ConnectOutcome::AlreadyConnected);
        }),
        ("DisconnectDone with an id never issued", |m, _, _| {
            m.on_disconnect_done(FOREIGN);
        }),
        ("a tick", |m, _, t| {
            m.on_tick(t);
        }),
    ];
    for (name, step) in rows {
        let (mut m, t0) = model(work());
        m.on_state(connected(P1, WALL), t0, WALL);
        let (_, click) = disconnect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
        step(&mut m, click, t0);
        assert_eq!(m.pending(), Some(Pending::Disconnect), "{name}");
        m.on_state(connected(P1, WALL), t0, WALL);
        assert_eq!(m.on_click(MenuId::Profile(id(P1)), t0), [], "{name}");
        m.on_disconnect_done(click);
        assert_eq!(m.pending(), None, "{name}");
    }
    // The Quit path's Disconnect carries a new id; its done leaves the user's click pending.
    let (mut m, t0) = model(work());
    m.on_state(connected(P1, WALL), t0, WALL);
    let (_, user) = disconnect_of(&m.on_click(MenuId::Profile(id(P1)), t0));
    let (_, quit) = disconnect_of(&m.on_quit_answer(QuitChoice::DisconnectAndQuit, t0));
    assert_ne!(user, quit);
    m.on_disconnect_done(quit);
    assert_eq!(m.pending(), Some(Pending::Disconnect));
    m.on_disconnect_done(user);
    assert_eq!(m.pending(), None);
}
