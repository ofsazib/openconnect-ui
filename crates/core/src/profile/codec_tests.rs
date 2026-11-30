//! Tests of the `profiles.toml` codec (T20–T33 of the task 001 plan).

use proptest::prelude::*;

use super::*;
use crate::profile::test_shapes::refused_field_shapes;
use crate::profile::{Field, Reason, RoutingInput};

const ID1: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";
const ID2: &str = "6a7b8c9d-0e1f-4a2b-9c3d-4e5f6a7b8c9d";
const MARKERS: [&str; 4] = ["markerhost", "markeruser", "markergroup", "markername"];

/// One `[[profile]]` table with id `id`, name `name`, and `extra` lines appended.
fn table(id: &str, name: &str, extra: &str) -> String {
    format!(
        "[[profile]]\nid = \"{id}\"\nname = \"{name}\"\nserver_url = \"https://markerhost.example\"\nusername = \"markeruser\"\n{extra}"
    )
}

fn doc(tables: &[String]) -> String {
    format!("schema_version = 1\n\n{}", tables.join("\n"))
}

fn err(text: &str) -> LoadError {
    match decode(text.as_bytes()) {
        Ok(p) => panic!("accepted ({} Profiles):\n{text}", p.len()),
        Err(e) => e,
    }
}

fn assert_no_values(e: &LoadError) {
    for text in [e.to_string(), format!("{e:?}")] {
        let low = text.to_lowercase();
        for m in MARKERS {
            assert!(!low.contains(m), "{m} in {text}");
        }
    }
}

#[test]
fn empty_and_schema_only_files() {
    for text in [
        "",
        "\n  \n",
        "# c\n",
        "schema_version = 1",
        "schema_version = 1\nprofile = []",
    ] {
        assert_eq!(decode(text.as_bytes()), Ok(Vec::new()), "{text:?}");
    }
    let no_schema = table(ID1, "Work", "");
    assert_eq!(err(&no_schema), LoadError::MissingSchemaVersion);
}

#[test]
fn schema_version_other_than_1_to_5_is_refused() {
    // T2 (task 020), T6 (task 025), T8 (task 026), T15 (task 032): 1–5 are read; 0, 6 and every
    // other version are refused.
    for n in 1..=5 {
        assert_eq!(
            decode(format!("schema_version = {n}\n").as_bytes()),
            Ok(Vec::new())
        );
    }
    for v in [
        "6",
        "0",
        "999",
        "-1",
        "99999999999999999999",
        "9223372036854775807",
    ] {
        let e = err(&format!("schema_version = {v}\n"));
        assert!(
            matches!(
                e,
                LoadError::UnsupportedSchemaVersion { line: 1 }
                    | LoadError::Syntax { line: Some(1) }
            ),
            "{v}: {e:?}"
        );
        assert!(!e.to_string().contains("9999"), "{e}");
    }
    for v in ["\"1\"", "1.0", "true"] {
        assert_eq!(
            err(&format!("schema_version = {v}\n")),
            LoadError::WrongType {
                line: 1,
                field: Field::SchemaVersion
            },
            "{v}"
        );
    }
    for v in ["0x1", "0o1", "0b1", "+1"] {
        assert_eq!(
            decode(format!("schema_version = {v}\n").as_bytes()),
            Ok(Vec::new()),
            "{v}"
        );
    }
    // A newer version is refused even when it carries keys this build does not know.
    assert_eq!(
        err("schema_version = 6\nnew_key = 1\n"),
        LoadError::UnsupportedSchemaVersion { line: 1 }
    );
}

#[test]
fn unknown_keys_are_refused() {
    assert_eq!(
        err("schema_version = 1\npassword = \"x\"\n"),
        LoadError::UnknownKey {
            line: 2,
            key: Some("password".into())
        }
    );
    // table() puts the extra line on line 8 of the doc (2 header lines + 5 table lines).
    for (extra, key) in [
        ("password = \"markeruser\"", Some("password")),
        ("extra_args = [\"--script=/tmp/x\"]", Some("extra_args")),
        ("zz_test_key = 1", Some("zz_test_key")),
        ("\"me@example.com\" = 1", None),
        ("\"a\\u0000b\" = 1", None),
        (&format!("{} = 1", "k".repeat(33)), None),
    ] {
        let text = doc(&[table(ID1, "Work", extra)]);
        let e = err(&text);
        assert_eq!(
            e,
            LoadError::UnknownKey {
                line: 8,
                key: key.map(str::to_owned)
            },
            "{extra}"
        );
        assert_no_values(&e);
    }
    let sub = doc(&[table(
        ID1,
        "Work",
        "[profile.options]\nreconnect_timeout_secs = 30\n",
    )]);
    assert!(matches!(err(&sub), LoadError::UnknownKey { key: Some(ref k), .. } if k == "options"));
    let dotted = "schema_version = 1\nprofile.x = 1\n";
    assert_eq!(
        err(dotted),
        LoadError::WrongType {
            line: 2,
            field: Field::Profile
        }
    );
}

