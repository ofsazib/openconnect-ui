//! Task 025 T30, T30a, T31: the Settings window's Routing section on the state model.

use super::*;
use crate::profile::{ProfileFields, Reason, RoutingInput};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str, routing: RoutingInput) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        routing,
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn only() -> RoutingInput {
    RoutingInput {
        mode: Some("only".into()),
        include: vec!["10.0.0.0/8".into(), "2001:db8::/32".into()],
        extra: vec!["172.16.0.0/12".into()],
    }
}

fn work() -> Vec<Profile> {
    vec![
        profile(P1, "Work", only()),
        profile(P2, "Home", RoutingInput::default()),
    ]
}

fn result(outcome: Outcome) -> SettingsMsg {
    SettingsMsg::Worker(JobResult {
        list: work(),
        read_only: None,
        outcome,
    })
}

fn jobs(effects: Vec<SettingsEffect>) -> Vec<Job> {
    effects
        .into_iter()
        .filter_map(|e| match e {
            SettingsEffect::Run(j) => Some(*j),
            _ => None,
        })
        .collect()
}

/// A state with `select` selected and its statuses answered.
fn opened(select: &str) -> SettingsState {
    let (mut s, _) = SettingsState::new(work(), None);
    s.update(result(Outcome::Loaded));
    // `Loaded` selects the first row by name: "Home" (P2).
    s.update(result(Outcome::Status {
        id: id(P2),
        status: PasswordStatus::NotStored,
        totp: TotpStatus::NotStored,
    }));
    if select == P1 {
        s.update(SettingsMsg::Select(id(P1)));
        s.update(result(Outcome::Status {
            id: id(P1),
            status: PasswordStatus::NotStored,
            totp: TotpStatus::NotStored,
        }));
    }
    assert!(!s.is_busy());
    s
}

fn set_row(s: &mut SettingsState, list: RouteList, i: usize, text: &str) {
    let mut e = s.edit();
    let rows = match list {
        RouteList::Include => &mut e.include,
        RouteList::Extra => &mut e.extra,
    };
    let Text::Edit(b) = std::mem::replace(&mut rows[i], Text::Show("")) else {
        panic!("row {i} of {list:?} is not editable")
    };
    *b = text.into();
}

