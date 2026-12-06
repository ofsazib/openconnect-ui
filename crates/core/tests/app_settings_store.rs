//! Task 022 T2–T7: the `settings.toml` store on a temp directory.

#![cfg(unix)]
#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::path::Path;

use ocui_core::profile::ProfileId;
use ocui_core::settings::{
    AppSettings, FILE_NAME, MAX_FILE_BYTES, SettingsKey, SettingsLoadError, SettingsStore,
    SettingsStoreError,
};

const ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

fn id() -> ProfileId {
    ProfileId::parse(ID).unwrap()
}

/// Opens a store over `text` and checks it is read-only with `err`, refuses a save and leaves
/// the file's bytes as they were.
fn assert_read_only(dir: &Path, text: &[u8], err: &SettingsLoadError) {
    let path = dir.join(FILE_NAME);
    fs::write(&path, text).unwrap();
    let mut store = SettingsStore::open(dir);
    assert_eq!(store.load_error(), Some(err));
    assert_eq!(store.get(), AppSettings::default());
    assert_eq!(
        store.save(AppSettings::new(id(), true)),
        Err(SettingsStoreError::ReadOnly)
    );
    assert_eq!(fs::read(&path).unwrap(), text);
}

/// T2: a missing file is the defaults, and nothing is created.
#[test]
fn missing_file_is_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::open(dir.path());
    assert_eq!(store.get(), AppSettings::default());
    assert_eq!(store.load_error(), None);
    assert!(!dir.path().join(FILE_NAME).exists());
}

/// T1 at file level: a saved file reads back.
#[test]
fn saved_file_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = SettingsStore::open(dir.path());
    for s in [
        AppSettings::new(id(), true),
        AppSettings::new(id(), false),
        AppSettings::default(),
    ] {
        store.save(s.clone()).unwrap();
        assert_eq!(SettingsStore::open(dir.path()).get(), s);
    }
}

/// T3: an unknown key → read-only with an error, the file unchanged.
#[test]
fn unknown_key_read_only_file_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    assert_read_only(
        dir.path(),
        b"schema_version = 1\nzz_test_key = 1\n",
        &SettingsLoadError::UnknownKey {
            key: Some("zz_test_key".to_owned()),
        },
    );
}

/// T4: a bad type → read-only, the file unchanged.
#[test]
fn bad_type_read_only_file_unchanged() {
    for (text, key) in [
        (
            "schema_version = 1\ndefault_profile = 1\n",
            SettingsKey::DefaultProfile,
        ),
        (
            "schema_version = 1\nconnect_on_launch = \"yes\"\n",
            SettingsKey::ConnectOnLaunch,
        ),
        ("schema_version = \"1\"\n", SettingsKey::SchemaVersion),
    ] {
        let dir = tempfile::tempdir().unwrap();
        assert_read_only(
            dir.path(),
            text.as_bytes(),
            &SettingsLoadError::WrongType { key },
        );
    }
}

/// T5 (task 046: 4 is read, 5 is not): an unknown `schema_version` → read-only, the file
/// unchanged.
#[test]
fn unknown_schema_version_read_only() {
    for v in ["0", "5", "99999999999999999999"] {
        let dir = tempfile::tempdir().unwrap();
        assert_read_only(
            dir.path(),
            format!("schema_version = {v}\n").as_bytes(),
            &SettingsLoadError::UnsupportedSchemaVersion,
        );
    }
}

/// T6: a file of exactly 64 KiB loads; one byte more → `TooLarge`, unchanged.
#[test]
fn cap_64_kib_both_sides() {
    let cap = usize::try_from(MAX_FILE_BYTES).unwrap();
    let head =
        format!("schema_version = 1\ndefault_profile = \"{ID}\"\nconnect_on_launch = true\n# ");
    let mut text = head.clone();
    text.push_str(&"x".repeat(cap - head.len()));
    assert_eq!(text.len(), cap);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), &text).unwrap();
    let store = SettingsStore::open(dir.path());
    assert_eq!(store.load_error(), None);
    assert_eq!(store.get(), AppSettings::new(id(), true));

    text.push('x');
    let dir = tempfile::tempdir().unwrap();
    assert_read_only(dir.path(), text.as_bytes(), &SettingsLoadError::TooLarge);
}

/// T7: a symlink or a directory at the path is not read.
#[test]
fn non_regular_paths_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("elsewhere.toml");
    fs::write(
        &target,
        format!("schema_version = 1\ndefault_profile = \"{ID}\"\n"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join(FILE_NAME)).unwrap();
    let mut store = SettingsStore::open(dir.path());
    assert_eq!(store.load_error(), Some(&SettingsLoadError::NotRegularFile));
    assert_eq!(
        store.save(AppSettings::default()),
        Err(SettingsStoreError::ReadOnly)
    );
    assert!(
        fs::symlink_metadata(dir.path().join(FILE_NAME))
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
    assert_eq!(
        SettingsStore::open(dir.path()).load_error(),
        Some(&SettingsLoadError::NotRegularFile)
    );
}

/// A fixed file loads on reload: the store leaves read-only.
#[test]
fn reload_recovers_after_the_file_is_fixed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, "schema_version = 1\nzz = 1\n").unwrap();
    let mut store = SettingsStore::open(dir.path());
    assert!(store.load_error().is_some());
    fs::write(
        &path,
        format!("schema_version = 1\ndefault_profile = \"{ID}\"\n"),
    )
    .unwrap();
    assert_eq!(store.reload(), Ok(()));
    assert_eq!(store.get(), AppSettings::new(id(), false));
    store.save(AppSettings::new(id(), true)).unwrap();
}
