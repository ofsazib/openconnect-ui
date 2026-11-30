//! Tests of `verify_with` on temp dirs (task 005 T10–T16). The tests don't run as root, so the
//! required owner is passed in: the test user's uid for shapes past the owner check, another uid
//! for the owner refusals.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nix::sys::signal::kill;
use nix::unistd::Pid;

use super::*;

/// How long the timeout tests' fakes (or the processes they start) hold stdout: far past
/// [`VERSION_DEADLINE`], so a refusal well before it can only come from the deadline.
const HOLD_SECS: u32 = 300;

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// `<tmp>/pins/` (0755) with `openconnect`, `vpnc-script` and `vpnc-wrapper`; `<tmp>/marker` is
/// written by a fake that runs.
struct Fixture {
    tmp: tempfile::TempDir,
    dir: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("pins");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let f = Self { tmp, dir };
        f.write_fake("echo 'OpenConnect version v9.21'");
        Fixture::write_file(&f.script(), "#!/bin/sh\nexit 0\n", 0o755);
        Fixture::write_file(&f.wrapper(), "#!/bin/sh\nexit 0\n", 0o755);
        f
    }

    fn wrapper(&self) -> PathBuf {
        self.dir.join("vpnc-wrapper")
    }

    fn oc(&self) -> PathBuf {
        self.dir.join("openconnect")
    }

    fn script(&self) -> PathBuf {
        self.dir.join("vpnc-script")
    }

    fn marker(&self) -> PathBuf {
        self.tmp.path().join("marker")
    }

    fn data(&self) -> PathBuf {
        self.tmp.path().join("data")
    }

    fn write_file(path: &Path, body: &str, mode: u32) {
        let _ = fs::remove_file(path);
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// A fake openconnect that writes the marker, then runs `body`.
    fn write_fake(&self, body: &str) {
        let text = format!(
            "#!/bin/sh\n/usr/bin/touch '{}'\n{body}\n",
            self.marker().display()
        );
        Self::write_file(&self.oc(), &text, 0o755);
    }

    /// A fake that writes the marker and prints the data file.
    fn fake_printing(&self, bytes: &[u8]) {
        fs::write(self.data(), bytes).unwrap();
        self.write_fake(&format!("/bin/cat '{}'", self.data().display()));
    }

    fn pins(&self) -> Pins<'_> {
        Pins {
            openconnect: Box::leak(self.oc().into_boxed_path()),
            vpnc_script: Box::leak(self.script().into_boxed_path()),
            vpnc_wrapper: Box::leak(self.wrapper().into_boxed_path()),
        }
    }

    /// Verifies with [`NO_LOAD_DEADLINE`] in place of the 5 s one.
    fn verify_as(&self, root_uid: u32) -> Result<Verified, VerifyError> {
        verify_with(&self.pins(), root_uid, NO_LOAD_DEADLINE)
    }

    fn verify(&self) -> Result<Verified, VerifyError> {
        self.verify_as(me())
    }

    /// Verifies with the production [`VERSION_DEADLINE`]; for the timeout tests.
    fn verify_timed(&self) -> Result<Verified, VerifyError> {
        verify_with(&self.pins(), me(), VERSION_DEADLINE)
    }

    fn ran(&self) -> bool {
        self.marker().exists()
    }
}

fn pin(file: PinnedFile, reason: PinReason) -> Result<(), VerifyError> {
    Err(VerifyError::Pin { file, reason })
}

fn refused(r: Result<Verified, VerifyError>) -> Result<(), VerifyError> {
    r.map(|_| ())
}

#[test]
fn missing_file_is_refused() {
    let f = Fixture::new();
    fs::remove_file(f.oc()).unwrap();
    assert_eq!(
        refused(f.verify()),
        pin(PinnedFile::Openconnect, PinReason::Missing)
    );
    let f = Fixture::new();
    fs::remove_file(f.script()).unwrap();
    assert_eq!(
        refused(f.verify()),
        pin(PinnedFile::VpncScript, PinReason::Missing)
    );
    assert!(!f.ran(), "openconnect ran with the vpnc-script missing");
}