fn save_input(s: &mut SettingsState) -> ProfileInput {
    match jobs(s.update(SettingsMsg::Save)).as_slice() {
        [Job::Save { input, .. }] => input.clone(),
        other => panic!("{other:?}"),
    }
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// T30: the form shows the Profile's routing; the three messages change the buffers and the
/// dirty flag; Add stops at 64; a Remove past the list does nothing; Save writes the exact
/// routing; Revert restores it.
#[test]
fn routing_section_on_the_state_model() {
    let mut s = opened(P1);
    let f = &s.form().fields;
    assert_eq!(f.routing_mode, RoutingMode::Only);
    assert_eq!(f.include, strings(&["10.0.0.0/8", "2001:db8::/32"]));
    assert_eq!(f.extra, strings(&["172.16.0.0/12"]));
    let v = s.view();
    assert_eq!(v.routing_mode, RoutingMode::Only);
    assert!(v.add_include && v.add_extra);
    assert!(!s.is_dirty());

    s.update(SettingsMsg::AddNetwork(RouteList::Extra));
    assert_eq!(s.form().fields.extra, strings(&["172.16.0.0/12", ""]));
    assert!(s.is_dirty());
    set_row(&mut s, RouteList::Extra, 1, "192.168.1.0/24");
    s.update(SettingsMsg::RemoveNetwork(RouteList::Include, 99));
    assert_eq!(s.form().fields.include.len(), 2);
    s.update(SettingsMsg::RemoveNetwork(RouteList::Include, 0));
    assert_eq!(s.form().fields.include, strings(&["2001:db8::/32"]));
    let input = save_input(&mut s);
    assert_eq!(
        input.routing,
        RoutingInput {
            mode: Some("only".into()),
            include: strings(&["2001:db8::/32"]),
            extra: strings(&["172.16.0.0/12", "192.168.1.0/24"]),
        }
    );

    let mut s = opened(P1);
    s.update(SettingsMsg::RemoveNetwork(RouteList::Extra, 0));
    s.update(SettingsMsg::SetRoutingMode(RoutingMode::Server));
    assert!(s.is_dirty());
    assert!(
        !s.view().add_include,
        "the include list is hidden in server mode"
    );
    s.update(SettingsMsg::AddNetwork(RouteList::Include));
    assert_eq!(
        s.form().fields.include.len(),
        2,
        "no row added while hidden"
    );
    s.update(SettingsMsg::Revert);
    assert_eq!(s.form().fields.routing_mode, RoutingMode::Only);
    assert_eq!(s.form().fields.extra, strings(&["172.16.0.0/12"]));
    assert!(!s.is_dirty());

    // Add stops at 64 rows.
    let mut s = opened(P2);
    for _ in 0..70 {
        s.update(SettingsMsg::AddNetwork(RouteList::Extra));
    }
    assert_eq!(s.form().fields.extra.len(), 64);
    assert!(!s.view().add_extra);
    assert!(!s.view().add_include, "server mode");
}

/// T30 (AC1 field errors): each refused row names itself; `only` without a row names the list;
/// a duplicate names the later row; an empty row is `Required`; nothing is saved.
#[test]
fn routing_validation_errors() {
    let mut s = opened(P2);
    s.update(SettingsMsg::SetRoutingMode(RoutingMode::Only));
    assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
    assert_eq!(
        s.view().errors,
        [(FormField::IncludeList, "Add at least one network")]
    );
    for _ in 0..3 {
        s.update(SettingsMsg::AddNetwork(RouteList::Include));
    }
    s.update(SettingsMsg::AddNetwork(RouteList::Extra));
    set_row(&mut s, RouteList::Include, 0, "10.0.0.0/8");
    set_row(&mut s, RouteList::Include, 1, "10.0.0.1/8");
    set_row(&mut s, RouteList::Extra, 0, "10.0.0.0/8");
    assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
    assert_eq!(
        s.view().errors,
        [
            (
                FormField::Include(1),
                text::field_text(FormField::Include(1), Reason::HostBits)
            ),
            (FormField::Include(2), "Required"),
            (FormField::Extra(0), "Already in a route list"),
        ]
    );
    assert_eq!(
        s.view().error(FormField::Include(1)),
        Some("Host bits must be zero (e.g. 10.0.0.0/8, not 10.0.0.1/8)")
    );
    for (text, want) in [
        ("127.0.0.0/8", Reason::Reserved),
        ("2001:DB8::/32", Reason::NotCanonical),
        ("10.0.0.0/33", Reason::OutOfRange),
        ("$(id)", Reason::BadFormat),
    ] {
        set_row(&mut s, RouteList::Extra, 0, text);
        assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
        assert_eq!(
            s.view().error(FormField::Extra(0)),
            Some(text::field_text(FormField::Extra(0), want)),
            "{text}"
        );
    }
    s.update(SettingsMsg::RemoveNetwork(RouteList::Include, 2));
    assert!(s.view().errors.is_empty(), "a removal clears the errors");
    set_row(&mut s, RouteList::Include, 1, "10.1.0.0/16");
    set_row(&mut s, RouteList::Extra, 0, "fd00::/16");
    let input = save_input(&mut s);
    assert_eq!(
        input.routing,
        RoutingInput {
            mode: Some("only".into()),
            include: strings(&["10.0.0.0/8", "10.1.0.0/16"]),
            extra: strings(&["fd00::/16"]),
        }
    );
}

/// T30a (plan fix F3): in `server` mode the hidden `include` rows are neither checked nor
/// written; back in `only` mode they are checked again.
#[test]
fn server_mode_ignores_hidden_include_rows() {
    let mut s = opened(P2);
    s.update(SettingsMsg::SetRoutingMode(RoutingMode::Only));
    for _ in 0..3 {
        s.update(SettingsMsg::AddNetwork(RouteList::Include));
    }
    s.update(SettingsMsg::AddNetwork(RouteList::Extra));
    set_row(&mut s, RouteList::Include, 0, "bad");
    set_row(&mut s, RouteList::Include, 2, "172.16.0.0/12");
    set_row(&mut s, RouteList::Extra, 0, "172.16.0.0/12");
    s.update(SettingsMsg::SetRoutingMode(RoutingMode::Server));
    assert!(validate(s.form()).is_ok());
    s.update(SettingsMsg::SetRoutingMode(RoutingMode::Only));
    assert_eq!(
        s.form().fields.include,
        strings(&["bad", "", "172.16.0.0/12"])
    );
    assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
    assert_eq!(
        s.view().errors,
        [
            (
                FormField::Include(0),
                text::field_text(FormField::Include(0), Reason::BadFormat)
            ),
            (FormField::Include(1), "Required"),
            (FormField::Extra(0), "Already in a route list"),
        ]
    );
    s.update(SettingsMsg::SetRoutingMode(RoutingMode::Server));
    let input = save_input(&mut s);
    assert_eq!(
        input.routing,
        RoutingInput {
            mode: Some("server".into()),
            include: Vec::new(),
            extra: strings(&["172.16.0.0/12"]),
        }
    );
}

type MakeState = fn() -> SettingsState;

/// T31: the three routing messages change nothing while busy, read-only, with a prompt open or
/// with the import sheet open; their rows are shown only.
#[test]
fn routing_messages_filtered() {
    let msgs = [
        SettingsMsg::SetRoutingMode(RoutingMode::Server),
        SettingsMsg::AddNetwork(RouteList::Include),
        SettingsMsg::AddNetwork(RouteList::Extra),
        SettingsMsg::RemoveNetwork(RouteList::Include, 0),
        SettingsMsg::RemoveNetwork(RouteList::Extra, 0),
    ];
    let states: [(&str, MakeState); 4] = [
        ("busy", || {
            let mut s = opened(P1);
            s.update(SettingsMsg::AddNetwork(RouteList::Extra));
            set_row(&mut s, RouteList::Extra, 1, "192.168.1.0/24");
            assert_eq!(jobs(s.update(SettingsMsg::Save)).len(), 1);
            assert!(s.is_busy());
            s
        }),
        ("read-only", || {
            let mut s = opened(P1);
            s.update(SettingsMsg::Worker(JobResult {
                list: work(),
                read_only: Some(ReadOnlyCause::Unavailable),
                outcome: Outcome::Loaded,
            }));
            s
        }),
        ("prompt", || {
            let mut s = opened(P1);
            s.update(SettingsMsg::DeleteClicked);
            assert!(s.prompt().is_some());
            s
        }),
        ("import sheet", || {
            let mut s = opened(P1);
            s.update(SettingsMsg::OpenImport);
            assert!(s.import_sheet().is_some());
            s
        }),
    ];
    for (name, make) in states {
        for msg in &msgs {
            let mut s = make();
            let before = format!("{:?}", s.form().fields);
            let rows = (
                s.form().fields.include.clone(),
                s.form().fields.extra.clone(),
            );
            assert!(s.update(msg.clone()).is_empty(), "{name} {msg:?}");
            assert_eq!(format!("{:?}", s.form().fields), before, "{name} {msg:?}");
            assert_eq!(
                (
                    s.form().fields.include.clone(),
                    s.form().fields.extra.clone()
                ),
                rows,
                "{name} {msg:?}"
            );
        }
        let mut s = make();
        let v = s.view();
        assert!(!v.add_include && !v.add_extra, "{name}");
        let e = s.edit();
        assert!(
            e.include
                .iter()
                .chain(e.extra.iter())
                .all(|t| matches!(t, Text::Show(_))),
            "{name}"
        );
    }
}
