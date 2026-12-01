//! Task 029.01 IB-*: each refused record and directory shape, and the write path.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};

use ocui_core::BUNDLE_ID;
use ocui_core::self_removal::{AppPath, INSTALLED_BY, InstalledBy, Refusal, WallSecs};

use super::{read, read_owned, write};

fn me() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn text(extra: &str) -> String {
    format!("app_path = \"/Applications/OpenConnect UI.app\"\nbundle_id = \"{BUNDLE_ID}\"\n{extra}")
}

/// A 0700 directory holding a 0644 record with `body`.
fn dir_with(tmp: &Path, body: &[u8]) -> PathBuf {
    let dir = tmp.join("data");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let f = dir.join(INSTALLED_BY);
    fs::write(&f, body).unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
    dir
}

fn record() -> InstalledBy {
    InstalledBy {
        app_path: AppPath::parse("/Applications/OpenConnect UI.app").unwrap(),
        missing_since: None,
    }
}

#[test]
fn valid_record_reads_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = dir_with(tmp.path(), text("").as_bytes());
    assert_eq!(read(&dir, me()), Ok(record()));
    let at_cap = format!("{}{}", text(""), "#".repeat(4096 - text("").len()));
    fs::create_dir(tmp.path().join("x")).unwrap();
    let dir = dir_with(&tmp.path().join("x"), at_cap.as_bytes());
    assert_eq!(read(&dir, me()), Ok(record()));
}

