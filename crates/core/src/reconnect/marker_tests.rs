//! T30, T31: the cancelled-drop marker's codec and file I/O.

use std::os::unix::fs::PermissionsExt as _;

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

/// T31: `load` / `save` cases: missing, saved, overwritten, mode 0600, leftover temp, a
/// symlink, a directory, an oversize file, a malformed file, an unreadable file, and a save into
/// a missing directory.
#[test]
fn load_and_save_cases() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    assert_eq!(load(d), Ok(None));

    save(d, marked()).unwrap();
    assert_eq!(load(d), Ok(Some(marked())));
    let mode = fs::metadata(d.join(MARKER_FILE_NAME))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(mode, 0o600);

    fs::write(d.join(MARKER_TEMP_FILE_NAME), "leftover").unwrap();
    let other = CancelledDrop::new(marked().profile_id(), 7);
    save(d, other).unwrap();
    assert_eq!(load(d), Ok(Some(other)));
    assert!(!d.join(MARKER_TEMP_FILE_NAME).exists());

    let path = d.join(MARKER_FILE_NAME);
    fs::write(&path, "garbage =").unwrap();
    assert_eq!(load(d), Err(MarkerError::Malformed));

    fs::write(
        &path,
        "x".repeat(usize::try_from(MAX_MARKER_BYTES).unwrap() + 1),
    )
    .unwrap();
    assert_eq!(load(d), Err(MarkerError::TooLarge));

    fs::write(&path, encode(marked())).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads a mode-000 file; only assert when the read is refused.
    if File::open(&path).is_err() {
        assert_eq!(
            load(d),
            Err(MarkerError::Io(io::ErrorKind::PermissionDenied))
        );
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

    fs::remove_file(&path).unwrap();
    let real = d.join("real.toml");
    fs::write(&real, encode(marked())).unwrap();
    std::os::unix::fs::symlink(&real, &path).unwrap();
    assert_eq!(load(d), Err(MarkerError::NotRegularFile));

    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(load(d), Err(MarkerError::NotRegularFile));

    let gone = d.join("missing-dir");
    assert_eq!(
        save(&gone, marked()),
        Err(MarkerError::Io(io::ErrorKind::NotFound))
    );
}