type Plant = fn(&Fixture, &Path);

/// §8b Guard 2 shapes, at each pinned path: the exact refusal, and the fake never ran.
#[test]
fn guard2_shapes_refused_without_running() {
    let other = me() + 1;
    let shapes: [(&str, Plant, u32, PinReason); 7] = [
        (
            "symlink to /bin/sh",
            |_, p| {
                fs::remove_file(p).unwrap();
                symlink("/bin/sh", p).unwrap();
            },
            me(),
            PinReason::Symlink,
        ),
        (
            "symlink to a marker script",
            |f, p| {
                let target = f.tmp.path().join("target");
                fs::copy(f.oc(), &target).unwrap();
                fs::remove_file(p).unwrap();
                symlink(&target, p).unwrap();
            },
            me(),
            PinReason::Symlink,
        ),
        (
            "hard link of a user-owned file",
            |f, p| {
                let src = f.tmp.path().join("user-file");
                fs::copy(f.oc(), &src).unwrap();
                fs::remove_file(p).unwrap();
                fs::hard_link(&src, p).unwrap();
            },
            other,
            PinReason::NotRootOwned,
        ),
        (
            "mode 0775",
            |_, p| fs::set_permissions(p, fs::Permissions::from_mode(0o775)).unwrap(),
            me(),
            PinReason::Writable,
        ),
        (
            "mode 0757",
            |_, p| fs::set_permissions(p, fs::Permissions::from_mode(0o757)).unwrap(),
            me(),
            PinReason::Writable,
        ),
        (
            "parent 0777",
            |f, _| fs::set_permissions(&f.dir, fs::Permissions::from_mode(0o777)).unwrap(),
            me(),
            PinReason::ParentWritable,
        ),
        (
            "a directory",
            |_, p| {
                fs::remove_file(p).unwrap();
                fs::create_dir(p).unwrap();
            },
            me(),
            PinReason::NotRegular,
        ),
    ];
    for which in [
        PinnedFile::Openconnect,
        PinnedFile::VpncScript,
        PinnedFile::VpncWrapper,
    ] {
        for (name, plant, root_uid, reason) in shapes {
            let f = Fixture::new();
            let path = match which {
                PinnedFile::Openconnect => f.oc(),
                PinnedFile::VpncScript => f.script(),
                PinnedFile::VpncWrapper => f.wrapper(),
            };
            plant(&f, &path);
            // The openconnect file is checked first: the shared parent, and (with another owner
            // required) the openconnect file's own owner, are reported against it. The
            // vpnc-script's own owner refusal is in `vpnc_script_owner_refused`.
            let want_file = if reason == PinReason::ParentWritable || root_uid == other {
                PinnedFile::Openconnect
            } else {
                which
            };
            assert_eq!(
                refused(f.verify_as(root_uid)),
                pin(want_file, reason),
                "{name} at {which}"
            );
            assert!(!f.ran(), "{name} at {which}: the fake ran");
        }
    }
}

/// With the openconnect copy passing, a refused vpnc-script is reported as `vpnc_script`. A
/// vpnc-script owned by another uid next to an openconnect copy the required uid owns needs root
/// to plant; the owner row is in the pure rule's table (`ocui_core::openconnect::pin`).
#[test]
fn vpnc_script_refusal_is_reported_against_it() {
    let f = Fixture::new();
    fs::set_permissions(f.script(), fs::Permissions::from_mode(0o775)).unwrap();
    assert_eq!(
        refused(f.verify()),
        pin(PinnedFile::VpncScript, PinReason::Writable)
    );
    assert!(!f.ran());
}