#[test]
fn wrong_types_are_refused() {
    for (extra, field) in [
        ("protocol = 1", Field::Protocol),
        (
            "reconnect_timeout_secs = \"10\"",
            Field::ReconnectTimeoutSecs,
        ),
        ("reconnect_timeout_secs = 1.5", Field::ReconnectTimeoutSecs),
        ("server_fingerprint = true", Field::ServerFingerprint),
        ("auth_group = [\"a\"]", Field::AuthGroup),
    ] {
        let text = doc(&[table(ID1, "Work", extra)]);
        assert_eq!(
            err(&text),
            LoadError::WrongType { line: 8, field },
            "{extra}"
        );
    }
    let name_int = "schema_version = 1\n[[profile]]\nid = \"x\"\nname = 1\n";
    assert!(matches!(
        err(name_int),
        LoadError::WrongType {
            line: 4,
            field: Field::Name
        }
    ));
    assert_eq!(
        err("schema_version = 1\nprofile = \"x\"\n"),
        LoadError::WrongType {
            line: 2,
            field: Field::Profile
        }
    );
    assert!(matches!(
        err("schema_version = 1\n[profile]\nid = \"x\"\n"),
        LoadError::WrongType {
            field: Field::Profile,
            ..
        }
    ));
    assert!(matches!(
        err("schema_version = 1\nprofile = [1]\n"),
        LoadError::WrongType {
            line: 2,
            field: Field::Profile
        }
    ));
    // Integer forms of reconnect_timeout_secs.
    for v in ["0o12", "0b1010", "1_0", "+10", "0xa"] {
        let ps =
            decode(doc(&[table(ID1, "Work", &format!("reconnect_timeout_secs = {v}"))]).as_bytes())
                .unwrap_or_else(|e| panic!("{v}: {e}"));
        assert_eq!(
            ps[0]
                .fields()
                .options()
                .reconnect_timeout_secs
                .map(crate::profile::ReconnectTimeout::secs),
            Some(10),
            "{v}"
        );
    }
    for v in ["0x1", "99999999999999999999", "-99999999999999999999"] {
        let e = err(&doc(&[table(
            ID1,
            "Work",
            &format!("reconnect_timeout_secs = {v}"),
        )]));
        assert!(
            matches!(
                e,
                LoadError::Invalid {
                    line: 8,
                    field: Field::ReconnectTimeoutSecs,
                    reason: Reason::OutOfRange,
                    ..
                } | LoadError::Syntax { line: Some(8) }
            ),
            "{v}: {e:?}"
        );
        assert!(!format!("{e} {e:?}").contains("9999"), "{e}");
    }
}

#[test]
fn syntax_errors_name_the_line() {
    let dup = format!("{}name = \"Other\"\n", doc(&[table(ID1, "Work", "")]));
    assert_eq!(err(&dup), LoadError::Syntax { line: Some(8) });
    assert!(matches!(
        err("schema_version = 1\nx = \"unterminated\n"),
        LoadError::Syntax { line: Some(2) }
    ));
    let arrays = format!(
        "schema_version = 1\nx = {}{}\n",
        "[".repeat(100),
        "]".repeat(100)
    );
    assert!(matches!(err(&arrays), LoadError::Syntax { .. }));
    let tables = format!(
        "schema_version = 1\nx = {}{}\n",
        "{a = ".repeat(100),
        "}".repeat(100)
    );
    assert!(matches!(err(&tables), LoadError::Syntax { .. }));
    let deep = format!("schema_version = 1\nx = {}\n", "[".repeat(500_000));
    assert!(matches!(err(&deep), LoadError::Syntax { .. }));
    let mut bad = b"schema_version = 1\n\nname = \"".to_vec();
    bad.extend_from_slice(b"\xff\"\n");
    assert_eq!(decode(&bad), Err(LoadError::NotUtf8 { line: 3 }));
}

#[test]
fn missing_required_field_names_it() {
    let full = table(ID1, "Work", "");
    for (key, field) in [
        ("id", Field::Id),
        ("name", Field::Name),
        ("server_url", Field::ServerUrl),
        ("username", Field::Username),
    ] {
        let t: String = full
            .lines()
            .filter(|l| !l.starts_with(&format!("{key} =")))
            .flat_map(|l| [l, "\n"])
            .collect();
        let e = err(&doc(&[t]));
        assert_eq!(e, LoadError::MissingField { line: 3, field }, "{key}");
    }
}

#[test]
fn ids_must_be_canonical_v4_and_unique() {
    for bad in [
        "x",
        "3F2B8C1E-9A4D-4B6E-8F10-2A3B4C5D6E7F",
        "{3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f}",
        "3f2b8c1e9a4d4b6e8f102a3b4c5d6e7f",
        "3f2b8c1e-9a4d-1b6e-8f10-2a3b4c5d6e7f",
        "3f2b8c1e-9a4d-7b6e-8f10-2a3b4c5d6e7f",
        "3f2b8c1e-9a4d-4b6e-0f10-2a3b4c5d6e7f",
    ] {
        assert_eq!(
            err(&doc(&[table(bad, "Work", "")])),
            LoadError::Invalid {
                line: 4,
                id: None,
                field: Field::Id,
                reason: Reason::BadFormat
            },
            "{bad}"
        );
    }
    let id = ProfileId::parse(ID1).unwrap();
    assert_eq!(
        err(&doc(&[table(ID1, "A", ""), table(ID1, "B", "")])),
        LoadError::DuplicateId { line: 10, id }
    );
}

#[test]
fn duplicate_names_ignoring_case_are_refused() {
    let e = err(&doc(&[table(ID1, "Work", ""), table(ID2, "work", "")]));
    assert_eq!(
        e,
        LoadError::DuplicateName {
            line: 11,
            id: ProfileId::parse(ID2).unwrap()
        }
    );
}

fn ids(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("3f2b8c1e-9a4d-4b6e-8f10-{i:012x}"))
        .collect()
}

