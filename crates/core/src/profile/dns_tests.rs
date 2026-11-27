//! Tests of the DNS rule (task 026: T1–T6, T12).

use super::*;

fn input(mode: Option<&str>, servers: &[&str], domains: &[&str]) -> DnsInput {
    DnsInput {
        mode: mode.map(Into::into),
        servers: servers.iter().map(|s| (*s).to_owned()).collect(),
        search_domains: domains.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// A valid label of `n` bytes.
fn label(n: usize) -> String {
    "a".repeat(n)
}

/// A valid name of exactly `n` bytes (63-byte labels, then a shorter last one).
fn name_of(n: usize) -> String {
    let mut parts = Vec::new();
    let mut left = n;
    while left > 64 {
        parts.push(label(63));
        left -= 64;
    }
    parts.push(label(left));
    let s = parts.join(".");
    assert_eq!(s.len(), n);
    s
}

/// T1 (D5, D6): accepted servers, stored as std's `Display`; both sides of each reserved
/// boundary; the env value of each family.
#[test]
fn servers_accepted() {
    for (raw, stored) in [
        ("9.9.9.9", "9.9.9.9"),
        ("1.0.0.0", "1.0.0.0"),
        ("126.255.255.255", "126.255.255.255"),
        ("128.0.0.0", "128.0.0.0"),
        ("169.253.255.255", "169.253.255.255"),
        ("169.255.0.0", "169.255.0.0"),
        ("223.255.255.255", "223.255.255.255"),
        ("100.64.0.1", "100.64.0.1"),
        ("1::1", "1::1"),
        ("fe7f::1", "fe7f::1"),
        ("fec0::1", "fec0::1"),
        ("fd00::53", "fd00::53"),
        ("64:ff9b::808:808", "64:ff9b::808:808"),
        ("100::1", "100::1"),
        ("2001:DB8:0:0::1", "2001:db8::1"),
        ("2620:fe::fe", "2620:fe::fe"),
    ] {
        let s = DnsServer::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e:?}"));
        assert_eq!(s.to_string(), stored, "{raw}");
        assert_eq!(s.is_v6(), raw.contains(':'), "{raw}");
        assert_eq!(
            DnsServer::parse(stored).unwrap(),
            s,
            "{raw}: stored reparses"
        );
    }
    assert_eq!(DnsServer::parse("9.9.9.9").unwrap().env_value(), "9.9.9.9");
    assert_eq!(
        DnsServer::parse("2620:fe::fe").unwrap().env_value(),
        "2620:00fe:0000:0000:0000:0000:0000:00fe"
    );
    let longest = "2001:ffff:ffff:ffff:ffff:ffff:255.255.255.255";
    assert_eq!(longest.len(), MAX_SERVER_BYTES);
    assert!(DnsServer::parse(longest).is_ok());
}

/// T2 (§8b, G1a): every refused server shape with its reason, including constructs no rule
/// names (defined here).
#[test]
fn refused_server_shapes() {
    let too_long = "2001:ffff:ffff:ffff:ffff:ffff:255.255.255.2551".to_owned();
    assert_eq!(too_long.len(), MAX_SERVER_BYTES + 1);
    let table: Vec<(&str, Reason)> = vec![
        ("", Reason::Empty),
        (too_long.as_str(), Reason::TooLong),
        ("1.1.1.1; id", Reason::BadFormat),
        ("$(id)", Reason::BadFormat),
        ("`id`", Reason::BadFormat),
        ("8.8.8.8\n", Reason::BadFormat),
        (" 8.8.8.8", Reason::BadFormat),
        ("9.9.9.9/32", Reason::BadFormat),
        ("09.9.9.9", Reason::BadFormat),
        ("[2001:db8::1]", Reason::BadFormat),
        ("fe80::1%en0", Reason::BadFormat),
        ("9.9.9.9%lo0", Reason::BadFormat),
        ("\u{ff19}.9.9.9", Reason::BadFormat),
        ("0x09.9.9.9", Reason::BadFormat),
        ("9.9.9", Reason::BadFormat),
        ("9.9.9.9,1", Reason::BadFormat),
        ("corp.example", Reason::BadFormat),
        ("127.0.0.1", Reason::Reserved),
        ("127.255.255.255", Reason::Reserved),
        ("0.0.0.0", Reason::Reserved),
        ("0.255.255.255", Reason::Reserved),
        ("224.0.0.1", Reason::Reserved),
        ("239.255.255.255", Reason::Reserved),
        ("240.0.0.0", Reason::Reserved),
        ("255.255.255.255", Reason::Reserved),
        ("169.254.0.1", Reason::Reserved),
        ("169.254.255.255", Reason::Reserved),
        ("::", Reason::Reserved),
        ("::1", Reason::Reserved),
        ("::ffff:9.9.9.9", Reason::Reserved),
        ("::9.9.9.9", Reason::Reserved),
        ("0:1::1", Reason::Reserved),
        ("fe80::1", Reason::Reserved),
        ("febf::1", Reason::Reserved),
        ("ff00::1", Reason::Reserved),
        ("ff02::1", Reason::Reserved),
    ];
    for (raw, reason) in table {
        assert_eq!(DnsServer::parse(raw), Err(reason), "{raw:?}");
    }
}

/// T3 (D7): accepted domains, stored lower-cased and as punycode; both length ends.
#[test]
fn domains_accepted() {
    let l63 = format!("{}.example", label(63));
    let n253 = name_of(253);
    for (raw, stored) in [
        ("corp.example", "corp.example"),
        ("Corp.EXAMPLE", "corp.example"),
        ("bücher.example", "xn--bcher-kva.example"),
        ("xn--bcher-kva.example", "xn--bcher-kva.example"),
        ("a\u{ff0e}com", "a.com"),
        ("corp", "corp"),
        ("a-b.c", "a-b.c"),
        ("x1.y2", "x1.y2"),
        ("1.example", "1.example"),
        (l63.as_str(), l63.as_str()),
        (n253.as_str(), n253.as_str()),
    ] {
        let d = SearchDomain::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e:?}"));
        assert_eq!(d.as_str(), stored, "{raw}");
        assert_eq!(SearchDomain::parse(stored).unwrap(), d, "{raw}: idempotent");
    }
}

