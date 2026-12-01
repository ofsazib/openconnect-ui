//! Tests of `verify` on temp dirs (task 005 T10–T16, rewritten by task 031): the `--version`
//! rule run on a copy that passes the copy check. The copy-check shapes (task 005's pin shapes:
//! missing, symlink, mode, owner, ACL, fifo) moved to `copy_check_tests.rs` (T11–T17); the
//! owner is the test user (the Helper's euid and egid).

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nix::sys::signal::kill;
use nix::unistd::Pid;
use ocui_core::openconnect::copy::CopyReason;
use ocui_test_support::fake::FakeDir;

use super::*;
use crate::platform::copy_check::has_acl;

/// How long the timeout tests' fakes (or the processes they start) hold stdout: far past
/// [`VERSION_DEADLINE`], so a refusal well before it can only come from the deadline.
const HOLD_SECS: u32 = 300;

fn me() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// A `FakeDir` copy whose `bin/openconnect` is a shell script; `<tmp>/marker` is written by a
/// fake that runs.
struct Fixture {
    fake: FakeDir,
}

impl Fixture {
    fn new() -> Self {
        let f = Self {
            fake: FakeDir::new(&["exit=0"]),
        };
        f.write_fake("echo 'OpenConnect version v9.21'");
        f
    }

    fn root(&self) -> &Path {
        self.fake.root()
    }

    fn oc(&self) -> PathBuf {
        self.fake.openconnect()
    }

    fn marker(&self) -> PathBuf {
        self.root().join("marker")
    }

    fn data(&self) -> PathBuf {
        self.root().join("data")
    }

    /// A fake openconnect that writes the marker, then runs `body`; the manifest lists it.
    fn write_fake(&self, body: &str) {
        let text = format!(
            "#!/bin/sh\n/usr/bin/touch '{}'\n{body}\n",
            self.marker().display()
        );
        self.fake.plant("bin/openconnect", text.as_bytes(), 0o755);
        self.fake.rewrite_manifest();
    }

    /// A fake that writes the marker and prints the data file.
    fn fake_printing(&self, bytes: &[u8]) {
        fs::write(self.data(), bytes).unwrap();
        self.write_fake(&format!("/bin/cat '{}'", self.data().display()));
    }

    /// Verifies with [`NO_LOAD_COPY_CHECK`] and [`NO_LOAD_DEADLINE`] in place of the 5 s ones.
    fn verify(&self) -> Result<Verified, VerifyError> {
        verify_in_unhurried(&self.fake.pins(), me())
    }

    /// Verifies with the production [`VERSION_DEADLINE`]; for the timeout tests.
    fn verify_timed(&self) -> Result<Verified, VerifyError> {
        verify_in(&self.fake.pins(), me(), VERSION_DEADLINE)
    }

    fn ran(&self) -> bool {
        self.marker().exists()
    }
}

fn refused(r: Result<Verified, VerifyError>) -> Result<(), VerifyError> {
    r.map(|_| ())
}

#[test]
fn v9_fake_returns_the_handle() {
    let f = Fixture::new();
    let v = f.verify().unwrap();
    assert_eq!(v.version().minor(), 21);
    assert_eq!(v.openconnect(), f.oc());
    assert_eq!(v.vpnc_script(), f.fake.pins().join("etc/vpnc-script"));
    assert_eq!(v.vpnc_wrapper(), f.fake.pins().join("etc/vpnc-wrapper"));
    assert!(f.ran());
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
    // A binary the copy check passes but the OS can't start (its interpreter is missing):
    // `VersionSpawn`.
    let f = Fixture::new();
    f.fake.plant(
        "bin/openconnect",
        b"#!/nonexistent/ocui-test-interp\n",
        0o755,
    );
    f.fake.rewrite_manifest();
    assert!(matches!(
        refused(f.verify()),
        Err(VerifyError::VersionSpawn(_))
    ));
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
    let pid = f.root().join("pid");
    let gpid = f.root().join("gpid");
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
    let gpid = f.root().join("gpid");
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
            "event=\"openconnect_refused\" area=\"version\" reason=\"version_unsupported\""
        ),
        "{text}"
    );
    assert!(
        text.contains("event=\"openconnect_refused\" area=\"file\" reason=\"file_mode\""),
        "{text}"
    );
    assert!(!text.contains("MARKER-out-91"), "{text}");
    let tmp = f.root().to_str().unwrap();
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
            "version",
            "version_spawn",
        ),
        (VerifyError::VersionTimeout, "version", "version_timeout"),
        (VerifyError::VersionExit, "version", "version_exit"),
        (
            VerifyError::VersionUnsupported,
            "version",
            "version_unsupported",
        ),
        (VerifyError::CopyTimeout, "copy", "copy_check_timeout"),
        (
            VerifyError::Copy(CopyReason::ChainOwner),
            "chain",
            "chain_owner",
        ),
        (
            VerifyError::Copy(CopyReason::HashMismatch),
            "file",
            "hash_mismatch",
        ),
        (
            VerifyError::Copy(CopyReason::ManifestMode),
            "manifest",
            "manifest_mode",
        ),
        (VerifyError::Copy(CopyReason::Unlisted), "dir", "unlisted"),
    ];
    for (e, area, label) in rows {
        assert_eq!(e.area(), area, "{e:?}");
        assert_eq!(e.reason(), label, "{e:?}");
    }
    assert_eq!(
        VerifyError::Copy(CopyReason::FileOwner).to_string(),
        "openconnect copy refused: file file_owner"
    );
}

