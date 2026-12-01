//! Tests of the copy check (task 031: T11–T21, T23). Real files (a `FakeDir` copy owned by the
//! test user) for hashes, symlinks, listings, modes and ACLs; a fake `CopyFs` over the real one
//! for owners a non-root test can't create (it reports the test user as root), kinds, stalls and
//! races.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::time::Instant;

use ocui_core::openconnect::copy::CopyReason as R;
use ocui_test_support::fake::FakeDir;

use super::*;
use crate::platform::openconnect::{VerifyError, verify_in_unhurried};

fn me() -> Expect {
    Expect {
        uid: nix::unistd::geteuid().as_raw(),
        gid: nix::unistd::getegid().as_raw(),
    }
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Adds one ACL entry (`chmod +a`); the test user owns the path, so no root is needed.
fn add_acl(path: &Path, entry: &str) {
    let ok = std::process::Command::new("/bin/chmod")
        .args(["+a", entry])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "chmod +a {entry:?} {}", path.display());
}

/// A `FakeDir` copy with one planted dylib (`lib/x.dylib`, 0644) listed in the manifest.
fn copy_with_lib() -> FakeDir {
    let f = FakeDir::new(&["exit=0"]);
    f.plant("lib/x.dylib", b"dylib bytes\n", 0o644);
    f.rewrite_manifest();
    f
}

fn check(f: &FakeDir) -> Result<CopyPaths, CopyReason> {
    check_copy(&RealFs, &CopyLayout::at(&f.pins()), me())
}

type Edit = Arc<dyn Fn(&mut CopyMeta) + Send + Sync>;

/// A gate the fake's `open_file_at` waits on (for one file name) until opened.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut g = self.open.lock().unwrap();
        while !*g {
            g = self.cv.wait(g).unwrap();
        }
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

/// The real filesystem with edits: `as_root` reports the test user's uid and egid as 0 (so
/// `Expect::ROOT` passes the user's files), except for the paths in `keep_owner`; `edits` change
/// the meta of one path; `gate` blocks `open_file_at` of `gate_name`; `barrier` holds every
/// `open_file_at` of `bin/openconnect`; every opened file path is recorded.
#[derive(Clone, Default)]
struct FakeFs {
    as_root: bool,
    keep_owner: Vec<PathBuf>,
    edits: HashMap<PathBuf, Edit>,
    gate: Option<(Arc<Gate>, &'static str)>,
    barrier: Option<Arc<Barrier>>,
    opened: Arc<Mutex<Vec<PathBuf>>>,
}

impl FakeFs {
    fn edit(mut self, path: PathBuf, f: impl Fn(&mut CopyMeta) + Send + Sync + 'static) -> Self {
        self.edits.insert(path, Arc::new(f));
        self
    }

    fn adjust(&self, path: &Path, mut m: CopyMeta) -> CopyMeta {
        if self.as_root && !self.keep_owner.iter().any(|p| p == path) {
            let e = me();
            if m.uid == e.uid {
                m.uid = 0;
            }
            if m.gid == e.gid {
                m.gid = 0;
            }
        }
        if let Some(f) = self.edits.get(path) {
            f(&mut m);
        }
        m
    }

    fn opened(&self) -> Vec<PathBuf> {
        self.opened.lock().unwrap().clone()
    }
}

impl CopyFs for FakeFs {
    type Dir = RealDir;
    type File = RealFile;

    fn open_anchor(&self, path: &Path) -> io::Result<RealDir> {
        RealFs.open_anchor(path)
    }

    fn open_dir_at(&self, dir: &RealDir, name: &OsStr) -> io::Result<RealDir> {
        RealFs.open_dir_at(dir, name)
    }

    fn open_file_at(&self, dir: &RealDir, name: &OsStr) -> io::Result<RealFile> {
        self.opened.lock().unwrap().push(dir.path.join(name));
        if let Some((gate, n)) = &self.gate
            && name == *n
        {
            gate.wait();
        }
        if let Some(b) = &self.barrier
            && name == "openconnect"
        {
            b.wait();
        }
        RealFs.open_file_at(dir, name)
    }

