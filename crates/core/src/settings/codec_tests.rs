//! Task 022 T1, T4, T5, T7, T8 and task 023 T6, T7: the `settings.toml` codec.

use proptest::prelude::*;

use super::*;
use crate::settings::SETTINGS_KEYS;
use crate::trust::{MAX_TRUSTED, Ssid, SsidError, TrustedList};

const ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn id() -> ProfileId {
    ProfileId::parse(ID).unwrap()
}

const TAIL: &str = "trusted_ssids = []\ndisconnect_on_trusted = false\n";

fn list(names: &[&str]) -> TrustedList {
    TrustedList::new(names.iter().map(|n| Ssid::parse(n).unwrap()).collect()).unwrap()
}

/// T1 (task 023: written as v2): every shape round-trips, with the exact text.
#[test]
fn round_trip_every_shape() {
    for (settings, text) in [
        (
            AppSettings::default(),
            format!("schema_version = 2\nconnect_on_launch = false\n{TAIL}"),
        ),
        (
            AppSettings::new(id(), false),
            format!(
                "schema_version = 2\ndefault_profile = \"{ID}\"\nconnect_on_launch = false\n{TAIL}"
            ),
        ),
        (
            AppSettings::new(id(), true),
            format!(
                "schema_version = 2\ndefault_profile = \"{ID}\"\nconnect_on_launch = true\n{TAIL}"
            ),
        ),
        (
            AppSettings::default()
                .with_trusted(list(&["Home", "Café \"5G\""]))
                .with_disconnect_on_trusted(true),
            "schema_version = 2\nconnect_on_launch = false\ntrusted_ssids = [\"Home\", 'Café \"5G\"']\ndisconnect_on_trusted = true\n".to_owned(),
        ),
    ] {
        assert_eq!(encode(&settings), text);
        assert_eq!(decode(text.as_bytes()), Ok(settings));
    }
}

proptest! {
    /// T1: encode → decode is the identity.
    #[test]
    fn encode_decode_round_trip(bytes in any::<[u8; 16]>(), set in any::<bool>(), on in any::<bool>()) {
        let uuid = uuid::Builder::from_random_bytes(bytes).into_uuid();
        let pid = ProfileId::parse(&uuid.hyphenated().to_string()).unwrap();
        let s = if set { AppSettings::new(pid, on) } else { AppSettings::default() };
        prop_assert_eq!(decode(encode(&s).as_bytes()), Ok(s));
    }

    /// Task 023 T7: any valid list (quotes, backslashes, brackets, `#`, emoji, CJK) and flag
    /// round-trips.
    #[test]
    fn trusted_round_trip(
        names in proptest::collection::vec(
            proptest::collection::vec(
                prop_oneof![
                    Just('"'), Just('\\'), Just(']'), Just('#'), Just('\''), Just(' '),
                    Just('😀'), Just('家'), Just('é'), proptest::char::range('a', 'z'),
                ],
                1..=8,
            ),
            0..=MAX_TRUSTED,
        ),
        flag in any::<bool>(),
    ) {
        let mut ssids: Vec<Ssid> = Vec::new();
        for chars in names {
            let text: String = chars.into_iter().collect();
            if let Ok(s) = Ssid::parse(&text) && !ssids.contains(&s) {
                ssids.push(s);
            }
        }
        let s = AppSettings::default()
            .with_trusted(TrustedList::new(ssids).unwrap())
            .with_disconnect_on_trusted(flag);
        prop_assert_eq!(decode(encode(&s).as_bytes()), Ok(s));
    }
}

/// Task 023 T6: a v1 file is read as v2 (no trusted network, off) and written as v2; the
/// migration round-trips.
#[test]
fn v1_migrates_to_v2() {
    let v1 = format!("schema_version = 1\ndefault_profile = \"{ID}\"\nconnect_on_launch = true\n");
    let s = decode(v1.as_bytes()).unwrap();
    assert_eq!(s, AppSettings::new(id(), true));
    assert!(s.trusted().is_empty());
    assert!(!s.disconnect_on_trusted());
    let v2 = encode(&s);
    assert_eq!(
        v2,
        format!("schema_version = 2\ndefault_profile = \"{ID}\"\nconnect_on_launch = true\n{TAIL}")
    );
    assert_eq!(decode(v2.as_bytes()), Ok(s));
    assert_eq!(decode(b"schema_version = 1\n"), Ok(AppSettings::default()));
}