/// Kinds the rule has no pass branch for: a fifo and a socket.
#[test]
fn fifo_and_socket_are_not_regular() {
    let f = Fixture::new();
    fs::remove_file(f.oc()).unwrap();
    nix::unistd::mkfifo(&f.oc(), nix::sys::stat::Mode::from_bits_truncate(0o644)).unwrap();
    assert_eq!(
        refused(f.verify()),
        pin(PinnedFile::Openconnect, PinReason::NotRegular)
    );
    // A socket path must fit sun_path: bind in a short dir that stands in as the pins dir.
    let short = tempfile::tempdir_in("/tmp").unwrap();
    fs::set_permissions(short.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let sock = short.path().join("s");
    let _l = UnixListener::bind(&sock).unwrap();
    let pins = Pins {
        openconnect: &sock,
        vpnc_script: &f.script(),
        vpnc_wrapper: &f.wrapper(),
    };
    assert_eq!(
        refused(verify_with(&pins, me(), NO_LOAD_DEADLINE)),
        pin(PinnedFile::Openconnect, PinReason::NotRegular)
    );
    assert!(!f.ran());
}

#[test]
fn v9_fake_returns_the_handle() {
    let f = Fixture::new();
    let v = f.verify().unwrap();
    assert_eq!(v.version().minor(), 21);
    assert_eq!(v.openconnect(), f.oc());
    assert_eq!(v.vpnc_script(), f.script());
    assert_eq!(v.vpnc_wrapper(), f.wrapper());
    assert!(f.ran());
}

/// T15 (task 025, AC7, §8b Guard 2): with the openconnect copy and the vpnc-script passing, each
/// refused vpnc-wrapper shape is reported as `vpnc_wrapper` and nothing runs. A wrapper owned by
/// another uid next to an openconnect copy the required uid owns needs root to plant; that row
/// is the pure rule's `NotRootOwned` row (`ocui_core::openconnect::pin`), which `check_file`
/// applies to the wrapper unchanged.
#[test]
fn refused_wrapper_shapes_run_nothing() {
    type Plant = fn(&Fixture);
    let rows: [(&str, Plant, PinReason); 6] = [
        (
            "missing",
            |f| fs::remove_file(f.wrapper()).unwrap(),
            PinReason::Missing,
        ),
        (
            "symlink to a user file",
            |f| {
                let target = f.tmp.path().join("evil-wrapper");
                Fixture::write_file(&target, "#!/bin/sh\nexit 0\n", 0o755);
                fs::remove_file(f.wrapper()).unwrap();
                symlink(&target, f.wrapper()).unwrap();
            },
            PinReason::Symlink,
        ),
        (
            "mode 0775",
            |f| fs::set_permissions(f.wrapper(), fs::Permissions::from_mode(0o775)).unwrap(),
            PinReason::Writable,
        ),
        (
            "mode 0757",
            |f| fs::set_permissions(f.wrapper(), fs::Permissions::from_mode(0o757)).unwrap(),
            PinReason::Writable,
        ),
        (
            "an ACL entry",
            |f| add_acl(&f.wrapper(), "everyone allow write"),
            PinReason::Acl,
        ),
        (
            "a directory",
            |f| {
                fs::remove_file(f.wrapper()).unwrap();
                fs::create_dir(f.wrapper()).unwrap();
            },
            PinReason::NotRegular,
        ),
    ];
    for (name, plant, reason) in rows {
        let f = Fixture::new();
        plant(&f);
        assert_eq!(
            refused(f.verify()),
            pin(PinnedFile::VpncWrapper, reason),
            "{name}"
        );
        assert!(!f.ran(), "{name}: the fake ran");
    }
}

fn line_of(len: usize) -> Vec<u8> {
    let mut v = b"OpenConnect version v9.21 ".to_vec();
    v.resize(len, b'x');
    v
}

#[test]
fn bad_versions_refused() {
    let unsupported = Err(VerifyError::VersionUnsupported);
    for out in [
        &b"OpenConnect version v8.20\n"[..],
        b"OpenConnect version v10.0\n",
        b"",
        b"OpenConnect version v9 21\n",
    ] {
        let f = Fixture::new();
        f.fake_printing(out);
        assert_eq!(
            refused(f.verify()),
            unsupported,
            "{}",
            String::from_utf8_lossy(out)
        );
        assert!(f.ran());
    }
    let f = Fixture::new();
    f.write_fake("echo 'OpenConnect version v9.21'; exit 3");
    assert_eq!(refused(f.verify()), Err(VerifyError::VersionExit));
    let f = Fixture::new();
    f.write_fake("kill -9 $$");
    assert_eq!(refused(f.verify()), Err(VerifyError::VersionExit));
    let f = Fixture::new();
    fs::set_permissions(f.oc(), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        refused(f.verify()),
        Err(VerifyError::VersionSpawn(io::ErrorKind::PermissionDenied))
    );
    assert!(!f.ran());
}

/// F2: output past 4096 bytes is drained, never decides the result, and never blocks the child
/// (a blocked child would end in `VersionTimeout`, which no row expects). No wall-clock bound:
/// the result shows it.
#[test]
fn flood_and_first_line_boundaries() {
    let ok = |f: &Fixture| f.verify().map(|v| v.version().minor());
    let mut tail = b"OpenConnect version v9.21\n".to_vec();
    tail.resize(1 << 20, b'x');
    let mut l4095 = line_of(4095);
    l4095.push(b'\n');
    let mut l4096n = line_of(4096);
    l4096n.push(b'\n');
    let rows: [(&str, Vec<u8>, Result<u16, VerifyError>); 6] = [
        ("v9.21 + 1 MiB tail", tail, Ok(21)),
        (
            "8 KiB, no newline",
            vec![b'x'; 8192],
            Err(VerifyError::VersionUnsupported),
        ),
        ("4095-byte line + newline", l4095, Ok(21)),
        ("4096 bytes, no newline, EOF", line_of(4096), Ok(21)),
        (
            "4096-byte line + newline",
            l4096n,
            Err(VerifyError::VersionUnsupported),
        ),
        (
            "4097 bytes, no newline",
            line_of(4097),
            Err(VerifyError::VersionUnsupported),
        ),
    ];
    for (name, bytes, want) in rows {
        let f = Fixture::new();
        f.fake_printing(&bytes);
        assert_eq!(ok(&f), want, "{name}");
    }
    let f = Fixture::new();
    f.write_fake("echo 'OpenConnect version v9.21'; /usr/bin/head -c 1048576 /dev/zero >&2");
    assert_eq!(ok(&f), Ok(21), "stderr flood");
}

fn gone(pid: i32) -> bool {
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if kill(Pid::from_raw(pid), None).is_err() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

/// A `--version` whose child sleeps [`HOLD_SECS`] holding stdout is refused at the 5 s deadline,
/// and both processes are killed. The upper bound only has to tell the deadline from the
/// [`HOLD_SECS`] sleep, so it leaves room for a loaded host. A race test: never a flake.
#[test]
fn slow_version_times_out_and_is_killed() {
    let f = Fixture::new();
    let pid = f.tmp.path().join("pid");
    let gpid = f.tmp.path().join("gpid");
    f.write_fake(&format!(
        "echo $$ > '{}'; /bin/sleep {HOLD_SECS} & echo $! > '{}'; wait",
        pid.display(),
        gpid.display()
    ));
    let start = Instant::now();
    assert_eq!(refused(f.verify_timed()), Err(VerifyError::VersionTimeout));
    let took = start.elapsed();
    assert!(took >= Duration::from_secs(5), "{took:?}");
    assert!(took < Duration::from_secs(30), "{took:?}");
    for p in [pid, gpid] {
        let n: i32 = fs::read_to_string(&p).unwrap().trim().parse().unwrap();
        assert!(gone(n), "pid {n} from {} still runs", p.display());
    }
}

/// An exited `--version` whose child keeps stdout open for [`HOLD_SECS`] is refused at the
/// deadline too.
#[test]
fn exited_parent_with_a_child_holding_stdout_times_out() {
    let f = Fixture::new();
    let gpid = f.tmp.path().join("gpid");
    f.write_fake(&format!(
        "echo 'OpenConnect version v9.21'; /bin/sleep {HOLD_SECS} & echo $! > '{}'; exit 0",
        gpid.display()
    ));
    let start = Instant::now();
    assert_eq!(refused(f.verify_timed()), Err(VerifyError::VersionTimeout));
    let took = start.elapsed();
    assert!(took >= VERSION_DEADLINE, "{took:?}");
    assert!(took < Duration::from_secs(30), "{took:?}");
    let n: i32 = fs::read_to_string(&gpid).unwrap().trim().parse().unwrap();
    assert!(gone(n), "grandchild {n} still runs");
}

#[test]
fn refusal_logs_reason_not_contents() {
    let logs = ocui_test_support::capture_logs();
    let f = Fixture::new();
    f.fake_printing(b"OpenConnect version v8.20 MARKER-out-91\n");
    let err = f.verify().unwrap_err();
    assert!(!err.to_string().contains("MARKER-out-91"));
    let g = Fixture::new();
    fs::set_permissions(g.oc(), fs::Permissions::from_mode(0o775)).unwrap();
    let err2 = g.verify().unwrap_err();
    let text = logs.text();
    assert!(
        text.contains(
            "event=\"openconnect_refused\" file=\"openconnect\" reason=\"version_unsupported\""
        ),
        "{text}"
    );
    assert!(text.contains("reason=\"writable\""), "{text}");
    assert!(!text.contains("MARKER-out-91"), "{text}");
    let tmp = f.tmp.path().to_str().unwrap();
    assert!(!text.contains(tmp), "{text}");
    for e in [err, err2] {
        let shown = e.to_string();
        assert!(!shown.contains('/'), "{shown}");
    }
}

#[test]
fn reason_labels() {
    let rows = [
        (
            VerifyError::VersionSpawn(io::ErrorKind::NotFound),
            "version_spawn",
        ),
        (VerifyError::VersionTimeout, "version_timeout"),
        (VerifyError::VersionExit, "version_exit"),
        (VerifyError::VersionUnsupported, "version_unsupported"),
        (
            VerifyError::Pin {
                file: PinnedFile::VpncScript,
                reason: PinReason::ParentNotRootOwned,
            },
            "parent_not_root_owned",
        ),
    ];
    for (e, label) in rows {
        assert_eq!(e.reason(), label);
    }
    let e = VerifyError::Pin {
        file: PinnedFile::VpncScript,
        reason: PinReason::Writable,
    };
    assert_eq!(e.file(), PinnedFile::VpncScript);
    assert_eq!(e.to_string(), "pinned vpnc_script refused: writable");
    assert_eq!(VerifyError::VersionTimeout.file(), PinnedFile::Openconnect);
}

/// The production entry point checks the pinned paths: on a host without the root-owned copies
/// (every test host) it is refused before anything runs.
#[test]
fn production_verify_reads_the_pinned_paths() {
    let installed = Path::new(paths::OPENCONNECT).exists();
    let r = verify();
    if !installed {
        assert_eq!(refused(r), pin(PinnedFile::Openconnect, PinReason::Missing));
    }
}

/// Adds one ACL entry (`chmod +a`) to `path`; the test user owns it, so no root is needed.
fn add_acl(path: &Path, entry: &str) {
    let ok = std::process::Command::new("/bin/chmod")
        .args(["+a", entry])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "chmod +a {entry:?} {}", path.display());
}

/// Plants a shape in a fresh fixture and returns the openconnect and vpnc-script paths to check.
type Shape = fn(&Fixture) -> (PathBuf, PathBuf);

/// F1 (round 2): "writable by a non-root user, encoded outside the mode bits". Every extended ACL
/// entry on either pinned file or on the parent is refused, whatever it allows or denies; the
/// sibling shapes of the class (mode bits, a symlinked parent) stay refused; none of them runs.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one table row per shape of the class"
)]
fn acl_and_sibling_shapes_refused_without_running() {
    use PinReason::{Acl, ParentAcl, ParentNotDirectory, ParentWritable, Writable};
    use PinnedFile::{Openconnect, VpncScript};
    let both = |f: &Fixture| (f.oc(), f.script());
    let rows: [(&str, Shape, PinnedFile, PinReason); 15] = [
        (
            "openconnect: everyone allow write",
            |f| {
                add_acl(&f.oc(), "everyone allow write");
                (f.oc(), f.script())
            },
            Openconnect,
            Acl,
        ),
        (
            "openconnect: everyone allow append",
            |f| {
                add_acl(&f.oc(), "everyone allow append");
                (f.oc(), f.script())
            },
            Openconnect,
            Acl,
        ),
        (
            "openconnect: group staff allow write",
            |f| {
                add_acl(&f.oc(), "group:staff allow write");
                (f.oc(), f.script())
            },
            Openconnect,
            Acl,
        ),
        (
            "openconnect: a deny-only entry (grants nothing)",
            |f| {
                add_acl(&f.oc(), "everyone deny write");
                (f.oc(), f.script())
            },
            Openconnect,
            Acl,
        ),
        (
            "openconnect: an allow read entry (grants no write)",
            |f| {
                add_acl(&f.oc(), "everyone allow read");
                (f.oc(), f.script())
            },
            Openconnect,
            Acl,
        ),
        (
            "vpnc-script: everyone allow write",
            |f| {
                add_acl(&f.script(), "everyone allow write");
                (f.oc(), f.script())
            },
            VpncScript,
            Acl,
        ),
        (
            "vpnc-script: a deny-only entry",
            |f| {
                add_acl(&f.script(), "everyone deny write");
                (f.oc(), f.script())
            },
            VpncScript,
            Acl,
        ),
        (
            "parent: everyone allow add_file,delete_child",
            |f| {
                add_acl(&f.dir, "everyone allow add_file,delete_child");
                (f.oc(), f.script())
            },
            Openconnect,
            ParentAcl,
        ),
        (
            "parent: a deny-only entry",
            |f| {
                add_acl(&f.dir, "everyone deny add_file");
                (f.oc(), f.script())
            },
            Openconnect,
            ParentAcl,
        ),
        (
            "inherited: parent file_inherit, files written after it",
            |f| {
                add_acl(&f.dir, "everyone allow write,append,file_inherit");
                f.write_fake("echo 'OpenConnect version v9.21'");
                Fixture::write_file(&f.script(), "#!/bin/sh\nexit 0\n", 0o755);
                (f.oc(), f.script())
            },
            Openconnect,
            Acl,
        ),
        (
            "mode 0775",
            |f| {
                fs::set_permissions(f.oc(), fs::Permissions::from_mode(0o775)).unwrap();
                (f.oc(), f.script())
            },
            Openconnect,
            Writable,
        ),
        (
            "mode 0757",
            |f| {
                fs::set_permissions(f.script(), fs::Permissions::from_mode(0o757)).unwrap();
                (f.oc(), f.script())
            },
            VpncScript,
            Writable,
        ),
        (
            "parent 0775",
            |f| {
                fs::set_permissions(&f.dir, fs::Permissions::from_mode(0o775)).unwrap();
                (f.oc(), f.script())
            },
            Openconnect,
            ParentWritable,
        ),
        (
            "parent reached through a symlinked dir",
            |f| {
                let link = f.tmp.path().join("link");
                symlink(&f.dir, &link).unwrap();
                (link.join("openconnect"), link.join("vpnc-script"))
            },
            Openconnect,
            ParentNotDirectory,
        ),
        (
            "vpnc-script parent through a symlinked dir",
            |f| {
                let link = f.tmp.path().join("link");
                symlink(&f.dir, &link).unwrap();
                (f.oc(), link.join("vpnc-script"))
            },
            VpncScript,
            ParentNotDirectory,
        ),
    ];
    for (name, shape, file, reason) in rows {
        let f = Fixture::new();
        assert_eq!(
            refused(f.verify()),
            Ok(()),
            "{name}: the fixture passes before the shape"
        );
        fs::remove_file(f.marker()).unwrap();
        let (oc, script) = shape(&f);
        let wrapper = f.wrapper();
        let pins = Pins {
            openconnect: &oc,
            vpnc_script: &script,
            vpnc_wrapper: &wrapper,
        };
        assert_eq!(
            refused(verify_with(&pins, me(), NO_LOAD_DEADLINE)),
            pin(file, reason),
            "{name}"
        );
        assert!(!f.ran(), "{name}: the fake ran");
    }
    // The pass side of the ACL boundary: the same entries removed (`chmod -N`) → verified.
    let f = Fixture::new();
    for p in [f.oc(), f.script(), f.dir.clone()] {
        add_acl(&p, "everyone allow write");
        let ok = std::process::Command::new("/bin/chmod")
            .arg("-N")
            .arg(&p)
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }
    let (oc, script) = both(&f);
    let wrapper = f.wrapper();
    let pins = Pins {
        openconnect: &oc,
        vpnc_script: &script,
        vpnc_wrapper: &wrapper,
    };
    assert_eq!(
        verify_with(&pins, me(), NO_LOAD_DEADLINE).map(|v| v.version().minor()),
        Ok(21)
    );
}

