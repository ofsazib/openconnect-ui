//! Task 033 T01–T14: the `AnyConnect` profile reader.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fmt::Write as _;

use ocui_core::import::xml::parse_anyconnect;
use ocui_core::import::{
    ImportError, ImportReport, Item, MAX_NOT_IMPORTED, Shown, Why, check_candidate,
};
use ocui_core::profile::{Field, FieldError, ProfileInput, Reason};
use proptest::prelude::*;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/import/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn candidate(name: &str, server: &str) -> ProfileInput {
    ProfileInput {
        name: name.into(),
        server_url: server.into(),
        protocol: Some("anyconnect".into()),
        ..ProfileInput::default()
    }
}

fn inputs(r: &ImportReport) -> Vec<ProfileInput> {
    r.candidates().iter().map(|c| c.input().clone()).collect()
}

fn rows(r: &ImportReport) -> Vec<(Item, Why)> {
    r.not_imported()
        .iter()
        .map(|n| (n.item.clone(), n.why))
        .collect()
}

fn element(name: &str) -> Item {
    Item::Element(Shown::new(name))
}

fn entry_element(entry: &str, element: &str) -> Item {
    Item::EntryElement {
        entry: Shown::new(entry),
        element: Shown::new(element),
    }
}

fn entry(name: &str) -> Item {
    Item::Entry(Shown::new(name))
}

/// A profile with these `HostEntry` bodies.
fn profile(entries: &[&str]) -> String {
    let mut s = String::from("<AnyConnectProfile><ServerList>");
    for e in entries {
        write!(s, "<HostEntry>{e}</HostEntry>").unwrap();
    }
    s.push_str("</ServerList></AnyConnectProfile>");
    s
}

fn host(name: &str, address: &str) -> String {
    format!("<HostName>{name}</HostName><HostAddress>{address}</HostAddress>")
}

/// T01 (AC1): three host entries → three candidates; unmapped elements listed.
#[test]
fn anyconnect_fixture_yields_three_candidates() {
    let r = parse_anyconnect(&fixture("three_hosts.xml")).unwrap();
    assert_eq!(
        inputs(&r),
        [
            candidate("Head Office", "https://vpn1.example.com/Staff"),
            candidate("Branch", "vpn2.example.com:8443"),
            candidate("vpn3.example.com", "vpn3.example.com"),
        ]
    );
    assert!(r.candidates().iter().all(|c| !c.has_username()));
    // T35 (task 025): an imported candidate has the default routing (`server`, no lists).
    assert!(
        inputs(&r)
            .iter()
            .all(|i| i.routing == ocui_core::profile::RoutingInput::default())
    );
    assert_eq!(
        rows(&r),
        [
            (element("ClientInitialization"), Why::UnsupportedElement),
            (
                entry_element("Branch", "PrimaryProtocol"),
                Why::UnsupportedElement
            ),
        ]
    );
}

/// T02: namespace prefixes are ignored.
#[test]
fn prefixed_names_parse_like_plain() {
    assert_eq!(
        parse_anyconnect(&fixture("three_hosts_prefixed.xml")).unwrap(),
        parse_anyconnect(&fixture("three_hosts.xml")).unwrap()
    );
}

/// T03 (§8): a path or port in `HostAddress` is kept; `UserGroup` then is listed.
#[test]
fn host_address_path_and_port_kept() {
    let r =
        parse_anyconnect(profile(&[&host("A", "vpn.example.com:8443/grp")]).as_bytes()).unwrap();
    assert_eq!(inputs(&r), [candidate("A", "vpn.example.com:8443/grp")]);
    let with_group = format!(
        "{}<UserGroup>Staff</UserGroup>",
        host("A", "vpn.example.com:8443/grp")
    );
    let r = parse_anyconnect(profile(&[&with_group]).as_bytes()).unwrap();
    assert_eq!(inputs(&r), [candidate("A", "vpn.example.com:8443/grp")]);
    assert_eq!(
        rows(&r),
        [(entry_element("A", "UserGroup"), Why::ServerHasPath)]
    );
    let port_only = format!(
        "{}<UserGroup>/Staff</UserGroup>",
        host("A", "vpn.example.com:8443")
    );
    let r = parse_anyconnect(profile(&[&port_only]).as_bytes()).unwrap();
    assert_eq!(
        inputs(&r),
        [candidate("A", "https://vpn.example.com:8443/Staff")]
    );
    let empty_group = format!("{}<UserGroup/>", host("A", "vpn.example.com"));
    let r = parse_anyconnect(profile(&[&empty_group]).as_bytes()).unwrap();
    assert_eq!(inputs(&r), [candidate("A", "vpn.example.com")]);
    assert_eq!(
        rows(&r),
        [(entry_element("A", "UserGroup"), Why::MissingValue)]
    );
}

