//! Task 022 T1, T4, T5, T7, T8: the `settings.toml` codec.

use proptest::prelude::*;

use super::*;
use crate::settings::SETTINGS_KEYS;

const ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn id() -> ProfileId {
    ProfileId::parse(ID).unwrap()
}

/// T1: every shape round-trips, with the exact text.
#[test]
fn round_trip_every_shape() {
    for (settings, text) in [
        (
            AppSettings::default(),
            "schema_version = 1\nconnect_on_launch = false\n".to_owned(),
        ),
        (
            AppSettings::new(id(), false),
            format!("schema_version = 1\ndefault_profile = \"{ID}\"\nconnect_on_launch = false\n"),
        ),
        (
            AppSettings::new(id(), true),
            format!("schema_version = 1\ndefault_profile = \"{ID}\"\nconnect_on_launch = true\n"),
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

/// T5: only `schema_version = 1` is read.
#[test]
fn other_schema_versions_are_refused() {
    for v in ["0", "2", "-1", "99999999999999999999"] {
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
    assert_eq!(SETTINGS_KEYS.len(), 3);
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
        "schema_version = 1\nconnect_on_launch = false\n"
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