/// The ACL read behind `CopyMeta::acl`: `false` only for a path read with no entry; an entry, a
/// missing path (the read fails) and a symlink's own (empty) ACL are told apart.
#[test]
fn has_acl_reads_the_paths_own_acl() {
    let f = Fixture::new();
    assert!(!has_acl(&f.oc()));
    assert!(!has_acl(&f.fake.pins()));
    let ok = std::process::Command::new("/bin/chmod")
        .args(["+a", "everyone deny write"])
        .arg(f.oc())
        .status()
        .unwrap()
        .success();
    assert!(ok);
    assert!(has_acl(&f.oc()));
    assert!(
        has_acl(&f.root().join("nothing-here")),
        "a read error counts as an ACL"
    );
    let link = f.root().join("link");
    symlink(f.oc(), &link).unwrap();
    assert!(!has_acl(&link));
}

/// The copy check runs before `--version`: a failing copy never runs the binary.
#[test]
fn copy_refusal_runs_nothing() {
    let f = Fixture::new();
    f.fake.flip_byte("etc/vpnc-wrapper");
    assert_eq!(
        refused(f.verify()),
        Err(VerifyError::Copy(CopyReason::HashMismatch))
    );
    assert!(!f.ran());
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
    let dump = f.root().join("env");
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

/// Task 041: `verify_in_unchecked` returns the layout's paths without the copy check (a mode the
/// check refuses passes it), still runs `--version` once, and still refuses a failing
/// `--version`.
#[test]
fn verify_in_unchecked_skips_the_copy_check() {
    let fake = FakeDir::new(&["exit=0"]);
    fs::set_permissions(fake.openconnect(), fs::Permissions::from_mode(0o775)).unwrap();
    assert_eq!(
        refused(verify_in_unhurried(&fake.pins(), me())),
        Err(VerifyError::Copy(CopyReason::FileMode))
    );
    assert_eq!(fake.version_runs(), 0);
    let v = verify_in_unchecked(&fake.pins()).unwrap();
    let want = crate::platform::copy_check::CopyLayout::at(&fake.pins()).paths();
    assert_eq!(v.openconnect(), want.openconnect);
    assert_eq!(v.openconnect(), fake.openconnect());
    assert_eq!(v.vpnc_script(), want.vpnc_script);
    assert_eq!(v.vpnc_wrapper(), want.vpnc_wrapper);
    assert_eq!(fake.version_runs(), 1);
    let f = Fixture::new();
    f.write_fake("exit 3");
    assert_eq!(
        refused(verify_in_unchecked(&f.fake.pins())),
        Err(VerifyError::VersionExit)
    );
}

/// Task 041: the tests' copy-check deadline is the shared budget's, longer than the 5 s
/// production one, and a copy check plus a `--version` run fit in one test wait.
#[test]
fn no_load_copy_check_is_the_budget() {
    use ocui_test_support::budget;
    assert_eq!(NO_LOAD_COPY_CHECK, budget::COPY_CHECK_RUN);
    assert_eq!(NO_LOAD_COPY_CHECK, Duration::from_secs(30));
    assert!(NO_LOAD_COPY_CHECK > COPY_CHECK_DEADLINE);
    assert_eq!(COPY_CHECK_DEADLINE, Duration::from_secs(5));
    assert!(NO_LOAD_COPY_CHECK + NO_LOAD_DEADLINE < budget::TEST_WAIT);
}
