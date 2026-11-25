//! Socket file lifecycle: mode, stale and live sockets, non-socket paths, signals, bad flags.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

mod common;

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;

use common::{Helper, my_uid, run_helper};
use nix::sys::signal::Signal;

fn uid() -> String {
    my_uid().to_string()
}

fn refuse_at(path: &std::path::Path) -> (std::process::ExitStatus, String) {
    let uid = uid();
    run_helper(&[
        OsStr::new("--socket"),
        path.as_os_str(),
        OsStr::new("--allowed-uid"),
        OsStr::new(&uid),
    ])
}

#[test]
fn socket_is_created_with_mode_0600() {
    let helper = Helper::start(&[]);
    let mode = fs::metadata(&helper.socket).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// The mode comes from the Helper, not from the umask it inherits: under umask `000` a socket
/// bound by this test is `0777`, the Helper's is still `0600`.
#[test]
fn socket_is_0600_under_umask_000() {
    let control_dir = tempfile::tempdir().unwrap();
    let control = control_dir.path().join("control.sock");
    let (helper, _listener) = common::with_umask(nix::sys::stat::Mode::empty(), || {
        let listener = UnixListener::bind(&control).unwrap();
        (Helper::start(&[]), listener)
    });
    let control_mode = fs::metadata(&control).unwrap().permissions().mode();
    assert_eq!(control_mode & 0o777, 0o777, "umask 000 was not in effect");
    let mode = fs::metadata(&helper.socket).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    helper.assert_serves();
}

#[test]
fn signal_removes_socket_and_exits_0() {
    for sig in [Signal::SIGINT, Signal::SIGTERM] {
        let mut helper = Helper::start(&[]);
        let _idle = helper.connect();
        helper.signal(sig);
        let status = helper.wait();
        assert_eq!(status.code(), Some(0), "{sig}");
        assert!(!helper.socket.exists(), "{sig}: socket left behind");
    }
}

#[test]
fn shutdown_leaves_a_replaced_path_alone() {
    let mut helper = Helper::start(&[]);
    fs::remove_file(&helper.socket).unwrap();
    fs::write(&helper.socket, b"someone else's file").unwrap();
    helper.signal(Signal::SIGTERM);
    assert_eq!(helper.wait().code(), Some(0));
    assert_eq!(fs::read(&helper.socket).unwrap(), b"someone else's file");
}

#[test]
fn stale_socket_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    drop(UnixListener::bind(&socket).unwrap());
    assert!(
        socket.exists(),
        "the dropped listener leaves its file behind"
    );
    let uid = uid();
    let helper = Helper::start_at(dir, socket, &["--allowed-uid", &uid]);
    helper.assert_serves();
}

#[test]
fn live_socket_refuses_second_helper() {
    let first = Helper::start(&[]);
    let (status, err) = refuse_at(&first.socket);
    assert_eq!(status.code(), Some(1));
    assert!(err.contains("another Helper is serving"), "{err}");
    first.assert_serves();
}

#[test]
fn non_socket_path_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    fs::write(&file, b"keep me").unwrap();
    let subdir = dir.path().join("dir");
    fs::create_dir(&subdir).unwrap();
    let link = dir.path().join("link");
    symlink(&file, &link).unwrap();
    let live = Helper::start(&[]);
    let link_to_socket = dir.path().join("link-to-socket");
    symlink(&live.socket, &link_to_socket).unwrap();
    let fifo = dir.path().join("fifo");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    for path in [&file, &subdir, &link, &link_to_socket, &fifo] {
        let (status, err) = refuse_at(path);
        assert_eq!(status.code(), Some(1), "{}", path.display());
        assert!(
            err.contains("exists and is not a socket"),
            "{}: {err}",
            path.display()
        );
    }
    assert_eq!(fs::read(&file).unwrap(), b"keep me");
    assert!(subdir.is_dir());
    assert_eq!(fs::read_link(&link).unwrap(), file);
    assert_eq!(fs::read_link(&link_to_socket).unwrap(), live.socket);
    live.assert_serves();
}

/// A symlink to a dead socket, and a path through a socket or a symlink to one, is refused: the
/// dead socket and the link are left in place and nothing is bound.
#[test]
fn symlink_to_dead_socket_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let dead = dir.path().join("dead.sock");
    drop(UnixListener::bind(&dead).unwrap());
    let link = dir.path().join("link");
    symlink(&dead, &link).unwrap();
    let (status, err) = refuse_at(&link);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(err.contains("exists and is not a socket"), "{err}");
    for path in [dir.path().join("link/"), dir.path().join("dead.sock/")] {
        let (status, err) = refuse_at(&path);
        assert_eq!(status.code(), Some(1), "{}: {err}", path.display());
    }
    assert_eq!(fs::read_link(&link).unwrap(), dead);
    let meta = fs::symlink_metadata(&dead).unwrap();
    assert!(
        std::os::unix::fs::FileTypeExt::is_socket(&meta.file_type()),
        "the dead socket must be left in place"
    );
    let mut names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    names.sort();
    assert_eq!(names, ["dead.sock", "link"], "nothing may be created");
}

#[test]
fn invalid_socket_path_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let too_long = format!("{}/{}", dir.path().display(), "a".repeat(104));
    let uid = uid();
    for path in ["h.sock", too_long.as_str(), ""] {
        let (status, err) = run_helper(&[
            OsStr::new("--socket"),
            OsStr::new(path),
            OsStr::new("--allowed-uid"),
            OsStr::new(&uid),
        ]);
        assert_eq!(status.code(), Some(2), "{path}: {err}");
    }
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        0,
        "nothing may be created"
    );
}

#[test]
fn bad_flags_exit_2_and_create_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let uid = uid();
    let cases: [&[&str]; 7] = [
        &["--read-timeout-ms", "49"],
        &["--read-timeout-ms", "60001"],
        &["--read-timeout-ms", "abc"],
        &["--allowed-uid", "-1"],
        &["--allowed-uid", "abc"],
        &["--allowed-uid", "4294967296"],
        &["--TestOnlyFlagXyz"],
    ];
    for extra in cases {
        let mut args = vec![OsStr::new("--socket"), socket.as_os_str()];
        if !extra.contains(&"--allowed-uid") {
            args.extend([OsStr::new("--allowed-uid"), OsStr::new(&uid)]);
        }
        args.extend(extra.iter().map(OsStr::new));
        let (status, err) = run_helper(&args);
        assert_eq!(status.code(), Some(2), "{extra:?}: {err}");
        assert!(!socket.exists(), "{extra:?}: a socket was created");
    }
    for ok in ["50", "60000"] {
        let helper = Helper::start(&["--read-timeout-ms", ok]);
        helper.assert_serves();
    }
}

#[test]
fn missing_parent_directory_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let (status, err) = refuse_at(&dir.path().join("absent/h.sock"));
    assert_eq!(status.code(), Some(1));
    assert!(err.contains("cannot bind"), "{err}");
}

/// `--allowed-uid 4294967295` is `(uid_t)-1`, which chown ignores: refused with exit 1 before any
/// socket work.
#[test]
fn allowed_uid_u32_max_exits_1_and_binds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("h.sock");
    let (status, err) = run_helper(&[
        OsStr::new("--socket"),
        socket.as_os_str(),
        OsStr::new("--allowed-uid"),
        OsStr::new("4294967295"),
    ]);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(
        err.contains("the allowed uid 4294967295 is (uid_t)-1, which chown ignores"),
        "{err}"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
