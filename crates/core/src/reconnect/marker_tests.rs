//! T30: the cancelled-drop marker's codec (its file I/O, T31 and T37, is the Agent's
//! `runtime::marker_file`).

use super::*;

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn marked() -> CancelledDrop {
    CancelledDrop::new(ProfileId::parse(P).unwrap(), 1_800_000_000)
}

/// T30: the exact text, a round trip, and every refusal of the closed list.
#[test]
#[allow(clippy::too_many_lines, reason = "one flat table")]
fn codec_round_trip_and_refusals() {
    let text = encode(marked());
    assert_eq!(
        text,
        format!("schema_version = 1\nprofile_id = \"{P}\"\nat = 1800000000\n")
    );
    assert_eq!(decode(text.as_bytes()), Ok(marked()));
    let max = format!(
        "schema_version = 1\nprofile_id = \"{P}\"\nat = {}\n",
        i64::MAX
    );
    assert_eq!(
        decode(max.as_bytes()).map(CancelledDrop::at),
        Ok(u64::try_from(i64::MAX).unwrap())
    );
    let zero = format!("schema_version = 1\nprofile_id = \"{P}\"\nat = 0\n");
    assert_eq!(decode(zero.as_bytes()).map(CancelledDrop::at), Ok(0));

    let id = format!("profile_id = \"{P}\"");
    let rows: Vec<(&str, String, MarkerError)> =
        vec![
        ("empty", String::new(), MarkerError::Malformed),
        ("not toml", "this is not toml".into(), MarkerError::Malformed),
        (
            "missing version",
            format!("{id}\nat = 1\n"),
            MarkerError::Malformed,
        ),
        (
            "version 2",
            format!("schema_version = 2\n{id}\nat = 1\n"),
            MarkerError::UnsupportedVersion,
        ),
        (
            "version 0",
            format!("schema_version = 0\n{id}\nat = 1\n"),
            MarkerError::UnsupportedVersion,
        ),
        (
            "version as text",
            format!("schema_version = \"1\"\n{id}\nat = 1\n"),
            MarkerError::Malformed,
        ),
        (
            "missing id",
            "schema_version = 1\nat = 1\n".into(),
            MarkerError::Malformed,
        ),
        (
            "missing at",
            format!("schema_version = 1\n{id}\n"),
            MarkerError::Malformed,
        ),
        (
            "unknown key",
            format!("schema_version = 1\n{id}\nat = 1\nuser = \"x\"\n"),
            MarkerError::Malformed,
        ),
        (
            "duplicate key",
            format!("schema_version = 1\n{id}\nat = 1\nat = 2\n"),
            MarkerError::Malformed,
        ),
        (
            "negative at",
            format!("schema_version = 1\n{id}\nat = -1\n"),
            MarkerError::Malformed,
        ),
        (
            "at as text",
            format!("schema_version = 1\n{id}\nat = \"1\"\n"),
            MarkerError::Malformed,
        ),
        (
            "at as float",
            format!("schema_version = 1\n{id}\nat = 1.5\n"),
            MarkerError::Malformed,
        ),
        (
            "uppercase id",
            format!(
                "schema_version = 1\nprofile_id = \"{}\"\nat = 1\n",
                P.to_uppercase()
            ),
            MarkerError::Malformed,
        ),
        (
            "v1 uuid",
            "schema_version = 1\nprofile_id = \"aaaaaaaa-aaaa-1aaa-8aaa-aaaaaaaaaaa1\"\nat = 1\n"
                .into(),
            MarkerError::Malformed,
        ),
        (
            "nested table",
            format!("schema_version = 1\n{id}\nat = 1\n[x]\ny = 1\n"),
            MarkerError::Malformed,
        ),
    ];
    for (name, text, want) in rows {
        assert_eq!(decode(text.as_bytes()), Err(want), "{name}");
    }
    assert_eq!(decode(&[0xff, 0xfe]), Err(MarkerError::Malformed));
    let big = format!(
        "schema_version = 1\n{id}\nat = 1\n#{}\n",
        "x".repeat(usize::try_from(MAX_MARKER_BYTES).unwrap())
    );
    assert_eq!(decode(big.as_bytes()), Err(MarkerError::TooLarge));
    // Exactly at the cap: read (a comment pads it).
    let base = format!("schema_version = 1\n{id}\nat = 1\n#");
    let pad = usize::try_from(MAX_MARKER_BYTES).unwrap() - base.len();
    let at_cap = format!("{base}{}", "x".repeat(pad));
    assert_eq!(at_cap.len(), 1024);
    assert!(decode(at_cap.as_bytes()).is_ok());
}
