//! T18 (task 032): each refused file and directory shape, and the write path.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::Path;

use ocui_core::killswitch::state::encode;
use ocui_core::killswitch::{StateRead, StateRecord, Token};

use super::{FILE_NAME, StateDir};

fn me() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn record() -> StateRecord {
    StateRecord::safe(Token::parse_decimal("7").unwrap(), None)
}

/// A 0700 state dir holding a valid 0600 file.
fn valid(tmp: &Path) -> StateDir {
    let dir = tmp.join("state");
    let s = StateDir::new(dir.clone(), me());
    s.write(&record()).unwrap();
    s
}

fn file(s: &StateDir) -> std::path::PathBuf {
    s.path().join(FILE_NAME)
}

#[test]
fn valid_file_reads_back() {
    let tmp = tempfile::tempdir().unwrap();
    let s = valid(tmp.path());
    assert_eq!(s.read(), StateRead::Valid(record()));
    let m = fs::metadata(file(&s)).unwrap();
    assert_eq!(m.mode() & 0o7777, 0o600);
    assert_eq!(fs::metadata(s.path()).unwrap().mode() & 0o7777, 0o700);
    assert!(!s.path().join("killswitch.toml.new").exists());
}

/// T18: every refused file shape → `Tampered`.
#[test]
fn refused_file_shapes() {
    type Shape = fn(&StateDir);
    let shapes: [(&str, Shape); 8] = [
        ("symlink to a valid file", |s| {
            let target = s.path().join("real");
            fs::rename(file(s), &target).unwrap();
            symlink(&target, file(s)).unwrap();
        }),
        ("mode 0644", |s| {
            fs::set_permissions(file(s), fs::Permissions::from_mode(0o644)).unwrap();
        }),
        ("mode 0640", |s| {
            fs::set_permissions(file(s), fs::Permissions::from_mode(0o640)).unwrap();
        }),
        ("mode 0400", |s| {
            fs::set_permissions(file(s), fs::Permissions::from_mode(0o400)).unwrap();
        }),
        ("hard link", |s| {
            fs::hard_link(file(s), s.path().join("other")).unwrap();
        }),
        ("a directory", |s| {
            fs::remove_file(file(s)).unwrap();
            fs::create_dir(file(s)).unwrap();
        }),
        ("a FIFO", |s| {
            fs::remove_file(file(s)).unwrap();
            nix::unistd::mkfifo(&file(s), nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
        }),
        ("extra key", |s| {
            let text = format!("{}x = 1\n", encode(&record()));
            fs::write(file(s), text).unwrap();
        }),
    ];
    for (name, shape) in shapes {
        let tmp = tempfile::tempdir().unwrap();
        let s = valid(tmp.path());
        shape(&s);
        assert_eq!(s.read(), StateRead::Tampered, "{name}");
    }
    // Another owner: the required uid is not the file's.
    let tmp = tempfile::tempdir().unwrap();
    let s = valid(tmp.path());
    let other = StateDir::new(s.path().to_owned(), me() + 1);
    assert_eq!(other.read(), StateRead::DirRefused);
    // Oversize (4097 bytes, mode 0600).
    let tmp = tempfile::tempdir().unwrap();
    let s = valid(tmp.path());
    fs::write(file(&s), "#".repeat(4097)).unwrap();
    assert_eq!(s.read(), StateRead::Tampered);
}

/// T18: every refused directory shape → `DirRefused`; 0700 passes; a missing one is `Absent`.
#[test]
fn refused_dir_shapes() {
    for mode in [0o775, 0o755, 0o750, 0o705, 0o710, 0o701] {
        let tmp = tempfile::tempdir().unwrap();
        let s = valid(tmp.path());
        fs::set_permissions(s.path(), fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(s.read(), StateRead::DirRefused, "{mode:o}");
        assert!(s.write(&record()).is_err(), "{mode:o}");
    }
    let tmp = tempfile::tempdir().unwrap();
    let real = valid(tmp.path());
    let link = tmp.path().join("link");
    symlink(real.path(), &link).unwrap();
    assert_eq!(StateDir::new(link, me()).read(), StateRead::DirRefused);
    let s = StateDir::new(real.path().to_owned(), me() + 1);
    assert_eq!(s.read(), StateRead::DirRefused);
    let missing = StateDir::new(tmp.path().join("missing"), me());
    assert_eq!(missing.read(), StateRead::Absent);
    let s = valid(tmp.path());
    fs::remove_file(file(&s)).unwrap();
    assert_eq!(s.read(), StateRead::Absent);
}

/// T18: `ensure` creates a missing dir 0700; a leftover temp file is replaced; a write over a
/// symlink replaces the link and leaves its target alone; delete is idempotent.
#[test]
fn write_path() {
    let tmp = tempfile::tempdir().unwrap();
    let s = StateDir::new(tmp.path().join("new"), me());
    s.ensure().unwrap();
    assert_eq!(fs::metadata(s.path()).unwrap().mode() & 0o7777, 0o700);
    fs::write(s.path().join("killswitch.toml.new"), "junk").unwrap();
    s.write(&record()).unwrap();
    assert_eq!(s.read(), StateRead::Valid(record()));
    assert!(!s.path().join("killswitch.toml.new").exists());

    let target = tmp.path().join("target");
    fs::write(&target, "keep").unwrap();
    fs::remove_file(file(&s)).unwrap();
    symlink(&target, file(&s)).unwrap();
    s.write(&record()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
    assert!(
        !fs::symlink_metadata(file(&s))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(s.read(), StateRead::Valid(record()));

    s.delete().unwrap();
    s.delete().unwrap();
    assert_eq!(s.read(), StateRead::Absent);
}
