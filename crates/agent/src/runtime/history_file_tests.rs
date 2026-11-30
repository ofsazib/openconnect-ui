//! Task 027 T45, T46: the history file's I/O.

use std::os::unix::fs::PermissionsExt as _;
use std::sync::mpsc;
use std::time::Duration;

use ocui_core::history::EndKind;
use ocui_core::profile::ProfileId;

use super::*;

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const WATCHDOG: Duration = Duration::from_secs(3);

fn rec(ended_at: u64) -> SessionRecord {
    SessionRecord {
        profile_id: ProfileId::parse(P).unwrap(),
        started_at: 1,
        ended_at,
        bytes_in: 10,
        bytes_out: 20,
        end: EndKind::Dropped,
    }
}

/// Runs `load(dir)` on another thread; panics when it hasn't returned within [`WATCHDOG`].
fn load_within(dir: &Path, fifo: Option<&Path>) -> Result<Option<Decoded>, HistoryError> {
    let (tx, rx) = mpsc::channel();
    let owned = dir.to_owned();
    std::thread::spawn(move || {
        let _ = tx.send(load(&owned));
    });
    let Ok(got) = rx.recv_timeout(WATCHDOG) else {
        if let Some(f) = fifo {
            let _ = OpenOptions::new().write(true).open(f);
        }
        panic!("load blocked for {WATCHDOG:?}");
    };
    got
}

/// T45 (G3, AC4 missing file): every `load` outcome.
#[test]
fn load_outcomes() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let path = d.join(HISTORY_FILE_NAME);
    assert_eq!(load(d), Ok(None), "missing");

    fs::write(&path, encode(&[rec(5)])).unwrap();
    let got = load(d).unwrap().unwrap();
    assert_eq!(got.records, vec![rec(5)]);

    // A symlink at the path is not followed.
    fs::remove_file(&path).unwrap();
    let target = d.join("target.jsonl");
    fs::write(&target, encode(&[rec(5)])).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(load(d), Err(HistoryError::NotRegularFile), "symlink");
    fs::remove_file(&path).unwrap();

    // A FIFO neither blocks nor is read.
    nix::unistd::mkfifo(&path, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    assert_eq!(
        load_within(d, Some(&path)),
        Err(HistoryError::NotRegularFile),
        "fifo"
    );
    fs::remove_file(&path).unwrap();

    fs::create_dir(&path).unwrap();
    assert_eq!(load(d), Err(HistoryError::NotRegularFile), "directory");
    fs::remove_dir(&path).unwrap();

    fs::write(&path, vec![b'\n'; usize::try_from(MAX_FILE_BYTES).unwrap()]).unwrap();
    assert!(load(d).is_ok(), "at the cap");
    fs::write(
        &path,
        vec![b'\n'; usize::try_from(MAX_FILE_BYTES).unwrap() + 1],
    )
    .unwrap();
    assert_eq!(load(d), Err(HistoryError::TooLarge), "cap + 1");

    fs::write(&path, "{\"version\":2}\n").unwrap();
    assert_eq!(load(d), Err(HistoryError::UnknownVersion(2)));
}

/// T46 (AC4): `save` is atomic and 0600; a leftover temp and a symlink at the path are replaced
/// (the symlink's target untouched).
#[test]
fn save_is_atomic_0600() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let path = d.join(HISTORY_FILE_NAME);
    save(d, &[rec(5)]).unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o600);
    assert!(!d.join(HISTORY_TEMP_FILE_NAME).exists());

    fs::write(d.join(HISTORY_TEMP_FILE_NAME), "leftover").unwrap();
    save(d, &[rec(5), rec(6)]).unwrap();
    assert_eq!(load(d).unwrap().unwrap().records, vec![rec(5), rec(6)]);
    assert!(!d.join(HISTORY_TEMP_FILE_NAME).exists());

    fs::remove_file(&path).unwrap();
    let target = d.join("target.jsonl");
    fs::write(&target, "untouched").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    save(d, &[]).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
    assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\"version\":1}\n");

    // A missing directory: the error names the kind only, nothing is created.
    let gone = d.join("gone");
    assert_eq!(
        save(&gone, &[]),
        Err(HistoryError::Io(io::ErrorKind::NotFound))
    );
    assert!(!gone.exists());
}