#[test]
fn profile_count_cap() {
    let make = |n| {
        doc(&ids(n)
            .iter()
            .enumerate()
            .map(|(i, id)| table(id, &format!("P{i}"), ""))
            .collect::<Vec<_>>())
    };
    assert_eq!(decode(make(100).as_bytes()).unwrap().len(), 100);
    assert_eq!(err(&make(101)), LoadError::TooManyProfiles);
}

#[test]
fn file_size_cap_is_checked_before_parsing() {
    let mut ok = doc(&[table(ID1, "Work", "")]).into_bytes();
    ok.push(b'#');
    ok.resize(usize::try_from(MAX_FILE_BYTES).unwrap(), b'x');
    assert_eq!(decode(&ok).unwrap().len(), 1);
    let mut over = vec![b'['; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    over[0] = b'=';
    assert_eq!(decode(&over), Err(LoadError::TooLarge));
    // T10 (task 026, D14): the cap is 2 MiB, and the message says so.
    assert_eq!(MAX_FILE_BYTES, 2 * 1024 * 1024);
    assert_eq!(
        LoadError::TooLarge.to_string(),
        "profiles.toml is larger than 2 MiB"
    );
}

#[test]
fn hostile_field_values_in_file_are_refused() {
    // Every refused shape of T02/T03/T05/T07/T09 (the shared tables), plus the file-only rows.
    let mut rows = refused_field_shapes();
    rows.push((Field::AuthGroup, String::new(), Reason::Empty));
    rows.push((Field::ReconnectTimeoutSecs, "9".into(), Reason::OutOfRange));
    // 24 control + 4 dash + 5 protocol + 14 fingerprint + 51 URL + 2 file-only rows.
    assert_eq!(rows.len(), 100);
    let id = ProfileId::parse(ID1).unwrap();
    for (field, value, reason) in rows {
        let key = field.key();
        let toml_value = if field == Field::ReconnectTimeoutSecs {
            value.clone()
        } else {
            toml::Value::String(value.clone()).to_string()
        };
        let base: String = table(ID1, "Work", "")
            .lines()
            .filter(|l| !l.starts_with(&format!("{key} =")))
            .flat_map(|l| [l, "\n"])
            .collect();
        let text = doc(&[format!("{base}{key} = {toml_value}\n")]);
        let want_line = 1 + text
            .lines()
            .position(|l| l.starts_with(&format!("{key} = ")))
            .unwrap();
        let e = err(&text);
        assert_eq!(
            e,
            LoadError::Invalid {
                line: want_line,
                id: Some(id),
                field,
                reason
            },
            "{key} = {value:?}"
        );
        assert_no_values(&e);
        if value.len() >= 4 {
            let shown = format!("{e} {e:?}");
            assert!(!shown.contains(&value), "{value:?} in {shown}");
        }
    }
}

#[test]
fn errors_never_contain_values() {
    // Each error kind built from a file whose values hold the markers.
    let files = [
        doc(&[table(ID1, "MarkerName", "password = \"markeruser\"")]),
        doc(&[table(ID1, "MarkerName", "auth_group = \"-MarkerGroup\"")]),
        doc(&[table(ID1, "MarkerName", ""), table(ID2, "markername", "")]),
        doc(&[table(ID1, "MarkerName", "protocol = \"markerhost\"")]),
        doc(&[table("markeruser", "MarkerName", "")]),
        format!("{}x = \"markerhost", doc(&[])),
        "schema_version = \"markerhost\"\n".to_owned(),
    ];
    for f in files {
        assert_no_values(&err(&f));
    }
}

fn sample(id: &str, name: &str, all: bool) -> Profile {
    let input = ProfileInput {
        name: name.into(),
        server_url: "vpn.example.com:8443/grp".into(),
        protocol: Some("gp".into()),
        username: "user".into(),
        auth_group: all.then(|| "Staff".into()),
        reconnect_timeout_secs: all.then_some(60),
        server_fingerprint: all.then(|| format!("pin-sha256:{}=", "A".repeat(43))),
        auth: None,
        routing: crate::profile::RoutingInput::default(),
        dns: crate::profile::DnsInput::default(),
        allow_lan: false,
        kill_switch: false,
    };
    Profile::new(
        ProfileId::parse(id).unwrap(),
        ProfileFields::parse(&input).unwrap(),
    )
}

#[test]
fn saved_file_holds_only_profile_keys() {
    let ps = vec![sample(ID1, "A", true), sample(ID2, "B", false)];
    let text = encode(&ps).unwrap();
    assert!(text.starts_with("schema_version = 5\n"), "{text}");
    for t in text.split("[[profile]]").skip(1) {
        assert!(t.contains("\nauth = \"password\"\n"), "{t}");
        assert!(t.contains(DEFAULT_ROUTING), "{t}");
        assert!(t.contains(DEFAULT_DNS), "{t}");
        // T15 (task 032): both kill-switch keys on every Profile.
        assert!(t.contains("\nkill_switch = false\n"), "{t}");
        assert!(t.contains("\nallow_lan = false\n"), "{t}");
    }
    let parsed: toml::Table = toml::from_str(&text).unwrap();
    let top: Vec<_> = parsed.keys().map(String::as_str).collect();
    assert_eq!(top, ["profile", "schema_version"]);
    let allowed: Vec<_> = PROFILE_KEYS.iter().map(|f| f.key()).collect();
    for t in parsed["profile"].as_array().unwrap() {
        for k in t.as_table().unwrap().keys() {
            assert!(allowed.contains(&k.as_str()), "{k}");
        }
        let routing: Vec<_> = t["routing"].as_table().unwrap().keys().cloned().collect();
        assert_eq!(routing, ["extra", "include", "mode"]);
        // T7 (task 026): the `dns` table holds exactly its three keys.
        let dns: Vec<_> = t["dns"].as_table().unwrap().keys().cloned().collect();
        assert_eq!(dns, ["mode", "search_domains", "servers"]);
    }
    assert_eq!(decode(text.as_bytes()).unwrap(), ps);
}

#[test]
fn largest_allowed_list_fits_in_the_cap() {
    let big = |i: usize, id: &str| {
        let input = ProfileInput {
            name: format!("{i:03}{}", "é".repeat(61)),
            server_url: format!("https://h.example/{}", "%2F".repeat(676)),
            protocol: Some("fortinet".into()),
            username: "\u{10FFFF}".repeat(256),
            auth_group: Some("\u{10FFFF}".repeat(128)),
            reconnect_timeout_secs: Some(3600),
            server_fingerprint: Some(format!("pin-sha256:{}=", "A".repeat(43))),
            auth: None,
            // T9 (task 025): both lists full of the longest canonical networks, outside the
            // reserved ranges (first group 2fff).
            routing: RoutingInput {
                mode: Some("only".into()),
                include: (0..64)
                    .map(|n| format!("2fff:ffff:ffff:ffff:ffff:ffff:ffff:ff{n:02x}/128"))
                    .collect(),
                extra: (64..128)
                    .map(|n| format!("2fff:ffff:ffff:ffff:ffff:ffff:ffff:ff{n:02x}/128"))
                    .collect(),
            },
            // T9 (task 026, D14): 4 of the longest stored servers (first group 2fff, outside the
            // reserved ranges) and 8 distinct 253-byte search domains.
            dns: crate::profile::DnsInput {
                mode: Some("custom".into()),
                servers: (0..4)
                    .map(|n| format!("2fff:ffff:ffff:ffff:ffff:ffff:ffff:fff{n:x}"))
                    .collect(),
                search_domains: (0..8)
                    .map(|n| {
                        format!(
                            "{n}{}.{}.{}.{}",
                            "a".repeat(62),
                            "b".repeat(63),
                            "c".repeat(63),
                            "d".repeat(61)
                        )
                    })
                    .collect(),
            },
            allow_lan: false,
            kill_switch: false,
        };
        Profile::new(
            ProfileId::parse(id).unwrap(),
            ProfileFields::parse(&input).unwrap(),
        )
    };
    let ps: Vec<_> = ids(100)
        .iter()
        .enumerate()
        .map(|(i, id)| big(i, id))
        .collect();
    let text = encode(&ps).unwrap();
    assert!(
        u64::try_from(text.len()).unwrap() < MAX_FILE_BYTES,
        "{}",
        text.len()
    );
    // D14: the same file would not fit the old 1 MiB cap.
    assert!(text.len() > 1_048_576, "{}", text.len());
    assert_eq!(ps[0].fields().dns().search_domains()[0].as_str().len(), 253);
    assert_eq!(decode(text.as_bytes()).unwrap(), ps);
}

fn arb_profile() -> impl Strategy<Value = ProfileInput> {
    (
        (any::<bool>(), any::<bool>()),
        "[A-Za-z0-9 é_.-]{1,64}",
        prop_oneof![
            Just("vpn.example.com".to_owned()),
            Just("https://[2001:db8::1]:443/x".to_owned()),
            Just("192.0.2.1/grp".to_owned())
        ],
        prop::sample::select(Protocol::ALL.to_vec()),
        "[A-Za-z0-9.@é][A-Za-z0-9.@é\\\\\"' -]{0,40}",
        prop::option::of("[A-Za-z0-9][A-Za-z0-9 \"'-]{0,20}"),
        prop::option::of(10i64..=3600),
        prop::option::of(Just(format!("pin-sha256:{}=", "Q".repeat(43)))),
        prop::sample::select(crate::profile::Auth::ALL.to_vec()),
        arb_routing(),
        arb_dns(),
    )
        .prop_map(
            |(
                (kill_switch, allow_lan),
                name,
                url,
                proto,
                user,
                group,
                timeout,
                fp,
                auth,
                routing,
                dns,
            )| ProfileInput {
                name,
                server_url: url,
                protocol: Some(proto.as_str().to_owned()),
                username: user,
                auth_group: group,
                reconnect_timeout_secs: timeout,
                server_fingerprint: fp,
                // T5: both values; `sso` with a non-AnyConnect protocol is filtered out by parse.
                auth: Some(auth.as_str().to_owned()),
                routing,
                dns,
                kill_switch,
                allow_lan,
            },
        )
}

/// T9 (task 026): both modes; `custom` with 1–4 servers of each family and 0–8 domains
/// (duplicates are filtered out by parse).
fn arb_dns() -> impl Strategy<Value = crate::profile::DnsInput> {
    let server = prop_oneof![
        (1u8..=126, 0u8..=255).prop_map(|(a, b)| format!("{a}.{b}.0.53")),
        (0x2000u16..=0x2fff).prop_map(|g| format!("{g:x}::53")),
    ];
    (
        prop::sample::select(crate::profile::DnsMode::ALL.to_vec()),
        prop::collection::vec(server, 1..=4),
        prop::collection::vec("[a-z][a-z0-9-]{0,10}[a-z]\\.[a-z]{2,6}", 0..=8),
    )
        .prop_map(|(mode, servers, domains)| {
            let custom = mode == crate::profile::DnsMode::Custom;
            crate::profile::DnsInput {
                mode: Some(mode.as_str().to_owned()),
                servers: if custom { servers } else { Vec::new() },
                search_domains: if custom { domains } else { Vec::new() },
            }
        })
}

/// T9 (task 025): both modes with 0–3 entries of each family (an `only` without include is
/// filtered out by parse).
fn arb_routing() -> impl Strategy<Value = RoutingInput> {
    let net = prop_oneof![
        (1u8..=126, 0u8..=255).prop_map(|(a, b)| format!("{a}.{b}.0.0/16")),
        (0x2000u16..=0x2fff).prop_map(|g| format!("{g:x}::/16")),
    ];
    (
        prop::sample::select(crate::profile::RoutingMode::ALL.to_vec()),
        prop::collection::vec(net.clone(), 0..=3),
        prop::collection::vec(net, 0..=3),
    )
        .prop_map(|(mode, include, extra)| RoutingInput {
            mode: Some(mode.as_str().to_owned()),
            include: if mode == crate::profile::RoutingMode::Only {
                include
            } else {
                Vec::new()
            },
            extra,
        })
}

use crate::profile::Protocol;

proptest! {
    #[test]
    fn encode_decode_round_trip(inputs in prop::collection::vec(arb_profile(), 0..5)) {
        let mut seen = HashSet::new();
        let ps: Vec<Profile> = inputs
            .iter()
            .filter_map(|i| ProfileFields::parse(i).ok())
            .filter(|f| seen.insert(f.name().key()))
            .map(|f| Profile::new(ProfileId::new_v4(), f))
            .collect();
        let text = encode(&ps).unwrap();
        prop_assert_eq!(decode(text.as_bytes()).unwrap(), ps);
    }
}

fn doc_v(version: u8, tables: &[String]) -> String {
    format!("schema_version = {version}\n\n{}", tables.join("\n"))
}

/// T1 (task 020), T5 (task 025): a v1 file loads with `auth = password` and the default routing
/// on every Profile and encodes as v4 (task 026: with the default DNS).
#[test]
fn v1_loads_with_password_auth_and_encodes_v4() {
    let text = doc(&[table(ID1, "A", "protocol = \"gp\"\n"), table(ID2, "B", "")]);
    let ps = decode(text.as_bytes()).unwrap();
    assert_eq!(ps.len(), 2);
    for p in &ps {
        assert_eq!(p.fields().auth(), crate::profile::Auth::Password);
        assert_eq!(p.fields().routing(), &crate::profile::Routing::default());
        assert_eq!(p.fields().dns(), &crate::profile::Dns::default());
    }
    let out = encode(&ps).unwrap();
    assert!(out.starts_with("schema_version = 5\n"), "{out}");
    assert_eq!(out.matches("auth = \"password\"").count(), 2, "{out}");
    assert_eq!(decode(out.as_bytes()).unwrap(), ps);
}

/// T3 / T4 (task 020): the `auth` key: unknown in v1; in v2 optional (`password`), `sso` only
/// with `anyconnect`, every other value or type refused.
#[test]
fn v2_auth_key_rules() {
    use crate::profile::Auth;
    assert_eq!(
        err(&doc(&[table(ID1, "A", "auth = \"sso\"\n")])),
        LoadError::UnknownKey {
            line: 8,
            key: Some("auth".into())
        }
    );
    let absent = decode(doc_v(2, &[table(ID1, "A", "")]).as_bytes()).unwrap();
    assert_eq!(absent[0].fields().auth(), Auth::Password);
    let sso = decode(doc_v(2, &[table(ID1, "A", "auth = \"sso\"\n")]).as_bytes()).unwrap();
    assert_eq!(sso[0].fields().auth(), Auth::Sso);
    let id = Some(ProfileId::parse(ID1).unwrap());
    for bad in ["\"SSO\"", "\"\"", "\"oidc\"", "\"password \""] {
        assert_eq!(
            err(&doc_v(2, &[table(ID1, "A", &format!("auth = {bad}\n"))])),
            LoadError::Invalid {
                line: 8,
                id,
                field: Field::Auth,
                reason: Reason::NotInList
            },
            "{bad}"
        );
    }
    assert_eq!(
        err(&doc_v(2, &[table(ID1, "A", "auth = 1\n")])),
        LoadError::WrongType {
            line: 8,
            field: Field::Auth
        }
    );
    for p in ["gp", "pulse", "nc", "f5", "fortinet", "array"] {
        let extra = format!("protocol = \"{p}\"\nauth = \"sso\"\n");
        assert_eq!(
            err(&doc_v(2, &[table(ID1, "A", &extra)])),
            LoadError::Invalid {
                line: 9,
                id,
                field: Field::Auth,
                reason: Reason::NotSupported
            },
            "{p}"
        );
    }
}

const DEFAULT_ROUTING: &str = "\n[profile.routing]\nmode = \"server\"\ninclude = []\nextra = []\n";
const DEFAULT_DNS: &str = "\n[profile.dns]\nmode = \"server\"\nservers = []\nsearch_domains = []\n";

/// T5 (task 025, AC1): a v2 file loads with `server` routing and empty lists on every Profile
/// and encodes as v4 with a full `routing` table on each.
#[test]
fn v2_loads_with_server_routing_and_encodes_v4() {
    let text = doc_v(
        2,
        &[
            table(ID1, "A", "auth = \"sso\"\n"),
            table(ID2, "B", "protocol = \"gp\"\n"),
        ],
    );
    let ps = decode(text.as_bytes()).unwrap();
    assert_eq!(ps.len(), 2);
    for p in &ps {
        assert_eq!(p.fields().routing(), &crate::profile::Routing::default());
    }
    assert_eq!(ps[0].fields().auth(), crate::profile::Auth::Sso);
    let out = encode(&ps).unwrap();
    assert!(out.starts_with("schema_version = 5\n"), "{out}");
    assert_eq!(out.matches(DEFAULT_ROUTING).count(), 2, "{out}");
    assert_eq!(decode(out.as_bytes()).unwrap(), ps);
}

/// T6 (task 025): the `routing` key: unknown in v1 and v2; in v3 optional, a table of the
/// closed keys `mode`, `include`, `extra`, each optional; wrong types and refused entries name
/// their own line.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn v3_routing_key_rules() {
    use crate::profile::{Routing, RoutingMode};
    let id = Some(ProfileId::parse(ID1).unwrap());
    // `table()` lines: 1 schema, 2 blank, 3 [[profile]], 4 id, 5 name, 6 url, 7 username; the
    // extra text starts on line 8.
    for v in [1u8, 2] {
        assert_eq!(
            err(&doc_v(v, &[table(ID1, "A", "routing = {}\n")])),
            LoadError::UnknownKey {
                line: 8,
                key: Some("routing".into())
            },
            "v{v}"
        );
    }
    let ok = |extra: &str| {
        decode(doc_v(3, &[table(ID1, "A", extra)]).as_bytes())
            .unwrap_or_else(|e| panic!("{extra}: {e:?}"))
            .remove(0)
    };
    assert_eq!(ok("").fields().routing(), &Routing::default());
    assert_eq!(ok("routing = {}\n").fields().routing(), &Routing::default());
    let only = ok(
        "[profile.routing]\nmode = \"only\"\ninclude = [\"10.0.0.0/8\", \"2001:db8::/32\"]\nextra = [\"172.16.0.0/12\"]\n",
    );
    let r = only.fields().routing();
    assert_eq!(r.mode(), RoutingMode::Only);
    assert_eq!(r.include().len(), 2);
    assert_eq!(r.extra().len(), 1);
    assert_eq!(
        ok("routing = { extra = [\"10.0.0.0/8\"] }\n")
            .fields()
            .routing()
            .extra()
            .len(),
        1
    );
    let wrong = |extra: &str, line, field| {
        assert_eq!(
            err(&doc_v(3, &[table(ID1, "A", extra)])),
            LoadError::WrongType { line, field },
            "{extra}"
        );
    };
    wrong("routing = \"x\"\n", 8, Field::Routing);
    wrong("routing = []\n", 8, Field::Routing);
    wrong("routing = { mode = 1 }\n", 8, Field::RoutingMode);
    wrong(
        "routing = { include = \"10.0.0.0/8\" }\n",
        8,
        Field::RoutingInclude,
    );
    wrong(
        "[profile.routing]\nmode = \"only\"\ninclude = [\n  \"10.0.0.0/8\",\n  1,\n]\n",
        12,
        Field::RoutingInclude,
    );
    wrong("routing = { extra = [true] }\n", 8, Field::RoutingExtra);
    assert_eq!(
        err(&doc_v(
            3,
            &[table(ID1, "A", "[profile.routing]\nexclude = []\n")]
        )),
        LoadError::UnknownKey {
            line: 9,
            key: Some("exclude".into())
        }
    );
    let invalid = |extra: &str, line, field, reason| {
        assert_eq!(
            err(&doc_v(3, &[table(ID1, "A", extra)])),
            LoadError::Invalid {
                line,
                id,
                field,
                reason
            },
            "{extra}"
        );
    };
    invalid(
        "[profile.routing]\nmode = \"only\"\ninclude = [\n  \"10.0.0.0/8\",\n  \"10.0.0.1/8\",\n]\n",
        12,
        Field::RoutingInclude,
        Reason::HostBits,
    );
    invalid(
        "[profile.routing]\nmode = \"only\"\ninclude = [\"10.0.0.0/8\"]\nextra = [\n  \"10.0.0.0/8\",\n]\n",
        12,
        Field::RoutingExtra,
        Reason::Duplicate,
    );
    invalid(
        "[profile.routing]\nmode = \"everything\"\n",
        9,
        Field::RoutingMode,
        Reason::NotInList,
    );
    invalid(
        "[profile.routing]\nmode = \"only\"\n",
        8,
        Field::RoutingInclude,
        Reason::Empty,
    );
    invalid(
        "[profile.routing]\ninclude = [\"10.0.0.0/8\"]\n",
        9,
        Field::RoutingInclude,
        Reason::NotSupported,
    );
    let many: Vec<String> = (0..65).map(|i| format!("\"10.{i}.0.0/16\"")).collect();
    invalid(
        &format!("[profile.routing]\nextra = [{}]\n", many.join(", ")),
        9,
        Field::RoutingExtra,
        Reason::TooMany,
    );
}