    fn dir_meta(&self, dir: &RealDir) -> io::Result<CopyMeta> {
        Ok(self.adjust(&dir.path, RealFs.dir_meta(dir)?))
    }

    fn file_meta(&self, file: &RealFile) -> io::Result<CopyMeta> {
        Ok(self.adjust(&file.path, RealFs.file_meta(file)?))
    }

    fn list(&self, dir: &RealDir) -> io::Result<Vec<OsString>> {
        RealFs.list(dir)
    }

    fn read(&self, file: &mut RealFile, buf: &mut [u8]) -> io::Result<usize> {
        RealFs.read(file, buf)
    }
}

fn root_view() -> FakeFs {
    FakeFs {
        as_root: true,
        ..FakeFs::default()
    }
}

fn check_fake(fs: &FakeFs, f: &FakeDir) -> Result<CopyPaths, CopyReason> {
    check_copy(fs, &CopyLayout::at(&f.pins()), Expect::ROOT)
}

/// The happy path: an intact copy passes with its three paths, as the test user and through the
/// root view; `verify_in` runs `--version` once.
#[test]
fn intact_copy_passes() {
    let f = copy_with_lib();
    let paths = check(&f).unwrap();
    assert_eq!(paths.openconnect, f.pins().join("bin/openconnect"));
    assert_eq!(paths.vpnc_script, f.pins().join("etc/vpnc-script"));
    assert_eq!(paths.vpnc_wrapper, f.pins().join("etc/vpnc-wrapper"));
    assert_eq!(check_fake(&root_view(), &f), Ok(paths));
    let v = verify_in_unhurried(&f.pins(), me().uid).unwrap();
    assert_eq!(v.openconnect(), f.openconnect());
    assert_eq!(f.version_runs(), 1);
}

/// T11 (AC4, §8b byte flip): a byte flipped in the binary, a dylib, the vpnc-script or the
/// wrapper → `HashMismatch`; through `verify_in` nothing runs.
#[test]
fn flipped_byte_refused() {
    for rel in [
        "bin/openconnect",
        "lib/x.dylib",
        "etc/gnutls-config",
        "etc/vpnc-script",
        "etc/vpnc-wrapper",
    ] {
        let f = copy_with_lib();
        f.flip_byte(rel);
        assert_eq!(check(&f).map(|_| ()), Err(R::HashMismatch), "{rel}");
        assert_eq!(
            verify_in_unhurried(&f.pins(), me().uid).map(|_| ()),
            Err(VerifyError::Copy(R::HashMismatch)),
            "{rel}"
        );
        assert_eq!(f.version_runs(), 0, "{rel}");
        assert!(f.spawned().is_empty(), "{rel}");
    }
}

/// T12 (§8b extra dylib): an entry the layout and manifest don't list → `Unlisted`.
#[test]
fn unlisted_entry_refused() {
    type Plant = fn(&FakeDir);
    let rows: [(&str, Plant); 7] = [
        ("lib/extra.dylib", |f| {
            f.plant("lib/extra.dylib", b"x", 0o644);
        }),
        ("bin/extra", |f| f.plant("bin/extra", b"x", 0o755)),
        ("etc/extra", |f| f.plant("etc/extra", b"x", 0o755)),
        // T7 (task 031.02): a CA file beside the priority file is not in the closed layout.
        ("etc/cert.pem", |f| f.plant("etc/cert.pem", b"x", 0o644)),
        ("root extra", |f| f.plant("extra", b"x", 0o644)),
        ("lib/sub/", |f| {
            fs::create_dir(f.pins().join("lib/sub")).unwrap();
        }),
        ("lib/.hidden", |f| f.plant("lib/.hidden", b"x", 0o644)),
    ];
    for (name, plant) in rows {
        let f = copy_with_lib();
        plant(&f);
        assert_eq!(check(&f).map(|_| ()), Err(R::Unlisted), "{name}");
        assert_eq!(
            R::Unlisted.area(),
            ocui_core::openconnect::copy::CopyArea::Dir
        );
        assert_eq!(
            verify_in_unhurried(&f.pins(), me().uid).map(|_| ()),
            Err(VerifyError::Copy(R::Unlisted)),
            "{name}"
        );
        assert_eq!(f.version_runs(), 0, "{name}");
    }
}

/// T13 (§8b missing): each listed file missing → `FileMissing`.
#[test]
fn listed_file_missing_refused() {
    for rel in [
        "bin/openconnect",
        "lib/x.dylib",
        "etc/gnutls-config",
        "etc/vpnc-script",
        "etc/vpnc-wrapper",
    ] {
        let f = copy_with_lib();
        fs::remove_file(f.pins().join(rel)).unwrap();
        assert_eq!(check(&f).map(|_| ()), Err(R::FileMissing), "{rel}");
    }
    // T7 / P7 (task 031.02): a pre-031.02 copy (no `etc/gnutls-config`, manifest without it)
    // is refused before anything runs.
    let f = copy_with_lib();
    fs::remove_file(f.pins().join("etc/gnutls-config")).unwrap();
    f.rewrite_manifest();
    assert_eq!(check(&f).map(|_| ()), Err(R::ManifestMalformed));
    assert_eq!(
        verify_in_unhurried(&f.pins(), me().uid).map(|_| ()),
        Err(VerifyError::Copy(R::ManifestMalformed))
    );
    assert_eq!(f.version_runs(), 0);
    let f = copy_with_lib();
    fs::remove_file(f.manifest()).unwrap();
    assert_eq!(check(&f).map(|_| ()), Err(R::ManifestOpen));
    let f = copy_with_lib();
    fs::remove_dir_all(f.pins().join("lib")).unwrap();
    assert_eq!(check(&f).map(|_| ()), Err(R::DirOpen));
}

/// T14 (§8b symlink): a file replaced by a symlink to a root-owned file and to a user file with
/// the same bytes (whose hash would match if followed) → `FileSymlink`; `lib` a symlink →
/// `DirOpen`; the manifest a symlink → `ManifestOpen`; the copy root a symlink → `ChainOpen`.
#[test]
fn symlink_shapes_refused() {
    let f = copy_with_lib();
    let oc = f.openconnect();
    fs::remove_file(&oc).unwrap();
    symlink("/usr/bin/true", &oc).unwrap();
    assert_eq!(
        check(&f).map(|_| ()),
        Err(R::FileSymlink),
        "to /usr/bin/true"
    );

    let f = copy_with_lib();
    let same = f.root().join("same.dylib");
    fs::copy(f.pins().join("lib/x.dylib"), &same).unwrap();
    fs::remove_file(f.pins().join("lib/x.dylib")).unwrap();
    symlink(&same, f.pins().join("lib/x.dylib")).unwrap();
    assert_eq!(
        check(&f).map(|_| ()),
        Err(R::FileSymlink),
        "to identical bytes"
    );

    let f = copy_with_lib();
    let real_lib = f.root().join("real-lib");
    fs::rename(f.pins().join("lib"), &real_lib).unwrap();
    symlink(&real_lib, f.pins().join("lib")).unwrap();
    assert_eq!(check(&f).map(|_| ()), Err(R::DirOpen), "lib symlink");

    let f = copy_with_lib();
    let real_m = f.root().join("real-manifest");
    fs::rename(f.manifest(), &real_m).unwrap();
    symlink(&real_m, f.manifest()).unwrap();
    assert_eq!(
        check(&f).map(|_| ()),
        Err(R::ManifestOpen),
        "manifest symlink"
    );

    let f = copy_with_lib();
    let link = f.root().join("link");
    symlink(f.pins(), &link).unwrap();
    assert_eq!(
        check_copy(&RealFs, &CopyLayout::at(&link), me()).map(|_| ()),
        Err(R::ChainOpen),
        "root symlink"
    );
}

/// T15 (§8b owner / writable), real files: mode bits, links and ACLs.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per shape")]
fn mode_link_and_acl_shapes_refused() {
    type Shape = fn(&FakeDir);
    let rows: Vec<(&str, Shape, CopyReason)> = vec![
        ("file 0775", |f| chmod(&f.openconnect(), 0o775), R::FileMode),
        ("file 0757", |f| chmod(&f.openconnect(), 0o757), R::FileMode),
        (
            "file 04755",
            |f| chmod(&f.openconnect(), 0o4755),
            R::FileMode,
        ),
        (
            "lib 0755",
            |f| chmod(&f.pins().join("lib/x.dylib"), 0o755),
            R::FileMode,
        ),
        (
            "gnutls-config 0755 (T7, task 031.02)",
            |f| chmod(&f.pins().join("etc/gnutls-config"), 0o755),
            R::FileMode,
        ),
        (
            "script 0700",
            |f| chmod(&f.pins().join("etc/vpnc-script"), 0o700),
            R::FileMode,
        ),
        (
            "nlink 2",
            |f| fs::hard_link(f.openconnect(), f.root().join("second-link")).unwrap(),
            R::FileLinks,
        ),
        (
            "file ACL",
            |f| add_acl(&f.openconnect(), "everyone deny delete"),
            R::FileAcl,
        ),
        ("root 0775", |f| chmod(&f.pins(), 0o775), R::ChainWritable),
        ("root 0757", |f| chmod(&f.pins(), 0o757), R::ChainWritable),
        (
            "root ACL",
            |f| add_acl(&f.pins(), "everyone deny delete"),
            R::ChainAcl,
        ),
        (
            "bin 0777",
            |f| chmod(&f.pins().join("bin"), 0o777),
            R::DirWritable,
        ),
        (
            "lib 0775",
            |f| chmod(&f.pins().join("lib"), 0o775),
            R::DirWritable,
        ),
        (
            "etc ACL",
            |f| add_acl(&f.pins().join("etc"), "group:staff allow add_file"),
            R::DirAcl,
        ),
        (
            "manifest 0664",
            |f| chmod(&f.manifest(), 0o664),
            R::ManifestMode,
        ),
        (
            "manifest 0646",
            |f| chmod(&f.manifest(), 0o646),
            R::ManifestMode,
        ),
        (
            "manifest 0600",
            |f| chmod(&f.manifest(), 0o600),
            R::ManifestMode,
        ),
        (
            "manifest 0755",
            |f| chmod(&f.manifest(), 0o755),
            R::ManifestMode,
        ),
        (
            "manifest nlink 2",
            |f| fs::hard_link(f.manifest(), f.root().join("m2")).unwrap(),
            R::ManifestLinks,
        ),
        (
            "manifest ACL",
            |f| add_acl(&f.manifest(), "everyone deny delete"),
            R::ManifestAcl,
        ),
        (
            "FIFO listed as a dylib",
            |f| {
                fs::remove_file(f.pins().join("lib/x.dylib")).unwrap();
                nix::unistd::mkfifo(&f.pins().join("lib/x.dylib"), nix::sys::stat::Mode::S_IRWXU)
                    .unwrap();
            },
            R::FileKind,
        ),
        (
            "directory listed as a dylib",
            |f| {
                fs::remove_file(f.pins().join("lib/x.dylib")).unwrap();
                fs::create_dir(f.pins().join("lib/x.dylib")).unwrap();
            },
            R::FileKind,
        ),
        (
            "manifest edited to a malformed line",
            |f| {
                let mut t = fs::read_to_string(f.manifest()).unwrap();
                t.push_str("zz  lib/x.dylib\n");
                fs::write(f.manifest(), t).unwrap();
            },
            R::ManifestMalformed,
        ),
    ];
    for (name, shape, want) in rows {
        let f = copy_with_lib();
        shape(&f);
        let start = Instant::now();
        assert_eq!(check(&f).map(|_| ()), Err(want), "{name}");
        assert!(start.elapsed() < Duration::from_secs(5), "{name}: no hang");
        assert_eq!(
            verify_in_unhurried(&f.pins(), me().uid).map(|_| ()),
            Err(VerifyError::Copy(want)),
            "{name}"
        );
        assert_eq!(f.version_runs(), 0, "{name}");
    }
}

/// T15 (§8b owner), through the root view: an entry still owned by the user (uid, gid) is
/// refused against root:wheel; so is a user-owned manifest edited to match a planted dylib.
#[test]
fn ownership_shapes_refused() {
    let f = copy_with_lib();
    let p = f.pins();
    let user = |path: PathBuf| FakeFs {
        keep_owner: vec![path],
        ..root_view()
    };
    let rows: Vec<(&str, FakeFs, CopyReason)> = vec![
        (
            "file uid+gid of the user",
            user(p.join("bin/openconnect")),
            R::FileOwner,
        ),
        (
            "file gid 20",
            root_view().edit(p.join("lib/x.dylib"), |m| m.gid = 20),
            R::FileOwner,
        ),
        (
            "file uid 501",
            root_view().edit(p.join("etc/vpnc-wrapper"), |m| m.uid = 501),
            R::FileOwner,
        ),
        ("chain dir uid of the user", user(p.clone()), R::ChainOwner),
        ("bin uid of the user", user(p.join("bin")), R::DirOwner),
        (
            "manifest uid of the user",
            user(p.join(MANIFEST_NAME)),
            R::ManifestOwner,
        ),
        (
            "manifest gid only",
            root_view().edit(p.join(MANIFEST_NAME), |m| m.gid = 20),
            R::ManifestOwner,
        ),
        (
            "file nlink 2 (fake)",
            root_view().edit(p.join("bin/openconnect"), |m| m.nlink = 2),
            R::FileLinks,
        ),
        (
            "file over 64 MiB (fake size)",
            root_view().edit(p.join("lib/x.dylib"), |m| {
                m.size = ocui_core::openconnect::copy::MAX_COPY_FILE + 1;
            }),
            R::FileSize,
        ),
    ];
    for (name, fs, want) in rows {
        assert_eq!(check_fake(&fs, &f).map(|_| ()), Err(want), "{name}");
    }
    // A user-owned manifest rewritten to list a planted dylib: refused on its owner first.
    let g = copy_with_lib();
    g.plant("lib/evil.dylib", b"planted", 0o644);
    g.rewrite_manifest();
    let fs = FakeFs {
        keep_owner: vec![g.manifest()],
        ..root_view()
    };
    assert_eq!(check_fake(&fs, &g).map(|_| ()), Err(R::ManifestOwner));
    assert!(!fs.opened().iter().any(|o| o.ends_with("evil.dylib")));
    // Size at the cap passes (fake size).
    let at = root_view().edit(p.join("lib/x.dylib"), |m| {
        m.size = ocui_core::openconnect::copy::MAX_COPY_FILE;
    });
    assert!(check_fake(&at, &f).is_ok());
}

/// T16 (_Guards_ rule 5): kinds and names no detector knows are refused by the default branch:
/// a kind `Other` for `bin/openconnect` (the fake's "door") → `FileKind` (`check_file_meta`'s
/// `_ =>` arm); a test-defined name → `Unlisted`.
#[test]
fn unknown_constructs_refused() {
    let f = copy_with_lib();
    let door = root_view().edit(f.openconnect(), |m| m.kind = FileKind::Other);
    assert_eq!(check_fake(&door, &f).map(|_| ()), Err(R::FileKind));
    let dir_kind = root_view().edit(f.pins().join("lib"), |m| m.kind = FileKind::Other);
    assert_eq!(check_fake(&dir_kind, &f).map(|_| ()), Err(R::DirKind));
    let chain_kind = root_view().edit(f.pins(), |m| m.kind = FileKind::Symlink);
    assert_eq!(check_fake(&chain_kind, &f).map(|_| ()), Err(R::ChainKind));
    let m_kind = root_view().edit(f.manifest(), |m| m.kind = FileKind::Directory);
    assert_eq!(check_fake(&m_kind, &f).map(|_| ()), Err(R::ManifestKind));
    f.plant("lib/zz-test-defined.dylib", b"x", 0o644);
    assert_eq!(check(&f).map(|_| ()), Err(R::Unlisted));
}

/// T17 (§8b manifest `..` / absolute): such a manifest is refused before any listed file is
/// opened.
#[test]
fn manifest_path_escape_refused() {
    let hash = "0000000000000000000000000000000000000000000000000000000000000000";
    for bad in [
        "lib/../bin/openconnect",
        "/bin/openconnect",
        "../openconnect",
    ] {
        let f = copy_with_lib();
        let mut t = fs::read_to_string(f.manifest()).unwrap();
        t = format!("{t}{hash}  {bad}\n");
        fs::write(f.manifest(), t).unwrap();
        let fake = root_view();
        assert_eq!(
            check_fake(&fake, &f).map(|_| ()),
            Err(R::ManifestMalformed),
            "{bad}"
        );
        assert_eq!(
            fake.opened(),
            [f.manifest()],
            "{bad}: only the manifest opened"
        );
    }
}

/// T18 (§13 error path): a check stalled in `open_file_at` past the deadline →
/// `CopyCheckTimeout` well before the stall ends, nothing run; the same fake un-gated passes;
/// the production deadline is 5 s.
#[test]
fn check_past_deadline_times_out() {
    static SLOTS: AtomicUsize = AtomicUsize::new(0);
    assert_eq!(
        ocui_core::openconnect::copy::COPY_CHECK_DEADLINE,
        Duration::from_secs(5)
    );
    let f = copy_with_lib();
    let gate = Arc::new(Gate::default());
    let fake = FakeFs {
        gate: Some((Arc::clone(&gate), "openconnect")),
        ..FakeFs::default()
    };
    let layout = CopyLayout::at(&f.pins());
    let start = Instant::now();
    let r = crate::platform::openconnect::verify_with(
        || check_bounded(fake, layout, me(), Duration::from_millis(50), &SLOTS),
        crate::platform::openconnect::NO_LOAD_DEADLINE,
    );
    assert_eq!(r.map(|_| ()), Err(VerifyError::CopyTimeout));
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(f.version_runs(), 0);
    gate.release();
    let open = FakeFs::default();
    assert!(
        check_bounded(
            open,
            CopyLayout::at(&f.pins()),
            me(),
            Duration::from_secs(60),
            &SLOTS
        )
        .is_ok()
    );
}

/// T19 (D11): with 4 checks stalled, a 5th returns `Timeout` without opening anything; once
/// they end, the counter is back at 0 and the next check runs.
#[test]
fn stalled_checks_capped() {
    static SLOTS: AtomicUsize = AtomicUsize::new(0);
    let f = copy_with_lib();
    let gate = Arc::new(Gate::default());
    let stalled = FakeFs {
        gate: Some((Arc::clone(&gate), "openconnect")),
        ..FakeFs::default()
    };
    for _ in 0..MAX_STALLED_CHECKS {
        let r = check_bounded(
            stalled.clone(),
            CopyLayout::at(&f.pins()),
            me(),
            Duration::from_millis(20),
            &SLOTS,
        );
        assert_eq!(r, Err(CheckError::Timeout));
    }
    assert_eq!(SLOTS.load(Ordering::Acquire), MAX_STALLED_CHECKS);
    let fifth = FakeFs::default();
    let r = check_bounded(
        fifth.clone(),
        CopyLayout::at(&f.pins()),
        me(),
        Duration::from_secs(60),
        &SLOTS,
    );
    assert_eq!(r, Err(CheckError::Timeout));
    assert!(fifth.opened().is_empty(), "the 5th check touched nothing");
    gate.release();
    let end = Instant::now() + Duration::from_secs(30);
    while SLOTS.load(Ordering::Acquire) != 0 {
        assert!(Instant::now() < end, "stalled workers never ended");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        check_bounded(
            fifth,
            CopyLayout::at(&f.pins()),
            me(),
            Duration::from_secs(60),
            &SLOTS
        )
        .is_ok()
    );
}

/// T20 (§13 concurrency): two checks of the same copy, held together at a barrier inside
/// `open_file_at` so they overlap, both pass; with a flipped byte both refuse; the files'
/// bytes and mtimes are unchanged. A race test: never a flake.
#[test]
fn two_checks_race_same_copy() {
    for flipped in [false, true] {
        let f = copy_with_lib();
        if flipped {
            f.flip_byte("bin/openconnect");
        }
        let before: Vec<(Vec<u8>, std::time::SystemTime)> = ["bin/openconnect", MANIFEST_NAME]
            .iter()
            .map(|r| {
                let p = f.pins().join(r);
                (
                    fs::read(&p).unwrap(),
                    fs::metadata(&p).unwrap().modified().unwrap(),
                )
            })
            .collect();
        let fake = FakeFs {
            barrier: Some(Arc::new(Barrier::new(2))),
            ..FakeFs::default()
        };
        let root = f.pins();
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let fake = fake.clone();
                let root = root.clone();
                thread::spawn(move || check_copy(&fake, &CopyLayout::at(&root), me()).map(|_| ()))
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let want = if flipped {
            Err(R::HashMismatch)
        } else {
            Ok(())
        };
        assert_eq!(results, [want, want], "flipped={flipped}");
        let after: Vec<_> = ["bin/openconnect", MANIFEST_NAME]
            .iter()
            .map(|r| {
                let p = f.pins().join(r);
                (
                    fs::read(&p).unwrap(),
                    fs::metadata(&p).unwrap().modified().unwrap(),
                )
            })
            .collect();
        assert_eq!(before, after);
    }
}

/// T21: the production entry point reads the production copy: on a host without it (the test
/// hosts) the chain is refused and nothing runs.
#[test]
fn production_verify_reads_copy_dir() {
    let installed = Path::new(ocui_core::openconnect::paths::COPY_DIR).exists();
    let r = crate::platform::openconnect::verify();
    if !installed {
        assert_eq!(r.map(|_| ()), Err(VerifyError::Copy(R::ChainOpen)));
    }
    let layout = CopyLayout::production();
    assert_eq!(
        layout.root(),
        Path::new(ocui_core::openconnect::paths::COPY_DIR)
    );
}

/// T23: a refusal logs the area and reason labels only; the planted file's name is absent.
#[test]
fn refusal_log_has_labels_only() {
    let logs = ocui_test_support::capture_logs();
    let f = copy_with_lib();
    f.plant("lib/secret-looking-name.dylib", b"x", 0o644);
    let err = verify_in_unhurried(&f.pins(), me().uid).unwrap_err();
    let text = logs.text();
    assert!(
        text.contains("event=\"openconnect_refused\" area=\"dir\" reason=\"unlisted\""),
        "{text}"
    );
    assert!(!text.contains("secret-looking-name"), "{text}");
    assert!(!text.contains(f.root().to_str().unwrap()), "{text}");
    let shown = err.to_string();
    assert_eq!(shown, "openconnect copy refused: dir unlisted");
    assert!(!shown.contains('/'));
}

/// The `FakeDir` manifest parses with core's parser (the fixture and the check agree).
#[test]
fn fake_dir_manifest_parses() {
    let f = copy_with_lib();
    let m = Manifest::parse(&fs::read(f.manifest()).unwrap()).unwrap();
    assert_eq!(m.names_in("lib"), ["x.dylib"]);
}