/// IB `installed_by_refusal_table` (AC5, §8b, §13.7).
#[allow(clippy::too_many_lines, reason = "one row per refused shape")]
#[test]
fn installed_by_refusal_table() {
    type Shape = fn(&Path);
    let body_rows: Vec<(&str, Vec<u8>, Refusal)> = vec![
        (
            "4097 bytes",
            {
                let t = text("");
                format!("{t}{}", "#".repeat(4097 - t.len())).into_bytes()
            },
            Refusal::Oversized,
        ),
        (
            "extra key",
            text("extra = 1\n").into_bytes(),
            Refusal::UnknownField,
        ),
        (
            "key defined here",
            text("zz_029_01 = \"x\"\n").into_bytes(),
            Refusal::UnknownField,
        ),
        ("bad TOML", b"app_path = ".to_vec(), Refusal::Malformed),
        (
            "not UTF-8",
            b"app_path = \"\xff\"".to_vec(),
            Refusal::NotUtf8,
        ),
        (
            "other bundle id",
            b"app_path = \"/A.app\"\nbundle_id = \"com.example.other\"\n".to_vec(),
            Refusal::BundleIdMismatch,
        ),
        (
            "missing_since 0",
            text("missing_since = 0\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            "missing_since -1",
            text("missing_since = -1\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            "missing_since text",
            text("missing_since = \"x\"\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            "missing_since over",
            text("missing_since = 253402300800\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            "dot-dot app_path",
            format!("app_path = \"/a/../A.app\"\nbundle_id = \"{BUNDLE_ID}\"\n").into_bytes(),
            Refusal::BadAppPath,
        ),
    ];
    for (name, body, want) in body_rows {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dir_with(tmp.path(), &body);
        assert_eq!(read(&dir, me()), Err(want), "{name}");
    }
    let file_rows: Vec<(&str, Shape, Refusal)> = vec![
        (
            "absent",
            |d| fs::remove_file(d.join(INSTALLED_BY)).unwrap(),
            Refusal::Missing,
        ),
        (
            "0664",
            |d| chmod(&d.join(INSTALLED_BY), 0o664),
            Refusal::BadMode,
        ),
        (
            "0646",
            |d| chmod(&d.join(INSTALLED_BY), 0o646),
            Refusal::BadMode,
        ),
        (
            "0600",
            |d| chmod(&d.join(INSTALLED_BY), 0o600),
            Refusal::BadMode,
        ),
        (
            "0444",
            |d| chmod(&d.join(INSTALLED_BY), 0o444),
            Refusal::BadMode,
        ),
        (
            "4644 setuid",
            |d| chmod(&d.join(INSTALLED_BY), 0o4644),
            Refusal::BadMode,
        ),
        (
            "symlink",
            |d| {
                let f = d.join(INSTALLED_BY);
                fs::rename(&f, d.join("real")).unwrap();
                symlink(d.join("real"), &f).unwrap();
            },
            Refusal::Symlink,
        ),
        (
            "second hard link",
            |d| fs::hard_link(d.join(INSTALLED_BY), d.join("second")).unwrap(),
            Refusal::Hardlinked,
        ),
        (
            "FIFO",
            |d| {
                let f = d.join(INSTALLED_BY);
                fs::remove_file(&f).unwrap();
                nix::unistd::mkfifo(&f, nix::sys::stat::Mode::from_bits_truncate(0o644)).unwrap();
                chmod(&f, 0o644);
            },
            Refusal::NotRegular,
        ),
        (
            "directory",
            |d| {
                let f = d.join(INSTALLED_BY);
                fs::remove_file(&f).unwrap();
                fs::create_dir(&f).unwrap();
            },
            Refusal::NotRegular,
        ),
        ("dir group-writable", |d| chmod(d, 0o770), Refusal::BadDir),
        ("dir 0755", |d| chmod(d, 0o755), Refusal::BadDir),
        ("dir 0701", |d| chmod(d, 0o701), Refusal::BadDir),
    ];
    for (name, shape, want) in file_rows {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dir_with(tmp.path(), text("").as_bytes());
        shape(&dir);
        assert_eq!(read(&dir, me()), Err(want), "{name}");
    }
    // The directory a symlink, and owned by another uid.
    let tmp = tempfile::tempdir().unwrap();
    let dir = dir_with(tmp.path(), text("").as_bytes());
    let link = tmp.path().join("link");
    symlink(&dir, &link).unwrap();
    assert_eq!(read(&link, me()), Err(Refusal::BadDir));
    assert_eq!(read(&dir, me() + 1), Err(Refusal::BadDir));
    assert_eq!(
        read(&tmp.path().join("missing"), me()),
        Err(Refusal::BadDir)
    );
    // The file owned by another uid than the required one.
    assert_eq!(read_owned(&dir, me(), me() + 1), Err(Refusal::NotRootOwned));
}

fn chmod(p: &Path, mode: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

/// D9: the Helper's write keeps `app_path` and `bundle_id`, sets `missing_since`, mode 0644,
/// no temp file left; a later write without it clears it.
#[test]
fn write_round_trips_and_keeps_the_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = dir_with(tmp.path(), text("").as_bytes());
    let mut rec = record();
    rec.missing_since = Some(WallSecs(1_800_000_000));
    // A leftover temp file is replaced.
    fs::write(dir.join(format!("{INSTALLED_BY}.new")), "junk").unwrap();
    write(&dir, me(), &rec).unwrap();
    assert_eq!(read(&dir, me()), Ok(rec.clone()));
    let m = fs::metadata(dir.join(INSTALLED_BY)).unwrap();
    assert_eq!(m.mode() & 0o7777, 0o644);
    assert!(!dir.join(format!("{INSTALLED_BY}.new")).exists());
    rec.missing_since = None;
    write(&dir, me(), &rec).unwrap();
    assert_eq!(read(&dir, me()), Ok(record()));
    // A refused directory gets no write.
    chmod(&dir, 0o755);
    assert!(write(&dir, me(), &rec).is_err());
    chmod(&dir, 0o700);
    // A symlink at the temp name is unlinked, its target untouched.
    let target = tmp.path().join("target");
    fs::write(&target, "keep").unwrap();
    symlink(&target, dir.join(format!("{INSTALLED_BY}.new"))).unwrap();
    write(&dir, me(), &rec).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
}