/// T7 (task 025, §8b Guard 1 in the file): each refused network in a v3 file gives `Invalid`,
/// and the error holds none of the value.
#[test]
fn routing_errors_hold_no_value() {
    for shape in [
        "10.0.0.0/8; rm -rf /",
        "$(id)",
        "`id`",
        "10.0.0.1/8",
        "0.0.0.0/0",
        "::/0",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "fe80::/16",
        "224.0.0.0/8",
        "10.0.0.0/33",
        "::ffff:0.0.0.0/96",
        "10.0.0.0/\n8",
    ] {
        let value = toml::Value::String(shape.to_owned()).to_string();
        let text = doc_v(
            3,
            &[table(
                ID1,
                "A",
                &format!("[profile.routing]\nextra = [{value}]\n"),
            )],
        );
        let e = err(&text);
        assert!(
            matches!(
                e,
                LoadError::Invalid {
                    field: Field::RoutingExtra,
                    ..
                }
            ),
            "{shape:?}: {e:?}"
        );
        let needle = shape.split(['/', '\n']).next().unwrap();
        for t in [e.to_string(), format!("{e:?}")] {
            assert!(!t.contains(needle), "{shape:?} in {t}");
        }
    }
}

/// T8 (task 026, AC1): a v3 file loads with no write and `server` DNS with empty lists on every
/// Profile (routing kept), and encodes as v4 with a full `dns` table on each; a v3 file holding
/// `dns` is refused (`dns` is not a v3 key).
#[test]
fn v3_loads_with_server_dns_and_encodes_v4() {
    let text = doc_v(
        3,
        &[
            table(
                ID1,
                "A",
                "[profile.routing]\nmode = \"only\"\ninclude = [\"10.0.0.0/8\"]\n",
            ),
            table(ID2, "B", ""),
        ],
    );
    let ps = decode(text.as_bytes()).unwrap();
    assert_eq!(ps.len(), 2);
    for p in &ps {
        assert_eq!(p.fields().dns(), &crate::profile::Dns::default());
    }
    assert_eq!(ps[0].fields().routing().include().len(), 1);
    let out = encode(&ps).unwrap();
    assert!(out.starts_with("schema_version = 5\n"), "{out}");
    assert_eq!(out.matches(DEFAULT_DNS).count(), 2, "{out}");
    assert_eq!(decode(out.as_bytes()).unwrap(), ps);
    for v in [1u8, 2, 3] {
        assert_eq!(
            err(&doc_v(v, &[table(ID1, "A", "dns = {}\n")])),
            LoadError::UnknownKey {
                line: 8,
                key: Some("dns".into())
            },
            "v{v}"
        );
    }
}

