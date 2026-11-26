//! T31, T37, T38: the cancelled-drop marker's file I/O (moved from `ocui_core` in fix round 3).

use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use ocui_core::profile::ProfileId;

use super::*;

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
/// How long one `load` may take before the test calls it blocked.
const WATCHDOG: Duration = Duration::from_secs(3);

fn marked() -> CancelledDrop {
    CancelledDrop::new(ProfileId::parse(P).unwrap(), 1_800_000_000)
}

fn mkfifo(path: &Path) {
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
}

/// Runs `load(dir)` on another thread; panics when it hasn't returned within [`WATCHDOG`]
/// (after opening `fifo` for writing, which releases an `open` blocked on that FIFO).
fn load_within(dir: &Path, fifo: Option<&Path>) -> Result<Option<CancelledDrop>, MarkerError> {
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

/// T31: `load` / `save` cases: missing, saved, overwritten, mode 0600, leftover temp, a
/// malformed, oversize and unreadable file, and a save into a missing directory.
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

    let gone = d.join("missing-dir");
    assert_eq!(
        save(&gone, marked()),
        Err(MarkerError::Io(io::ErrorKind::NotFound))
    );
}

/// What a T37 row plants at the marker's path.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// A symlink to a valid marker outside the directory.
    SymlinkToValid,
    /// A symlink to a missing file.
    SymlinkDangling,
    /// A symlink to a FIFO.
    SymlinkToFifo,
    /// A symlink to a directory.
    SymlinkToDir,
    /// A FIFO (no writer).
    Fifo,
    /// A directory.
    Dir,
    /// A bound Unix socket.
    Socket,
}

/// T37 (r2 F1, class: check-then-open on disk input): every non-regular shape at the path is
/// refused with `NotRegularFile`, without following a symlink and without blocking.
#[test]
fn non_regular_shapes_are_refused_without_blocking() {
    for shape in [
        Shape::SymlinkToValid,
        Shape::SymlinkDangling,
        Shape::SymlinkToFifo,
        Shape::SymlinkToDir,
        Shape::Fifo,
        Shape::Dir,
        Shape::Socket,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let path = dir.path().join(MARKER_FILE_NAME);
        let mut fifo: Option<PathBuf> = None;
        let _listener;
        match shape {
            Shape::SymlinkToValid => {
                let real = outside.path().join("real.toml");
                fs::write(&real, encode(marked())).unwrap();
                std::os::unix::fs::symlink(&real, &path).unwrap();
            }
            Shape::SymlinkDangling => {
                std::os::unix::fs::symlink(outside.path().join("gone"), &path).unwrap();
            }
            Shape::SymlinkToFifo => {
                let f = outside.path().join("fifo");
                mkfifo(&f);
                std::os::unix::fs::symlink(&f, &path).unwrap();
                fifo = Some(f);
            }
            Shape::SymlinkToDir => {
                std::os::unix::fs::symlink(outside.path(), &path).unwrap();
            }
            Shape::Fifo => {
                mkfifo(&path);
                fifo = Some(path.clone());
            }
            Shape::Dir => fs::create_dir(&path).unwrap(),
            Shape::Socket => _listener = UnixListener::bind(&path).unwrap(),
        }
        assert_eq!(
            load_within(dir.path(), fifo.as_deref()),
            Err(MarkerError::NotRegularFile),
            "{shape:?}"
        );
    }
}

/// T38 (r2 F1, the review's race probes): while another thread swaps a regular marker
/// (`at = 1`) with a symlink to an outside marker (`at = 7`), or with a fresh FIFO, every `load`
/// returns within the watchdog and never reads the outside marker.
#[test]
fn swap_races_never_follow_or_block() {
    for fifo_swap in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let d = dir.path().to_owned();
        let path = d.join(MARKER_FILE_NAME);
        let regular = CancelledDrop::new(marked().profile_id(), 1);
        let foreign = CancelledDrop::new(marked().profile_id(), 7);
        let real = outside.path().join("real.toml");
        fs::write(&real, encode(foreign)).unwrap();
        fs::write(&path, encode(regular)).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let swapper = {
            let (stop, d, path, real) = (Arc::clone(&stop), d.clone(), path.clone(), real.clone());
            std::thread::spawn(move || {
                let staged = d.join("staged");
                let mut flip = false;
                while !stop.load(Ordering::SeqCst) {
                    let _ = fs::remove_file(&staged);
                    if flip {
                        fs::write(&staged, encode(regular)).unwrap();
                    } else if fifo_swap {
                        mkfifo(&staged);
                    } else {
                        std::os::unix::fs::symlink(&real, &staged).unwrap();
                    }
                    fs::rename(&staged, &path).unwrap();
                    flip = !flip;
                }
            })
        };
        let mut seen_regular = 0;
        for _ in 0..500 {
            match load_within(&d, Some(&path)) {
                Ok(Some(got)) => {
                    assert_eq!(got, regular, "fifo_swap {fifo_swap}");
                    seen_regular += 1;
                }
                Err(MarkerError::NotRegularFile | MarkerError::Malformed) | Ok(None) => {}
                Err(e) => panic!("fifo_swap {fifo_swap}: {e:?}"),
            }
        }
        stop.store(true, Ordering::SeqCst);
        swapper.join().unwrap();
        assert!(
            seen_regular > 0,
            "fifo_swap {fifo_swap}: the race never read the file"
        );
    }
}

/// T38b (the write path): `save`'s directory open refuses a FIFO and a regular file without
/// blocking and syncs a directory; a save whose marker and temp paths are symlinks replaces them
/// and leaves their target untouched.
#[test]
fn save_shapes() {
    let outside = tempfile::tempdir().unwrap();
    let fifo = outside.path().join("fifo-dir");
    mkfifo(&fifo);
    let file = outside.path().join("file");
    fs::write(&file, "x").unwrap();
    for not_dir in [fifo.clone(), file] {
        let (tx, rx) = mpsc::channel();
        let p = not_dir.clone();
        std::thread::spawn(move || {
            let _ = tx.send(sync_dir(&p).map_err(|e| e.kind()));
        });
        let got = rx.recv_timeout(WATCHDOG).unwrap_or_else(|_| {
            let _ = OpenOptions::new().write(true).open(&fifo);
            panic!("sync_dir blocked on {not_dir:?}");
        });
        assert_eq!(got, Err(io::ErrorKind::NotADirectory), "{not_dir:?}");
    }
    assert!(sync_dir(outside.path()).is_ok());

    let dir = tempfile::tempdir().unwrap();
    let target = outside.path().join("target.toml");
    fs::write(&target, "untouched").unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join(MARKER_FILE_NAME)).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join(MARKER_TEMP_FILE_NAME)).unwrap();
    save(dir.path(), marked()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
    assert_eq!(load(dir.path()), Ok(Some(marked())));
}
