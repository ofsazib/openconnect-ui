//! Tests of the routing rule (task 025: T1–T3, T36).

use super::*;

fn input(mode: Option<&str>, include: &[&str], extra: &[&str]) -> RoutingInput {
    RoutingInput {
        mode: mode.map(Into::into),
        include: include.iter().map(|s| (*s).to_owned()).collect(),
        extra: extra.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// `n` distinct canonical IPv4 /24 networks.
fn nets(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("10.{}.{}.0/24", i / 256, i % 256))
        .collect()
}

/// T1: canonical networks pass and print as typed; both prefix ends per family pass.
#[test]
fn canonical_cidrs_accepted() {
    for ok in [
        "10.0.0.0/8",
        "10.1.0.0/16",
        "192.168.1.0/24",
        "8.8.8.8/32",
        "223.0.0.0/8",
        "240.0.0.0/8",
        "100.64.0.0/10",
        "2001:db8::/32",
        "2001:db8::1/128",
        "fd00::/16",
        "fec0::/16",
        "2fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128",
    ] {
        let c = Cidr::parse(ok).unwrap_or_else(|e| panic!("{ok}: {e:?}"));
        assert_eq!(c.to_string(), ok);
        assert_eq!(c.is_v6(), ok.contains(':'), "{ok}");
    }
    assert_eq!(
        "2fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128".len(),
        MAX_CIDR_BYTES
    );
}

/// T2 (§8b Guard 1, Agent type): every refused shape with its reason, including constructs no
/// rule names (defined here).
#[test]
fn refused_cidr_shapes() {
    let long = format!("{}/8", "1".repeat(42));
    let table: Vec<(&str, Reason)> = vec![
        ("10.0.0.0/8; rm -rf /", Reason::BadFormat),
        ("$(id)", Reason::BadFormat),
        ("`id`", Reason::BadFormat),
        ("10.0.0.0/\n8", Reason::BadFormat),
        ("10.0.0.0/8\n", Reason::BadFormat),
        ("10.0.0.1/8", Reason::HostBits),
        ("192.168.1.1/24", Reason::HostBits),
        ("2001:db8::1/32", Reason::HostBits),
        ("0.0.0.0/0", Reason::OutOfRange),
        ("::/0", Reason::OutOfRange),
        ("10.0.0.0/7", Reason::OutOfRange),
        ("10.0.0.0/33", Reason::OutOfRange),
        ("224.0.0.0/4", Reason::OutOfRange),
        ("fe80::/10", Reason::OutOfRange),
        ("2000::/15", Reason::OutOfRange),
        ("2001:db8::/129", Reason::OutOfRange),
        ("10.0.0.0/999", Reason::OutOfRange),
        ("127.0.0.0/8", Reason::Reserved),
        ("169.254.0.0/16", Reason::Reserved),
        ("169.0.0.0/8", Reason::Reserved),
        ("169.254.1.0/24", Reason::Reserved),
        ("0.0.0.0/8", Reason::Reserved),
        ("224.0.0.0/8", Reason::Reserved),
        ("239.0.0.0/8", Reason::Reserved),
        ("::/16", Reason::Reserved),
        ("::1/128", Reason::Reserved),
        ("::/128", Reason::Reserved),
        ("fe80::/16", Reason::Reserved),
        ("febf::/16", Reason::Reserved),
        ("ff00::/16", Reason::Reserved),
        ("ff02::/16", Reason::Reserved),
        ("::ffff:0.0.0.0/96", Reason::Reserved),
        ("::ffff:0:0/96", Reason::NotCanonical),
        ("2001:DB8::/32", Reason::NotCanonical),
        ("2001:0db8::/32", Reason::NotCanonical),
        ("2001:db8:0:0:0:0:0:0/32", Reason::NotCanonical),
        ("010.0.0.0/8", Reason::BadFormat),
        ("10.0.0.0/08", Reason::BadFormat),
        ("10.0.0.0", Reason::BadFormat),
        ("/8", Reason::BadFormat),
        ("10.0.0.0/", Reason::BadFormat),
        ("10.0.0.0/8/8", Reason::BadFormat),
        ("10.0.0.0/+8", Reason::BadFormat),
        ("10.0.0.0 /8", Reason::BadFormat),
        ("１０.0.0.0/8", Reason::BadFormat),
        ("10.0.0.0%en0/8", Reason::BadFormat),
        ("fe80::%en0/64", Reason::BadFormat),
        ("0x0a.0.0.0/8", Reason::BadFormat),
        ("10.0.0.0/8,1", Reason::BadFormat),
        ("10.0.0/8", Reason::BadFormat),
        ("", Reason::Empty),
        (long.as_str(), Reason::TooLong),
    ];
    for (text, want) in table {
        assert_eq!(Cidr::parse(text), Err(want), "{text:?}");
    }
}

/// T3 (AC1, §8): mode and list rules.
#[test]
fn routing_parse_rules() {
    let field_err = |field, reason| Err(FieldError::new(field, reason));
    assert_eq!(
        Routing::parse(&RoutingInput::default()),
        Ok(Routing::default())
    );
    let r = Routing::parse(&input(Some("server"), &[], &["10.0.0.0/8", "fd00::/16"])).unwrap();
    assert_eq!(r.mode(), RoutingMode::Server);
    assert_eq!(r.extra().len(), 2);
    let r = Routing::parse(&input(Some("only"), &["10.0.0.0/8", "10.1.0.0/16"], &[])).unwrap();
    assert_eq!(r.mode(), RoutingMode::Only);
    assert_eq!(r.include().len(), 2);
    for bad in ["Only", "", "all", "SERVER", " server"] {
        assert_eq!(
            Routing::parse(&input(Some(bad), &[], &[])),
            field_err(Field::RoutingMode, Reason::NotInList),
            "{bad:?}"
        );
    }
    assert_eq!(
        Routing::parse(&input(Some("only"), &[], &["10.0.0.0/8"])),
        field_err(Field::RoutingInclude, Reason::Empty)
    );
    assert_eq!(
        Routing::parse(&input(Some("server"), &["10.0.0.0/8"], &[])),
        field_err(Field::RoutingInclude, Reason::NotSupported)
    );
    assert_eq!(
        Routing::parse(&input(None, &["10.0.0.0/8"], &[])),
        field_err(Field::RoutingInclude, Reason::NotSupported)
    );
    for (field, mode) in [
        (Field::RoutingInclude, "only"),
        (Field::RoutingExtra, "server"),
    ] {
        let make = |n| {
            let list = nets(n);
            let refs: Vec<&str> = list.iter().map(String::as_str).collect();
            if field == Field::RoutingInclude {
                input(Some(mode), &refs, &[])
            } else {
                input(Some(mode), &[], &refs)
            }
        };
        assert!(Routing::parse(&make(64)).is_ok(), "{field} 64");
        assert_eq!(
            Routing::check(&make(65)),
            Err(RoutingError {
                error: FieldError::new(field, Reason::TooMany),
                index: None
            }),
            "{field} 65"
        );
    }
    let dup = |inc: &[&str], ext: &[&str], field, index| {
        assert_eq!(
            Routing::check(&input(Some("only"), inc, ext)),
            Err(RoutingError {
                error: FieldError::new(field, Reason::Duplicate),
                index: Some(index)
            }),
            "{inc:?} {ext:?}"
        );
    };
    dup(&["10.0.0.0/8", "10.0.0.0/8"], &[], Field::RoutingInclude, 1);
    dup(
        &["10.0.0.0/8"],
        &["fd00::/16", "fd00::/16"],
        Field::RoutingExtra,
        1,
    );
    dup(&["10.0.0.0/8"], &["10.0.0.0/8"], Field::RoutingExtra, 0);
    assert_eq!(
        Routing::check(&input(Some("only"), &["10.0.0.0/8", "10.0.0.1/8"], &[])),
        Err(RoutingError {
            error: FieldError::new(Field::RoutingInclude, Reason::HostBits),
            index: Some(1)
        })
    );
    let r = input(Some("only"), &["10.0.0.0/8"], &["2001:db8::/32"]);
    assert_eq!(Routing::parse(&r).unwrap().to_input(), r);
}

/// T36: `Debug` holds no network text.
#[test]
fn debug_holds_no_network() {
    let raw = input(Some("only"), &["10.99.0.0/16"], &["2001:db8::/32"]);
    let r = Routing::parse(&raw).unwrap();
    for text in [
        format!("{raw:?}"),
        format!("{r:?}"),
        format!("{:?}", r.include()),
        format!("{:?}", r.extra()),
    ] {
        assert!(!text.contains("10.99"), "{text}");
        assert!(!text.contains("db8"), "{text}");
    }
}

/// D6: the env value is the canonical text for IPv4 and the expanded form for IPv6.
#[test]
fn env_values() {
    assert_eq!(Cidr::parse("10.0.0.0/8").unwrap().env_value(), "10.0.0.0/8");
    assert_eq!(
        Cidr::parse("2001:db8::/32").unwrap().env_value(),
        "2001:0db8:0000:0000:0000:0000:0000:0000/32"
    );
    assert_eq!(
        Cidr::parse("2001:db8::1/128").unwrap().env_value(),
        "2001:0db8:0000:0000:0000:0000:0000:0001/128"
    );
}

/// The reserved table and its text list agree.
#[test]
fn reserved_list_matches_table() {
    for r in RESERVED {
        let (a, l) = r.split_once('/').unwrap();
        let l: u8 = l.parse().unwrap();
        if a.contains(':') {
            let bits = Ipv6Addr::from_str(a).unwrap().to_bits();
            assert!(RESERVED_V6.contains(&(bits, l)), "{r}");
        } else {
            let bits = Ipv4Addr::from_str(a).unwrap().to_bits();
            assert!(RESERVED_V4.contains(&(bits, l)), "{r}");
        }
    }
    assert_eq!(RESERVED.len(), RESERVED_V4.len() + RESERVED_V6.len());
}