/// T7 (task 026, D3): the `dns` key in v4: optional, a table of the closed keys `mode`,
/// `servers`, `search_domains`, each optional; wrong types and refused entries name their own
/// line.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn v4_dns_key_rules() {
    use crate::profile::{Dns, DnsMode};
    let id = Some(ProfileId::parse(ID1).unwrap());
    let ok = |extra: &str| {
        decode(doc_v(4, &[table(ID1, "A", extra)]).as_bytes())
            .unwrap_or_else(|e| panic!("{extra}: {e:?}"))
            .remove(0)
    };
    assert_eq!(ok("").fields().dns(), &Dns::default());
    assert_eq!(ok("dns = {}\n").fields().dns(), &Dns::default());
    assert_eq!(
        ok("dns = { mode = \"server\" }\n").fields().dns(),
        &Dns::default()
    );
    let custom = ok(
        "[profile.dns]\nmode = \"custom\"\nservers = [\"9.9.9.9\", \"2620:FE::FE\"]\nsearch_domains = [\"Corp.Example\"]\n",
    );
    let d = custom.fields().dns();
    assert_eq!(d.mode(), DnsMode::Custom);
    assert_eq!(d.servers()[1].to_string(), "2620:fe::fe");
    assert_eq!(d.search_domains()[0].as_str(), "corp.example");
    let inline = ok("dns = { mode = \"custom\", servers = [\"9.9.9.9\"] }\n");
    assert_eq!(inline.fields().dns().servers().len(), 1);
    // `table()` lines: 1 schema, 2 blank, 3 [[profile]], 4 id, 5 name, 6 url, 7 username; the
    // extra text starts on line 8.
    let cases: Vec<(&str, LoadError)> = vec![
        (
            "[profile.dns]\nmode = \"custom\"\nscript = \"/tmp/x\"\n",
            LoadError::UnknownKey {
                line: 10,
                key: Some("script".into()),
            },
        ),
        (
            "dns = \"custom\"\n",
            LoadError::WrongType {
                line: 8,
                field: Field::Dns,
            },
        ),
        (
            "[profile.dns]\nmode = 1\n",
            LoadError::WrongType {
                line: 9,
                field: Field::DnsMode,
            },
        ),
        (
            "[profile.dns]\nmode = \"custom\"\nservers = \"9.9.9.9\"\n",
            LoadError::WrongType {
                line: 10,
                field: Field::DnsServers,
            },
        ),
        (
            "[profile.dns]\nmode = \"custom\"\nservers = [\n\"9.9.9.9\",\n1,\n]\n",
            LoadError::WrongType {
                line: 12,
                field: Field::DnsServers,
            },
        ),
        (
            "[profile.dns]\nmode = \"custom\"\nservers = [\"9.9.9.9\"]\nsearch_domains = [\n\"ok.example\",\n2,\n]\n",
            LoadError::WrongType {
                line: 13,
                field: Field::DnsSearchDomains,
            },
        ),
        (
            "[profile.dns]\nmode = \"Custom\"\n",
            LoadError::Invalid {
                line: 9,
                id,
                field: Field::DnsMode,
                reason: Reason::NotInList,
            },
        ),
        (
            "[profile.dns]\nmode = \"custom\"\nservers = [\n\"9.9.9.9\",\n\"127.0.0.1\",\n]\n",
            LoadError::Invalid {
                line: 12,
                id,
                field: Field::DnsServers,
                reason: Reason::Reserved,
            },
        ),
        (
            "[profile.dns]\nmode = \"custom\"\nservers = [\"9.9.9.9\"]\nsearch_domains = [\n\"a.example\",\n\"a.com.\",\n]\n",
            LoadError::Invalid {
                line: 13,
                id,
                field: Field::DnsSearchDomains,
                reason: Reason::BadFormat,
            },
        ),
        (
            // A whole-list refusal with no `servers` key: the `dns` table's line.
            "[profile.dns]\nmode = \"custom\"\n",
            LoadError::Invalid {
                line: 8,
                id,
                field: Field::DnsServers,
                reason: Reason::Empty,
            },
        ),
        (
            "[profile.dns]\nservers = [\"9.9.9.9\"]\n",
            LoadError::Invalid {
                line: 9,
                id,
                field: Field::DnsServers,
                reason: Reason::NotSupported,
            },
        ),
        (
            "[profile.dns]\nmode = \"custom\"\nservers = [\"9.9.9.9\", \"1.1.1.1\", \"8.8.8.8\", \"8.8.4.4\", \"9.9.9.10\"]\n",
            LoadError::Invalid {
                line: 10,
                id,
                field: Field::DnsServers,
                reason: Reason::TooMany,
            },
        ),
    ];
    for (extra, want) in cases {
        assert_eq!(err(&doc_v(4, &[table(ID1, "A", extra)])), want, "{extra}");
    }
}

