//! G4 (task 051): every Linux stub item of the Helper returns its stub-table value, runs no
//! process and touches no file (one assertion per row).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::ffi::CString;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ocui_core::Unsupported;
use ocui_core::ipc::{FrameTransport, LinkClosed, MachServiceName, XpcErrorKind};
use ocui_core::killswitch::controller::ResolveFailed;
use ocui_core::killswitch::{PfCommand, PfError, PfOps, StateRead, StateRecord};
use ocui_core::openconnect::copy::Expect;
use ocui_core::self_removal::{AppPath, InstalledBy, Refusal, RemovalPaths};

use super::*;

fn empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn gate_and_identity_stubs_refuse() {
    assert_eq!(serve_supported(), Err(Unsupported));
    assert_eq!(
        console_uid().unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert!(!is_root());
    assert_eq!(euid(), nix::unistd::geteuid().as_raw());
}

#[test]
fn listener_reports_invalid_once_and_serves_nobody() {
    let name = MachServiceName::production();
    let xpc::ListenOn::Service(held) = xpc::ListenOn::Service(&name);
    assert_eq!(held, &name);
    let errors = Arc::new(std::sync::Mutex::new(Vec::new()));
    let peers = Arc::new(AtomicUsize::new(0));
    let (e, p) = (Arc::clone(&errors), Arc::clone(&peers));
    let listener = xpc::Listener::start(
        &xpc::ListenOn::Service(&name),
        Some(CString::new("x").unwrap()),
        move |_peer| {
            p.fetch_add(1, Ordering::SeqCst);
        },
        move |kind| e.lock().unwrap().push(kind),
    );
    listener.stop();
    assert_eq!(*errors.lock().unwrap(), vec![XpcErrorKind::Invalid]);
    assert_eq!(peers.load(Ordering::SeqCst), 0);
    assert!(format!("{listener:?}").starts_with("Listener"));
}

#[test]
fn peer_serve_never_calls_its_handler_and_sends_nothing() {
    let called = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&called);
    let conn = xpc::test_peer().serve(move |r, _inbound| {
        r.cancel();
        c.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(called.load(Ordering::SeqCst), 0);
    assert_eq!(conn.send(b"frame"), Err(LinkClosed));
    conn.cancel();
    assert_eq!(conn.send(b"frame"), Err(LinkClosed));
    xpc::test_conn_ref().cancel();
    assert_eq!(
        xpc::check_requirement(&CString::new("anchor apple").unwrap()),
        Err(-1)
    );
}

#[test]
fn pf_platform_runs_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let state = state_file::StateDir::new(tmp.path().join("state"), 0);
    let mut ops = pf::PlatformOps::new(
        tmp.path().join("no-such-pfctl"),
        tmp.path().join("no-such-sysctl"),
        state,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    assert_eq!(ops.resolve("localhost", 443, deadline), Err(ResolveFailed));
    assert_eq!(ops.lan_ifaces(deadline), Vec::new());
    for cmd in [PfCommand::Enable, PfCommand::Load, PfCommand::Flush] {
        assert_eq!(
            ops.pf(cmd, None, deadline).unwrap_err(),
            PfError::Spawn(io::ErrorKind::Unsupported)
        );
    }
    assert_eq!(ops.read_state(), StateRead::DirRefused);
    let token = ocui_core::killswitch::Token::parse_decimal("42").unwrap();
    assert_eq!(
        ops.write_state(&StateRecord::safe(token, None))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Unsupported
    );
    assert_eq!(
        ops.delete_state().unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert_eq!(ops.boot_id(deadline), None);
    let before = Instant::now();
    assert!(ops.now() >= before);
    assert!(format!("{ops:?}").starts_with("PlatformOps"));
    assert!(empty(tmp.path()), "nothing written");
}

#[test]
fn installed_by_refuses_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(installed_by::read(tmp.path(), 0), Err(Refusal::Missing));
    let record = InstalledBy {
        app_path: AppPath::parse("/Applications/OpenConnect UI.app").unwrap(),
        missing_since: None,
    };
    assert_eq!(
        installed_by::write(tmp.path(), 0, &record)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Unsupported
    );
    assert_eq!(
        installed_by::drop_record(tmp.path()).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert!(empty(tmp.path()));
}

#[test]
fn removal_runs_no_step() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("keep"), b"x").unwrap();
    let mut asked = 0;
    let report = removal::remove_files(&RemovalPaths::under(tmp.path()), &mut |_| {
        asked += 1;
        true
    });
    assert_eq!(report, removal::RemovalReport::default());
    assert_eq!(
        (report.left_in_place, report.failed, report.stopped_at),
        (0, 0, None)
    );
    assert_eq!(asked, 0);
    assert_eq!(
        removal::spawn_bootout(&tmp.path().join("launchctl"), "label")
            .unwrap_err()
            .kind(),
        io::ErrorKind::Unsupported
    );
    assert!(tmp.path().join("keep").exists());
}

#[test]
fn copy_install_refuses_and_writes_nothing() {
    let src = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        copy_install::install_copy(src.path(), root.path(), Expect { uid: 0, gid: 0 }),
        Err(copy_install::InstallError::Unsupported)
    );
    assert_eq!(
        copy_install::InstallError::Unsupported.to_string(),
        "not supported on this OS yet"
    );
    assert!(empty(root.path()));
}