/// Task 023 T6: a v2 key in a v1 file is unknown there.
#[test]
fn v2_keys_refused_in_v1() {
    for (text, key) in [
        ("schema_version = 1\ntrusted_ssids = []\n", "trusted_ssids"),
        (
            "disconnect_on_trusted = true\nschema_version = 1\n",
            "disconnect_on_trusted",
        ),
    ] {
        assert_eq!(
            decode(text.as_bytes()),
            Err(SettingsLoadError::UnknownKey {
                key: Some(key.to_owned())
            }),
            "{text}"
        );
    }
}

/// Task 023 T6: a v2 file's missing keys are their defaults; an unknown key or a wrong type is
/// refused.
#[test]
fn v2_missing_and_unknown_keys() {
    assert_eq!(decode(b"schema_version = 2\n"), Ok(AppSettings::default()));
    let s = decode(b"schema_version = 2\ntrusted_ssids = [\"A\"]\n").unwrap();
    assert_eq!(s.trusted(), &list(&["A"]));
    assert!(!s.disconnect_on_trusted());
    let s = decode(b"schema_version = 2\ndisconnect_on_trusted = true\n").unwrap();
    assert!(s.trusted().is_empty());
    assert!(s.disconnect_on_trusted());
    assert_eq!(
        decode(b"schema_version = 2\nextra = 1\n"),
        Err(SettingsLoadError::UnknownKey {
            key: Some("extra".to_owned())
        })
    );
    for (text, key) in [
        (
            "schema_version = 2\ndisconnect_on_trusted = \"yes\"\n",
            SettingsKey::DisconnectOnTrusted,
        ),
        (
            "schema_version = 2\ntrusted_ssids = \"x\"\n",
            SettingsKey::TrustedSsids,
        ),
        (
            "schema_version = 2\ntrusted_ssids = [1]\n",
            SettingsKey::TrustedSsids,
        ),
        (
            "schema_version = 2\ntrusted_ssids = [\"a\", [\"b\"]]\n",
            SettingsKey::TrustedSsids,
        ),
    ] {
        assert_eq!(
            decode(text.as_bytes()),
            Err(SettingsLoadError::WrongType { key }),
            "{text}"
        );
    }
}

/// Task 023 T6: each invalid name shape is refused with its index and kind; no error text
/// holds the name.
#[test]
fn invalid_trusted_ssids() {
    let planted = "PlantedHomeNet-7f3a";
    let fifty: Vec<String> = (0..MAX_TRUSTED)
        .map(|i| format!("\"{planted}{i}\""))
        .collect();
    let mut fifty_one = fifty.clone();
    fifty_one.push(format!("\"{planted}x\""));
    let cases = [
        (format!("[\"\", \"{planted}\"]"), 0, SsidError::Empty),
        (
            format!("[\"{planted}\", \"{}\"]", "a".repeat(33)),
            1,
            SsidError::TooLong,
        ),
        (format!("[\"{planted}\\u0007\"]"), 0, SsidError::ControlChar),
        (
            format!("[\"{planted}\", \"{planted}\"]"),
            1,
            SsidError::Duplicate,
        ),
        (
            format!("[{}]", fifty_one.join(", ")),
            50,
            SsidError::TooMany,
        ),
    ];
    for (array, index, error) in cases {
        let text = format!("schema_version = 2\ntrusted_ssids = {array}\n");
        let want = SettingsLoadError::InvalidTrustedSsid { index, error };
        assert_eq!(decode(text.as_bytes()), Err(want.clone()), "{array}");
        assert!(!want.to_string().contains(planted));
        assert!(!format!("{want:?}").contains(planted));
    }
    // The boundaries' allowed sides: 32 bytes and 50 names.
    let text = format!(
        "schema_version = 2\ntrusted_ssids = [\"{}\"]\n",
        "a".repeat(32)
    );
    assert_eq!(decode(text.as_bytes()).unwrap().trusted().len(), 1);
    let text = format!(
        "schema_version = 2\ntrusted_ssids = [{}]\n",
        fifty.join(", ")
    );
    assert_eq!(
        decode(text.as_bytes()).unwrap().trusted().len(),
        MAX_TRUSTED
    );
}