/// T7 (task 026, no personal data in logs): no `LoadError` from a refused `dns` value holds the
/// value.
#[test]
fn dns_errors_hold_no_value() {
    for extra in [
        "[profile.dns]\nmode = \"markerhost\"\n",
        "[profile.dns]\nmode = \"custom\"\nservers = [\"markerhost\"]\n",
        "[profile.dns]\nmode = \"custom\"\nservers = [\"9.9.9.9\"]\nsearch_domains = [\"markerhost.\"]\n",
        "[profile.dns]\nmarkerhost = 1\n",
    ] {
        let e = err(&doc_v(4, &[table(ID1, "A", extra)]));
        assert!(!format!("{e} {e:?}").contains("9.9.9.9"), "{e}");
        assert!(matches!(
            e,
            LoadError::Invalid { .. } | LoadError::UnknownKey { .. }
        ));
        if let LoadError::UnknownKey { .. } = e {
            continue;
        }
        assert_no_values(&e);
    }
}

/// T15 (task 032, §9b): a v4 file loads with `kill_switch` and `allow_lan` off on every
/// Profile (no write on load) and encodes as v5 with both keys on each; a v1–v4 file holding
/// either key is refused (they are not keys of those versions).
#[test]
fn v4_loads_with_both_false_and_encodes_v5() {
    let text = doc_v(4, &[table(ID1, "A", ""), table(ID2, "B", "")]);
    let ps = decode(text.as_bytes()).unwrap();
    for p in &ps {
        assert!(!p.fields().kill_switch());
        assert!(!p.fields().allow_lan());
    }
    let out = encode(&ps).unwrap();
    assert!(out.starts_with("schema_version = 5\n"), "{out}");
    assert_eq!(out.matches("\nkill_switch = false\n").count(), 2, "{out}");
    assert_eq!(out.matches("\nallow_lan = false\n").count(), 2, "{out}");
    assert_eq!(decode(out.as_bytes()).unwrap(), ps);
    for v in [1u8, 2, 3, 4] {
        for key in ["kill_switch", "allow_lan"] {
            assert_eq!(
                err(&doc_v(v, &[table(ID1, "A", &format!("{key} = true\n"))])),
                LoadError::UnknownKey {
                    line: 8,
                    key: Some(key.into())
                },
                "v{v} {key}"
            );
        }
    }
}