/// T4 (§8b, G1a): every refused domain shape with its reason, including constructs no rule
/// names (defined here).
#[test]
fn refused_domain_shapes() {
    let l64 = format!("{}.example", label(64));
    let n254 = name_of(254);
    let raw1025 = "a".repeat(MAX_DOMAIN_INPUT_BYTES + 1);
    let table: Vec<(&str, Reason)> = vec![
        ("", Reason::Empty),
        ("exa mple.com", Reason::Whitespace),
        ("corp.example ", Reason::Whitespace),
        ("corp.exam\u{3000}ple", Reason::Whitespace),
        ("corp.example\n", Reason::ControlChar),
        ("a\u{0}b", Reason::ControlChar),
        ("-x.com", Reason::BadFormat),
        ("x-.com", Reason::BadFormat),
        ("x..com", Reason::BadFormat),
        (".x.com", Reason::BadFormat),
        ("a.com.", Reason::BadFormat),
        ("*.com", Reason::BadFormat),
        ("a_b.com", Reason::BadFormat),
        ("$(id)", Reason::BadFormat),
        ("`id`", Reason::BadFormat),
        ("1.1.1.1;id", Reason::BadFormat),
        ("8.8.8.8", Reason::BadFormat),
        ("127.0.0.1", Reason::BadFormat),
        ("0.0.0.0", Reason::BadFormat),
        ("224.0.0.1", Reason::BadFormat),
        ("fe80::1", Reason::BadFormat),
        ("corp.example/", Reason::BadFormat),
        ("cörp.ex_ample", Reason::BadFormat),
        ("a.b.c.1", Reason::BadFormat),
        (".", Reason::BadFormat),
        (l64.as_str(), Reason::TooLong),
        (n254.as_str(), Reason::TooLong),
        (raw1025.as_str(), Reason::TooLong),
    ];
    for (raw, reason) in table {
        assert_eq!(SearchDomain::parse(raw), Err(reason), "{raw:?}");
    }
    // `1.1.1.1; id` holds a space: refused for it before any other rule.
    assert_eq!(SearchDomain::parse("1.1.1.1; id"), Err(Reason::Whitespace));
}

fn err(i: &DnsInput) -> (Field, Reason, Option<usize>) {
    let e = Dns::check(i).unwrap_err();
    (e.error.field, e.error.reason, e.index)
}

