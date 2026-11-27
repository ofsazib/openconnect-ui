//! Tests of the `profiles.toml` codec (T20–T33 of the task 001 plan).

use proptest::prelude::*;

use super::*;
use crate::profile::test_shapes::refused_field_shapes;
use crate::profile::{Field, Reason};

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
fn schema_version_other_than_1_or_2_is_refused() {
    // T2 (task 020): 1 and 2 are read; 0, 3 and every other version are refused.
    for v in [
        "3",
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
        err("schema_version = 3\nnew_key = 1\n"),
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
    assert!(text.starts_with("schema_version = 2\n"), "{text}");
    for t in text.split("[[profile]]").skip(1) {
        assert!(t.contains("\nauth = \"password\"\n"), "{t}");
    }
    let parsed: toml::Table = toml::from_str(&text).unwrap();
    let top: Vec<_> = parsed.keys().map(String::as_str).collect();
    assert_eq!(top, ["profile", "schema_version"]);
    let allowed: Vec<_> = PROFILE_KEYS.iter().map(|f| f.key()).collect();
    for t in parsed["profile"].as_array().unwrap() {
        for k in t.as_table().unwrap().keys() {
            assert!(allowed.contains(&k.as_str()), "{k}");
        }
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
    assert_eq!(decode(text.as_bytes()).unwrap(), ps);
}

fn arb_profile() -> impl Strategy<Value = ProfileInput> {
    (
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
    )
        .prop_map(
            |(name, url, proto, user, group, timeout, fp, auth)| ProfileInput {
                name,
                server_url: url,
                protocol: Some(proto.as_str().to_owned()),
                username: user,
                auth_group: group,
                reconnect_timeout_secs: timeout,
                server_fingerprint: fp,
                // T5: both values; `sso` with a non-AnyConnect protocol is filtered out by parse.
                auth: Some(auth.as_str().to_owned()),
            },
        )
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

/// T1 (task 020): a v1 file loads with `auth = password` on every Profile and encodes as v2.
#[test]
fn v1_loads_with_password_auth_and_encodes_v2() {
    let text = doc(&[table(ID1, "A", "protocol = \"gp\"\n"), table(ID2, "B", "")]);
    let ps = decode(text.as_bytes()).unwrap();
    assert_eq!(ps.len(), 2);
    for p in &ps {
        assert_eq!(p.fields().auth(), crate::profile::Auth::Password);
    }
    let out = encode(&ps).unwrap();
    assert!(out.starts_with("schema_version = 2\n"), "{out}");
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