/// T15 (task 032): in v5 each kill-switch key is optional (absent: off) and a boolean; any
/// other type is `WrongType` at its own line.
#[test]
fn v5_bool_key_rules() {
    let one = |extra: &str| decode(doc_v(5, &[table(ID1, "A", extra)]).as_bytes());
    let absent = one("").unwrap().remove(0);
    assert!(!absent.fields().kill_switch() && !absent.fields().allow_lan());
    let on = one("kill_switch = true\nallow_lan = true\n")
        .unwrap()
        .remove(0);
    assert!(on.fields().kill_switch() && on.fields().allow_lan());
    let only = one("kill_switch = true\n").unwrap().remove(0);
    assert!(only.fields().kill_switch() && !only.fields().allow_lan());
    for (key, field) in [
        ("kill_switch", Field::KillSwitch),
        ("allow_lan", Field::AllowLan),
    ] {
        for bad in ["\"yes\"", "1", "\"true\"", "[]", "{}"] {
            assert_eq!(
                err(&doc_v(
                    5,
                    &[table(
                        ID1,
                        "A",
                        &format!("auth = \"password\"\n{key} = {bad}\n")
                    )]
                )),
                LoadError::WrongType { line: 9, field },
                "{key} = {bad}"
            );
        }
    }
    let text = encode(std::slice::from_ref(&on)).unwrap();
    assert!(text.contains("\nkill_switch = true\n"), "{text}");
    assert!(text.contains("\nallow_lan = true\n"), "{text}");
    assert_eq!(decode(text.as_bytes()).unwrap(), vec![on]);
}
