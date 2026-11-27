//! Task 026 T24–T26: the Settings window's DNS section on the state model.

use super::*;
use crate::profile::{DnsInput, ProfileFields, Reason};

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn profile(i: &str, name: &str, dns: DnsInput) -> Profile {
    let fields = ProfileFields::parse(&ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com".into(),
        username: "alice".into(),
        dns,
        ..ProfileInput::default()
    })
    .unwrap();
    Profile::new(id(i), fields)
}

fn custom() -> DnsInput {
    DnsInput {
        mode: Some("custom".into()),
        servers: vec!["9.9.9.9".into(), "2620:fe::fe".into()],
        search_domains: vec!["corp.example".into()],
    }
}

fn work() -> Vec<Profile> {
    vec![
        profile(P1, "Work", custom()),
        profile(P2, "Home", DnsInput::default()),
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

fn set_row(s: &mut SettingsState, list: DnsList, i: usize, text: &str) {
    let mut e = s.edit();
    let rows = match list {
        DnsList::Servers => &mut e.dns_servers,
        DnsList::SearchDomains => &mut e.search_domains,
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

/// T24 (§13 Settings lists via the state model, D4, D16): the form shows the Profile's DNS; the
/// three messages change the buffers and the dirty flag; Add stops at 4 servers and 8 domains
/// and works only in `Custom`; a Remove past the list does nothing; Save writes the exact DNS;
/// Revert restores it.
#[test]
fn dns_section_on_the_state_model() {
    let mut s = opened(P1);
    let f = &s.form().fields;
    assert_eq!(f.dns_mode, DnsMode::Custom);
    assert_eq!(f.dns_servers, strings(&["9.9.9.9", "2620:fe::fe"]));
    assert_eq!(f.search_domains, strings(&["corp.example"]));
    let v = s.view();
    assert_eq!(v.dns_mode, DnsMode::Custom);
    assert!(v.add_dns_server && v.add_search_domain);
    assert!(!s.is_dirty());

    s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
    assert_eq!(s.form().fields.dns_servers.len(), 3);
    assert!(s.is_dirty());
    set_row(&mut s, DnsList::Servers, 2, "1.1.1.1");
    s.update(SettingsMsg::RemoveDnsEntry(DnsList::Servers, 99));
    assert_eq!(s.form().fields.dns_servers.len(), 3);
    s.update(SettingsMsg::RemoveDnsEntry(DnsList::Servers, 0));
    let input = save_input(&mut s);
    assert_eq!(
        input.dns,
        DnsInput {
            mode: Some("custom".into()),
            servers: strings(&["2620:fe::fe", "1.1.1.1"]),
            search_domains: strings(&["corp.example"]),
        }
    );

    let mut s = opened(P1);
    s.update(SettingsMsg::SetDnsMode(DnsMode::Server));
    assert!(s.is_dirty());
    let v = s.view();
    assert!(
        !v.add_dns_server && !v.add_search_domain,
        "hidden in server"
    );
    s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
    assert_eq!(s.form().fields.dns_servers.len(), 2, "no row while hidden");
    s.update(SettingsMsg::SetDnsMode(DnsMode::Custom));
    assert_eq!(
        s.form().fields.dns_servers,
        strings(&["9.9.9.9", "2620:fe::fe"]),
        "rows kept across a mode switch"
    );
    s.update(SettingsMsg::SetDnsMode(DnsMode::Server));
    s.update(SettingsMsg::Revert);
    assert_eq!(s.form().fields.dns_mode, DnsMode::Custom);
    assert!(!s.is_dirty());

    // Add stops at 4 servers and 8 domains.
    let mut s = opened(P2);
    s.update(SettingsMsg::SetDnsMode(DnsMode::Custom));
    for _ in 0..10 {
        s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
        s.update(SettingsMsg::AddDnsEntry(DnsList::SearchDomains));
    }
    assert_eq!(s.form().fields.dns_servers.len(), 4);
    assert_eq!(s.form().fields.search_domains.len(), 8);
    let v = s.view();
    assert!(!v.add_dns_server && !v.add_search_domain);
}

/// T24 (D4): `Server` mode skips both lists, even invalid hidden rows, and writes them empty.
#[test]
fn server_mode_ignores_hidden_dns_rows() {
    let mut s = opened(P2);
    s.update(SettingsMsg::SetDnsMode(DnsMode::Custom));
    s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
    s.update(SettingsMsg::AddDnsEntry(DnsList::SearchDomains));
    set_row(&mut s, DnsList::Servers, 0, "127.0.0.1");
    set_row(&mut s, DnsList::SearchDomains, 0, "a.com.");
    s.update(SettingsMsg::SetDnsMode(DnsMode::Server));
    let input = save_input(&mut s);
    assert_eq!(
        input.dns,
        DnsInput {
            mode: Some("server".into()),
            servers: Vec::new(),
            search_domains: Vec::new(),
        }
    );
}

/// T25 (AC1 field errors, D7, D8): each refused row names itself with its text; `custom`
/// without a server names the list; a duplicate names the later row; nothing is saved; a valid
/// Save stores the normalised texts.
#[test]
fn dns_validation_errors() {
    let mut s = opened(P2);
    s.update(SettingsMsg::SetDnsMode(DnsMode::Custom));
    assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
    assert_eq!(
        s.view().errors,
        [(FormField::DnsServerList, "Add at least one DNS server")]
    );

    let servers = [
        ("", Reason::Empty),
        ("1.1.1.1; id", Reason::BadFormat),
        ("127.0.0.1", Reason::Reserved),
        ("fe80::1", Reason::Reserved),
        ("9.9.9.9", Reason::Duplicate),
    ];
    let long = "x".repeat(64);
    let domains = [
        ("exa mple.com", Reason::Whitespace),
        ("a.com.", Reason::BadFormat),
        (long.as_str(), Reason::TooLong),
        ("corp.example", Reason::Duplicate),
    ];
    let mut s = opened(P2);
    s.update(SettingsMsg::SetDnsMode(DnsMode::Custom));
    for _ in 0..4 {
        s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
    }
    for _ in 0..5 {
        s.update(SettingsMsg::AddDnsEntry(DnsList::SearchDomains));
    }
    set_row(&mut s, DnsList::Servers, 0, "9.9.9.9");
    for (i, (text, _)) in servers.iter().enumerate().skip(1).take(3) {
        set_row(&mut s, DnsList::Servers, i, text);
    }
    set_row(&mut s, DnsList::SearchDomains, 0, "CORP.example");
    for (i, (text, _)) in domains.iter().enumerate() {
        set_row(&mut s, DnsList::SearchDomains, i + 1, text);
    }
    assert!(jobs(s.update(SettingsMsg::Save)).is_empty());
    let mut want: Vec<(FormField, &str)> = servers
        .iter()
        .enumerate()
        .skip(1)
        .take(3)
        .map(|(i, (_, r))| {
            let f = FormField::DnsServer(i);
            (f, text::field_text(f, *r))
        })
        .collect();
    want.extend(domains.iter().enumerate().map(|(i, (_, r))| {
        let f = FormField::SearchDomain(i + 1);
        (f, text::field_text(f, *r))
    }));
    assert_eq!(s.view().errors, want);
    assert_eq!(
        text::field_text(FormField::DnsServer(0), Reason::Duplicate),
        "Already in the list"
    );
    assert_eq!(
        text::field_text(FormField::DnsServerList, Reason::TooMany),
        "At most 4 DNS servers"
    );
    assert_eq!(
        text::field_text(FormField::SearchDomainList, Reason::TooMany),
        "At most 8 search domains"
    );
    assert_eq!(
        text::field_text(FormField::Extra(0), Reason::TooMany),
        "At most 64 networks"
    );
    assert_eq!(
        text::field_text(FormField::DnsServer(0), Reason::Reserved),
        "Not a unicast address (loopback, link-local, multicast, reserved or unspecified)"
    );
    assert_eq!(
        text::field_text(FormField::SearchDomainList, Reason::NotSupported),
        "Only used with \"Use these DNS servers\""
    );

    // A valid Save: the input keeps the typed texts; the store normalises them.
    let mut s = opened(P2);
    s.update(SettingsMsg::SetDnsMode(DnsMode::Custom));
    s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
    s.update(SettingsMsg::AddDnsEntry(DnsList::SearchDomains));
    s.update(SettingsMsg::AddDnsEntry(DnsList::SearchDomains));
    set_row(&mut s, DnsList::Servers, 0, "2001:DB8::1");
    set_row(&mut s, DnsList::SearchDomains, 0, "Corp.Example");
    set_row(&mut s, DnsList::SearchDomains, 1, "bücher.example");
    let input = save_input(&mut s);
    let stored = ProfileFields::parse(&input).unwrap().dns().to_input();
    assert_eq!(
        stored,
        DnsInput {
            mode: Some("custom".into()),
            servers: strings(&["2001:db8::1"]),
            search_domains: strings(&["corp.example", "xn--bcher-kva.example"]),
        }
    );
}

type MakeState = fn() -> SettingsState;

/// T26: the three DNS messages change nothing while busy, read-only, with a prompt open or with
/// the import sheet open; their rows are shown only.
#[test]
fn dns_messages_filtered() {
    let msgs = [
        SettingsMsg::SetDnsMode(DnsMode::Server),
        SettingsMsg::AddDnsEntry(DnsList::Servers),
        SettingsMsg::AddDnsEntry(DnsList::SearchDomains),
        SettingsMsg::RemoveDnsEntry(DnsList::Servers, 0),
        SettingsMsg::RemoveDnsEntry(DnsList::SearchDomains, 0),
    ];
    let states: [(&str, MakeState); 4] = [
        ("busy", || {
            let mut s = opened(P1);
            s.update(SettingsMsg::AddDnsEntry(DnsList::Servers));
            set_row(&mut s, DnsList::Servers, 2, "1.1.1.1");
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
                s.form().fields.dns_servers.clone(),
                s.form().fields.search_domains.clone(),
            );
            assert!(s.update(msg.clone()).is_empty(), "{name} {msg:?}");
            assert_eq!(format!("{:?}", s.form().fields), before, "{name} {msg:?}");
            assert_eq!(
                (
                    s.form().fields.dns_servers.clone(),
                    s.form().fields.search_domains.clone()
                ),
                rows,
                "{name} {msg:?}"
            );
        }
        let mut s = make();
        let v = s.view();
        assert!(!v.add_dns_server && !v.add_search_domain, "{name}");
        let e = s.edit();
        assert!(
            e.dns_servers
                .iter()
                .chain(e.search_domains.iter())
                .all(|t| matches!(t, Text::Show(_))),
            "{name}"
        );
    }
}