/// T5 (AC1, D4, D8, §8 4 + 8): the list and mode rules.
#[test]
fn dns_check_rules() {
    assert_eq!(Dns::check(&DnsInput::default()).unwrap(), Dns::default());
    assert_eq!(Dns::default().mode(), DnsMode::Server);
    assert!(Dns::check(&input(Some("server"), &[], &[])).is_ok());
    for bad in ["Custom", "", "manual", "server "] {
        assert_eq!(
            err(&input(Some(bad), &["9.9.9.9"], &[])),
            (Field::DnsMode, Reason::NotInList, None),
            "{bad:?}"
        );
    }
    let four = ["9.9.9.9", "1.1.1.1", "2620:fe::fe", "8.8.8.8"];
    let d = Dns::check(&input(Some("custom"), &four, &[])).unwrap();
    assert_eq!(d.servers().len(), 4);
    assert_eq!(
        err(&input(
            Some("custom"),
            &["9.9.9.9", "1.1.1.1", "2620:fe::fe", "8.8.8.8", "127.0.0.1"],
            &[]
        )),
        (Field::DnsServers, Reason::TooMany, None)
    );
    let eight: Vec<String> = (0..8).map(|i| format!("d{i}.example")).collect();
    let refs: Vec<&str> = eight.iter().map(String::as_str).collect();
    let d = Dns::check(&input(Some("custom"), &["9.9.9.9"], &refs)).unwrap();
    assert_eq!(d.search_domains().len(), 8);
    let mut nine = refs.clone();
    nine.push("d8.example");
    assert_eq!(
        err(&input(Some("custom"), &["9.9.9.9"], &nine)),
        (Field::DnsSearchDomains, Reason::TooMany, None)
    );
    assert_eq!(
        err(&input(Some("custom"), &["2001:db8::1", "2001:DB8::1"], &[])),
        (Field::DnsServers, Reason::Duplicate, Some(1))
    );
    assert_eq!(
        err(&input(
            Some("custom"),
            &["9.9.9.9"],
            &["corp.example", "CORP.example"]
        )),
        (Field::DnsSearchDomains, Reason::Duplicate, Some(1))
    );
    assert_eq!(
        err(&input(Some("custom"), &["9.9.9.9", "fe80::1"], &[])),
        (Field::DnsServers, Reason::Reserved, Some(1))
    );
    assert_eq!(
        err(&input(
            Some("custom"),
            &["9.9.9.9"],
            &["ok.example", "-x.com"]
        )),
        (Field::DnsSearchDomains, Reason::BadFormat, Some(1))
    );
    assert_eq!(
        err(&input(Some("custom"), &[], &[])),
        (Field::DnsServers, Reason::Empty, None)
    );
    assert_eq!(
        err(&input(Some("custom"), &[], &["corp.example"])),
        (Field::DnsServers, Reason::Empty, None)
    );
    assert_eq!(
        err(&input(Some("server"), &["9.9.9.9"], &[])),
        (Field::DnsServers, Reason::NotSupported, None)
    );
    assert_eq!(
        err(&input(None, &[], &["corp.example"])),
        (Field::DnsSearchDomains, Reason::NotSupported, None)
    );
    let d = Dns::check(&input(
        Some("custom"),
        &["2620:FE::FE", "9.9.9.9"],
        &["Corp.Example"],
    ))
    .unwrap();
    assert_eq!(d.mode(), DnsMode::Custom);
    assert_eq!(
        d.to_input(),
        input(
            Some("custom"),
            &["2620:fe::fe", "9.9.9.9"],
            &["corp.example"]
        )
    );
    assert_eq!(Dns::parse(&d.to_input()).unwrap(), d);
    assert_eq!(
        Dns::parse(&input(Some("custom"), &[], &[])),
        Err(FieldError::new(Field::DnsServers, Reason::Empty))
    );
    assert_eq!(DnsMode::ALL, [DnsMode::Server, DnsMode::Custom]);
    for m in DnsMode::ALL {
        assert_eq!(DnsMode::try_from(m.as_str()), Ok(m));
    }
}

/// T6 (no personal data in logs): `Debug` prints modes and counts, never a server or a domain.
#[test]
fn debug_holds_no_value() {
    let i = input(
        Some("custom"),
        &["9.9.9.9", "2620:fe::fe"],
        &["corp.example"],
    );
    let d = Dns::parse(&i).unwrap();
    let texts = [
        format!("{i:?}"),
        format!("{d:?}"),
        format!("{:?}", d.servers()),
        format!("{:?}", d.search_domains()),
    ];
    for t in texts {
        for v in ["9.9.9.9", "2620", "corp"] {
            assert!(!t.contains(v), "{t}");
        }
    }
    assert_eq!(format!("{:?}", d.servers()[0]), "DnsServer(v4)");
    assert_eq!(format!("{:?}", d.servers()[1]), "DnsServer(v6)");
}

/// T12 (D13): the four field names.
#[test]
fn field_names() {
    for (f, key, shown) in [
        (Field::Dns, "dns", "dns"),
        (Field::DnsMode, "mode", "dns.mode"),
        (Field::DnsServers, "servers", "dns.servers"),
        (
            Field::DnsSearchDomains,
            "search_domains",
            "dns.search_domains",
        ),
    ] {
        assert_eq!(f.key(), key);
        assert_eq!(f.to_string(), shown);
    }
}