/// T4: a value of another TOML type, per key.
#[test]
fn bad_types_are_refused() {
    for (text, key) in [
        ("schema_version = \"1\"\n", SettingsKey::SchemaVersion),
        (
            "schema_version = 1\ndefault_profile = 1\n",
            SettingsKey::DefaultProfile,
        ),
        (
            "schema_version = 1\nconnect_on_launch = \"yes\"\n",
            SettingsKey::ConnectOnLaunch,
        ),
        (
            "schema_version = 1\nconnect_on_launch = 1\n",
            SettingsKey::ConnectOnLaunch,
        ),
    ] {
        assert_eq!(
            decode(text.as_bytes()),
            Err(SettingsLoadError::WrongType { key }),
            "{text}"
        );
    }
}

/// T5 (task 023: and 2): only `schema_version` 1 and 2 are read.
#[test]
fn other_schema_versions_are_refused() {
    for v in ["0", "3", "-1", "99999999999999999999"] {
        let text = format!("schema_version = {v}\nconnect_on_launch = false\n");
        assert_eq!(
            decode(text.as_bytes()),
            Err(SettingsLoadError::UnsupportedSchemaVersion),
            "{v}"
        );
    }
}

/// T7 / G1: the refused shapes, each with its error; no error text quotes a value.
#[test]
fn refused_shapes() {
    let secret_like = "PLANTED-value-022";
    let cases: Vec<(Vec<u8>, SettingsLoadError)> = vec![
        (vec![0xff, 0xfe], SettingsLoadError::NotUtf8),
        (
            format!("schema_version = 1\n{secret_like} = = 2\n").into_bytes(),
            SettingsLoadError::Syntax,
        ),
        (
            b"schema_version = 1\nschema_version = 1\n".to_vec(),
            SettingsLoadError::Syntax,
        ),
        (
            b"connect_on_launch = false\n".to_vec(),
            SettingsLoadError::MissingSchemaVersion,
        ),
        (
            format!("schema_version = 1\ndefault_profile = \"{secret_like}\"\n").into_bytes(),
            SettingsLoadError::InvalidProfileId,
        ),
        (
            b"schema_version = 1\ndefault_profile = \"AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAA1\"\n"
                .to_vec(),
            SettingsLoadError::InvalidProfileId,
        ),
        (
            b"schema_version = 1\n[default_profile]\nid = 1\n".to_vec(),
            SettingsLoadError::WrongType {
                key: SettingsKey::DefaultProfile,
            },
        ),
        (
            format!("schema_version = 1\n\"{secret_like} with space\" = 1\n").into_bytes(),
            SettingsLoadError::UnknownKey { key: None },
        ),
        (
            vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1],
            SettingsLoadError::TooLarge,
        ),
    ];
    for (bytes, err) in cases {
        let got = decode(&bytes);
        assert_eq!(got, Err(err.clone()));
        assert!(!err.to_string().contains(secret_like));
    }
}

/// G1 default branch: a key the test makes up is refused and named.
#[test]
fn unknown_key_is_refused() {
    assert_eq!(
        decode(b"schema_version = 1\nzz_test_key = true\n"),
        Err(SettingsLoadError::UnknownKey {
            key: Some("zz_test_key".to_owned())
        })
    );
    assert_eq!(SETTINGS_KEYS.len(), 5);
}

/// A file with no keys is the defaults.
#[test]
fn empty_or_comment_only_is_default() {
    for text in ["", "# c\n", "\n\n"] {
        assert_eq!(
            decode(text.as_bytes()),
            Ok(AppSettings::default()),
            "{text:?}"
        );
    }
}

/// T8 (D3): on without a Default Profile is read as off and written as off.
#[test]
fn on_without_default_reads_off() {
    let s = decode(b"schema_version = 1\nconnect_on_launch = true\n").unwrap();
    assert_eq!(s, AppSettings::default());
    assert_eq!(
        encode(&s),
        format!("schema_version = 2\nconnect_on_launch = false\n{TAIL}")
    );
}

/// T6 at the codec: exactly 64 KiB is read, one byte more is not.
#[test]
fn cap_both_sides() {
    let base = "schema_version = 1\nconnect_on_launch = true\n# ";
    let cap = usize::try_from(MAX_FILE_BYTES).unwrap();
    let mut at_cap = base.to_owned();
    at_cap.push_str(&"x".repeat(cap - base.len()));
    assert_eq!(at_cap.len(), cap);
    assert_eq!(decode(at_cap.as_bytes()), Ok(AppSettings::default()));
    at_cap.push('x');
    assert_eq!(decode(at_cap.as_bytes()), Err(SettingsLoadError::TooLarge));
}