/// The ACL read behind `FileMeta::acl`: `false` only for a path read with no entry; an entry,
/// a missing path (the read fails) and a symlink's own (empty) ACL are told apart.
#[test]
fn has_acl_reads_the_paths_own_acl() {
    let f = Fixture::new();
    assert!(!has_acl(&f.oc()));
    assert!(!has_acl(&f.dir));
    add_acl(&f.oc(), "everyone deny write");
    assert!(has_acl(&f.oc()));
    assert!(
        has_acl(&f.tmp.path().join("nothing-here")),
        "a read error counts as an ACL"
    );
    // A symlink to a file with an ACL: its own ACL is read, not the target's.
    let link = f.tmp.path().join("link");
    symlink(f.oc(), &link).unwrap();
    assert!(!has_acl(&link));
}

/// N4 (round 2): the `--version` child gets an empty environment plus `PATH=/usr/bin:/bin`. The
/// fake dumps its environment; the names `/bin/sh` itself sets (`PWD`, `SHLVL`, `OLDPWD`, `_`) are
/// the only others allowed, and a variable the test process has (`CARGO_MANIFEST_DIR`, set by
/// the test runner) is absent.
#[test]
fn version_child_gets_a_cleared_environment() {
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
        "the parent has a variable to leak"
    );
    let f = Fixture::new();
    let dump = f.tmp.path().join("env");
    f.write_fake(&format!(
        "/usr/bin/env > '{}'; echo 'OpenConnect version v9.21'",
        dump.display()
    ));
    assert_eq!(f.verify().map(|v| v.version().minor()), Ok(21));
    let text = fs::read_to_string(&dump).unwrap();
    let mut path = None;
    for line in text.lines() {
        let (name, value) = line.split_once('=').unwrap_or((line, ""));
        match name {
            "PATH" => path = Some(value.to_owned()),
            "PWD" | "SHLVL" | "OLDPWD" | "_" => {}
            other => panic!("unexpected variable {other} in {text}"),
        }
    }
    assert_eq!(path.as_deref(), Some("/usr/bin:/bin"), "{text}");
}