/// T04 (§8): entries with only `HostName` are validated by 001.
#[test]
fn host_name_only_entries_validated() {
    let r = parse_anyconnect(
        profile(&[
            "<HostName>vpn2.example.com</HostName>",
            "<HostName>Corp VPN</HostName>",
        ])
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(
        inputs(&r),
        [candidate("vpn2.example.com", "vpn2.example.com")]
    );
    assert_eq!(
        rows(&r),
        [(
            entry("Corp VPN"),
            Why::Invalid(FieldError::new(Field::ServerUrl, Reason::Whitespace))
        )]
    );
}

/// T05 (AC4): a refused field is listed with the field.
#[test]
fn xml_field_refusals_listed_per_field() {
    let long = "n".repeat(65);
    let cases: Vec<(String, &str, Field, Reason)> = vec![
        (host("A", "http://x"), "A", Field::ServerUrl, Reason::Scheme),
        (
            host(&long, "vpn.example.com"),
            &long,
            Field::Name,
            Reason::TooLong,
        ),
        (
            format!(
                "{}<UserGroup>Two Words</UserGroup>",
                host("B", "vpn.example.com")
            ),
            "B",
            Field::ServerUrl,
            Reason::Whitespace,
        ),
        (
            format!("{}<UserGroup>a?b</UserGroup>", host("C", "vpn.example.com")),
            "C",
            Field::ServerUrl,
            Reason::Query,
        ),
        (host("D", "-x"), "D", Field::ServerUrl, Reason::LeadingDash),
    ];
    for (body, label, field, reason) in cases {
        let r = parse_anyconnect(profile(&[&body]).as_bytes()).unwrap();
        assert_eq!(r.candidates(), [], "{label}");
        assert_eq!(
            rows(&r),
            [(entry(label), Why::Invalid(FieldError::new(field, reason)))],
            "{label}"
        );
    }
    assert_eq!(
        FieldError::new(Field::ServerUrl, Reason::Scheme).to_string(),
        "field `server_url`: scheme is not https"
    );
}

/// `profile` padded with a comment to exactly `len` bytes.
fn padded(len: usize) -> Vec<u8> {
    let body = profile(&[&host("A", "vpn.example.com")]);
    let pad = len - body.len() - "<!---->".len();
    format!("{body}<!--{}-->", "x".repeat(pad)).into_bytes()
}

/// T06 (AC6, §8b): the 1 MiB boundary.
#[test]
fn xml_size_boundary() {
    let ok = padded(1_048_576);
    assert_eq!(ok.len(), 1_048_576);
    assert_eq!(parse_anyconnect(&ok).unwrap().candidates().len(), 1);
    assert_eq!(
        parse_anyconnect(&padded(1_048_577)),
        Err(ImportError::TooLarge)
    );
    assert_eq!(
        parse_anyconnect(&padded(2 * 1_048_576)),
        Err(ImportError::TooLarge)
    );
}

/// T07 (AC6, §8b): at most 100 host entries.
#[test]
fn host_entry_cap() {
    let bodies: Vec<String> = (0..101)
        .map(|i| host(&format!("h{i}"), &format!("h{i}.example.com")))
        .collect();
    let refs: Vec<&str> = bodies.iter().map(String::as_str).collect();
    let r = parse_anyconnect(profile(&refs[..100]).as_bytes()).unwrap();
    assert_eq!(r.candidates().len(), 100);
    assert_eq!(
        parse_anyconnect(profile(&refs).as_bytes()),
        Err(ImportError::TooManyEntries)
    );
}

/// A profile whose deepest element is at `depth` (the root is 1).
fn nested(depth: usize) -> String {
    let inner = depth - 1;
    format!(
        "<AnyConnectProfile>{}{}</AnyConnectProfile>",
        "<N>".repeat(inner),
        "</N>".repeat(inner)
    )
}

/// T08 (§8b): nesting depth.
#[test]
fn depth_cap() {
    assert!(parse_anyconnect(nested(32).as_bytes()).is_ok());
    assert_eq!(
        parse_anyconnect(nested(33).as_bytes()),
        Err(ImportError::TooDeep)
    );
    assert_eq!(
        parse_anyconnect(nested(10_000).as_bytes()),
        Err(ImportError::TooDeep)
    );
}

/// T09 (AC6, §8b): DTDs, entities and external references refuse the whole file.
#[test]
fn dtd_entity_and_external_refused() {
    for f in ["billion_laughs.xml", "xxe_file.xml", "dtd_url.xml"] {
        assert_eq!(parse_anyconnect(&fixture(f)), Err(ImportError::Dtd), "{f}");
    }
    let param =
        "<!DOCTYPE p [<!ENTITY % x SYSTEM \"http://127.0.0.1:9/\"> %x;]><AnyConnectProfile/>";
    assert_eq!(parse_anyconnect(param.as_bytes()), Err(ImportError::Dtd));
    for bad in [
        profile(&[&host("&xxe;", "vpn.example.com")]),
        profile(&[&host("a&#0;", "vpn.example.com")]),
        "<AnyConnectProfile>&foo;</AnyConnectProfile>".to_owned(),
    ] {
        assert_eq!(
            parse_anyconnect(bad.as_bytes()),
            Err(ImportError::Entity),
            "{bad}"
        );
    }
    let pi = format!(
        "<?xml version=\"1.0\"?><?xml-stylesheet href=\"http://127.0.0.1:9/x\"?>{}",
        profile(&[])
    );
    assert_eq!(
        parse_anyconnect(pi.as_bytes()),
        Err(ImportError::ExternalReference)
    );
    let r = parse_anyconnect(profile(&[&host("A&amp;B &#x41;&lt;", "vpn.example.com")]).as_bytes())
        .unwrap();
    assert_eq!(inputs(&r)[0].name, "A&B A<");
    let cdata = profile(&[&host("<![CDATA[C]]>", "vpn.example.com")]);
    assert_eq!(
        inputs(&parse_anyconnect(cdata.as_bytes()).unwrap())[0].name,
        "C"
    );
}

/// T10 (§8b, G1 default): foreign and broken files; an unknown element is listed, not read.
#[test]
fn malformed_and_foreign_xml_refused() {
    assert_eq!(
        parse_anyconnect(b"<Foo><ServerList/></Foo>"),
        Err(ImportError::NotAnyConnectProfile)
    );
    for bad in [
        &b"<AnyConnectProfile><ServerList></AnyConnectProfile>"[..],
        b"<AnyConnectProfile>",
        b"",
        b"<AnyConnectProfile/><AnyConnectProfile/>",
        b"text<AnyConnectProfile/>",
    ] {
        assert_eq!(
            parse_anyconnect(bad),
            Err(ImportError::Malformed),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    let utf16: Vec<u8> = "<AnyConnectProfile/>"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(
        parse_anyconnect(&[&[0xFF, 0xFE][..], &utf16].concat()),
        Err(ImportError::NotUtf8)
    );
    let bom = [
        &b"\xEF\xBB\xBF"[..],
        profile(&[&host("A", "a.example.com")]).as_bytes(),
    ]
    .concat();
    assert_eq!(parse_anyconnect(&bom).unwrap().candidates().len(), 1);
    // An element defined only here: listed by name; its HostEntry child is not imported.
    let probe = format!(
        "<AnyConnectProfile><T33Probe><HostEntry>{}</HostEntry></T33Probe></AnyConnectProfile>",
        host("P", "p.example.com")
    );
    let r = parse_anyconnect(probe.as_bytes()).unwrap();
    assert_eq!(r.candidates(), []);
    assert_eq!(rows(&r), [(element("T33Probe"), Why::UnsupportedElement)]);
}

/// T11: an entry with a repeated or nested mapped element is not imported.
#[test]
fn entry_shape_refusals() {
    let repeated = format!(
        "{}<HostAddress>b.example.com</HostAddress>",
        host("A", "a.example.com")
    );
    let r = parse_anyconnect(profile(&[&repeated]).as_bytes()).unwrap();
    assert_eq!(r.candidates(), []);
    assert_eq!(
        rows(&r),
        [(entry_element("A", "HostAddress"), Why::RepeatedElement)]
    );
    let nested = "<HostName>a<b/>c</HostName><HostAddress>a.example.com</HostAddress>";
    let r = parse_anyconnect(profile(&[nested]).as_bytes()).unwrap();
    assert_eq!(r.candidates(), []);
    assert_eq!(
        rows(&r),
        [(entry_element("ac", "HostName"), Why::NestedElement)]
    );
}

/// T12 (D13): the `Not imported` list is capped.
#[test]
fn not_imported_list_capped() {
    let mut s = String::from("<AnyConnectProfile>");
    for i in 0..250 {
        write!(s, "<E{i}/>").unwrap();
    }
    s.push_str("</AnyConnectProfile>");
    let r = parse_anyconnect(s.as_bytes()).unwrap();
    assert_eq!(r.not_imported().len(), MAX_NOT_IMPORTED + 1);
    assert_eq!(r.not_imported()[MAX_NOT_IMPORTED].item, Item::More(50));
}

/// Distinct empty elements `<{prefix}0/>`, `<{prefix}1/>`, … (`n` of them).
fn distinct_elements(prefix: char, n: usize) -> String {
    let mut s = String::new();
    for i in 0..n {
        write!(s, "<{prefix}{i}/>").unwrap();
    }
    s
}

/// Rows of T15: more than 100 000 distinct unmapped elements fit in the 1 MiB cap.
const T15_ELEMENTS: usize = 110_000;
/// T15's bound: a linear parse of 1 MiB takes about a second in a debug build; the quadratic
/// row de-duplication of round 1 took 60 s and more at this size (review 033 r1 F1).
const T15_BOUND: std::time::Duration = std::time::Duration::from_secs(10);

/// T15 (round 2, r1 F1 / sec F2): distinct unmapped elements under `ServerList`, under one
/// `HostEntry` and under the root cost a bounded time; the rows stay capped with an exact count.
#[test]
fn many_distinct_unmapped_elements_parse_in_bounded_time() {
    let body = distinct_elements('e', T15_ELEMENTS);
    let shapes = [
        (
            "ServerList",
            format!("<AnyConnectProfile><ServerList>{body}</ServerList></AnyConnectProfile>"),
            0,
        ),
        (
            "HostEntry",
            format!(
                "<AnyConnectProfile><ServerList><HostEntry><HostName>a</HostName>\
                 <HostAddress>vpn.example.com</HostAddress>{body}</HostEntry></ServerList>\
                 </AnyConnectProfile>"
            ),
            1,
        ),
        (
            "root",
            format!("<AnyConnectProfile>{body}</AnyConnectProfile>"),
            0,
        ),
    ];
    for (shape, xml, candidates) in shapes {
        assert!(xml.len() <= ocui_core::import::MAX_XML_BYTES, "{shape}");
        let t = std::time::Instant::now();
        let r = parse_anyconnect(xml.as_bytes()).unwrap();
        let took = t.elapsed();
        assert!(took < T15_BOUND, "{shape}: {took:?}");
        assert_eq!(r.candidates().len(), candidates, "{shape}");
        assert_eq!(r.not_imported().len(), MAX_NOT_IMPORTED + 1, "{shape}");
        assert_eq!(
            r.not_imported()[MAX_NOT_IMPORTED].item,
            Item::More(T15_ELEMENTS - MAX_NOT_IMPORTED),
            "{shape}"
        );
    }
    // The same name repeated is one row wherever it is.
    let repeated = "<e/>".repeat(80_000);
    let xml = format!(
        "<AnyConnectProfile><ServerList>{repeated}<HostEntry><HostName>a</HostName>\
         <HostAddress>vpn.example.com</HostAddress>{repeated}</HostEntry></ServerList>\
         {repeated}</AnyConnectProfile>"
    );
    assert!(xml.len() <= ocui_core::import::MAX_XML_BYTES);
    let r = parse_anyconnect(xml.as_bytes()).unwrap();
    assert_eq!(r.not_imported().len(), 2, "{:?}", r.not_imported());
}

/// T13 (D17): an exact duplicate entry is listed.
#[test]
fn exact_duplicate_entries_skipped() {
    let h = host("A", "a.example.com");
    let r = parse_anyconnect(profile(&[&h, &h]).as_bytes()).unwrap();
    assert_eq!(r.candidates().len(), 1);
    assert_eq!(rows(&r), [(entry("A"), Why::Duplicate)]);
}

proptest! {
    /// T14: the reader never panics, and each candidate passes 001's field checks.
    #[test]
    fn xml_parser_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..4096)) {
        if let Ok(r) = parse_anyconnect(&bytes) {
            for c in r.candidates() {
                prop_assert!(check_candidate(c.input()).is_ok());
            }
        }
    }

    /// T14: mutated fixtures (one byte replaced) never panic.
    #[test]
    fn xml_parser_survives_mutations(at in 0usize..1000, b in any::<u8>()) {
        let mut bytes = fixture("three_hosts.xml");
        let i = at % bytes.len();
        bytes[i] = b;
        if let Ok(r) = parse_anyconnect(&bytes) {
            for c in r.candidates() {
                prop_assert!(check_candidate(c.input()).is_ok());
            }
        }
    }
}
