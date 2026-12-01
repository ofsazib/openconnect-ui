//! Tests of the install step (task 031: T40–T43), into a temp root with the test user's euid
//! and egid as the owner (the same code root runs with root:wheel).

use std::fs;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::process::Command;
use std::time::{Duration, Instant};

use ocui_core::openconnect::copy::CopyReason;
use sha2::{Digest, Sha256};

use super::*;
use crate::platform::copy_check::has_acl;

fn me() -> Expect {
    Expect {
        uid: nix::unistd::geteuid().as_raw(),
        gid: nix::unistd::getegid().as_raw(),
    }
}

/// `<tmp>/src` (a bundle tree) and `<tmp>/root/Library/PrivilegedHelperTools` (0755).
struct T {
    tmp: tempfile::TempDir,
}

impl T {
    fn new() -> Self {
        let t = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        for d in [
            "src/bin",
            "src/etc",
            "src/lib",
            "root/Library/PrivilegedHelperTools",
        ] {
            fs::create_dir_all(t.tmp.path().join(d)).unwrap();
        }
        t.put(
            "bin/openconnect",
            b"#!/bin/sh\necho 'OpenConnect version v9.21'\n",
            0o755,
        );
        t.put("etc/gnutls-config", b"# priority file\n", 0o644);
        t.put("etc/vpnc-script", b"#!/bin/sh\nexit 0\n", 0o755);
        t.put("etc/vpnc-wrapper", b"#!/bin/sh\nexit 0\n", 0o755);
        t.put("lib/liba.1.dylib", b"liba bytes", 0o644);
        t.put("lib/libb.2.dylib", b"libb bytes", 0o644);
        t
    }

    fn src(&self) -> PathBuf {
        self.tmp.path().join("src")
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().join("root")
    }

    fn pht(&self) -> PathBuf {
        self.root().join("Library/PrivilegedHelperTools")
    }

    fn id(&self) -> PathBuf {
        self.pht().join(ocui_core::BUNDLE_ID)
    }

    fn copy(&self) -> PathBuf {
        self.id().join("openconnect")
    }

    fn put(&self, rel: &str, bytes: &[u8], mode: u32) {
        let p = self.src().join(rel);
        let _ = fs::remove_file(&p);
        fs::write(&p, bytes).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn install(&self) -> Result<usize, InstallError> {
        install_copy(&self.src(), &self.root(), me())
    }

    /// Every entry under the copy, relative, sorted.
    fn tree(&self) -> Vec<String> {
        let mut out = Vec::new();
        walk(&self.copy(), &self.copy(), &mut out);
        out.sort();
        out
    }

    /// (relative path, bytes) of every file in the copy.
    fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        self.tree()
            .into_iter()
            .filter(|r| self.copy().join(r).is_file())
            .map(|r| {
                let b = fs::read(self.copy().join(&r)).unwrap();
                (r, b)
            })
            .collect()
    }
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        out.push(p.strip_prefix(base).unwrap().to_string_lossy().into_owned());
        if e.file_type().unwrap().is_dir() {
            walk(base, &p, out);
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = std::fmt::Write::write_fmt(&mut s, format_args!("{x:02x}"));
        s
    })
}

/// T40 (AC3): the install writes the exact tree, owners, modes and a manifest listing exactly
/// the copied files with independently computed SHA-256s; the result passes the copy check.
#[test]
fn install_writes_exact_tree() {
    let t = T::new();
    assert_eq!(t.install().unwrap(), 6);
    assert_eq!(
        t.tree(),
        [
            "bin",
            "bin/openconnect",
            "etc",
            "etc/gnutls-config",
            "etc/vpnc-script",
            "etc/vpnc-wrapper",
            "lib",
            "lib/liba.1.dylib",
            "lib/libb.2.dylib",
            "manifest.sha256",
        ]
    );
    let e = me();
    let modes = [
        (t.id(), 0o755),
        (t.copy(), 0o755),
        (t.copy().join("bin"), 0o755),
        (t.copy().join("etc"), 0o755),
        (t.copy().join("lib"), 0o755),
        (t.copy().join("bin/openconnect"), 0o755),
        (t.copy().join("etc/gnutls-config"), 0o644),
        (t.copy().join("etc/vpnc-script"), 0o755),
        (t.copy().join("etc/vpnc-wrapper"), 0o755),
        (t.copy().join("lib/liba.1.dylib"), 0o644),
        (t.copy().join("lib/libb.2.dylib"), 0o644),
        (t.copy().join("manifest.sha256"), 0o644),
    ];
    for (p, mode) in modes {
        let m = fs::symlink_metadata(&p).unwrap();
        assert_eq!(m.mode() & 0o7777, mode, "{}", p.display());
        assert_eq!((m.uid(), m.gid()), (e.uid, e.gid), "{}", p.display());
        assert_eq!(m.nlink() > 1, m.is_dir(), "{}", p.display());
        assert!(!has_acl(&p), "{}", p.display());
    }
    let mut want = String::new();
    for rel in [
        "bin/openconnect",
        "etc/gnutls-config",
        "etc/vpnc-script",
        "etc/vpnc-wrapper",
        "lib/liba.1.dylib",
        "lib/libb.2.dylib",
    ] {
        let bytes = fs::read(t.src().join(rel)).unwrap();
        assert_eq!(fs::read(t.copy().join(rel)).unwrap(), bytes, "{rel}");
        want = format!("{want}{}  {rel}\n", hex(&Sha256::digest(&bytes)));
    }
    assert_eq!(
        fs::read_to_string(t.copy().join("manifest.sha256")).unwrap(),
        want
    );
    assert!(check_copy(&RealFs, &CopyLayout::at(&t.copy()), e).is_ok());
    assert_eq!(
        fs::read_dir(t.id()).unwrap().count(),
        1,
        "no stage or old copy left"
    );
}

/// T41 (G3): each hostile source shape is refused, nothing at the destination changes (the
/// prior copy's bytes stay, no stage is left), and a FIFO does not hang the install.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per shape")]
fn install_refuses_hostile_sources() {
    type Shape = fn(&T);
    let rows: Vec<(&str, Shape)> = vec![
        ("file a symlink", |t| {
            fs::remove_file(t.src().join("bin/openconnect")).unwrap();
            symlink("/usr/bin/true", t.src().join("bin/openconnect")).unwrap();
        }),
        ("hard link (nlink 2)", |t| {
            fs::hard_link(t.src().join("lib/liba.1.dylib"), t.tmp.path().join("hl")).unwrap();
        }),
        ("FIFO in lib", |t| {
            fs::remove_file(t.src().join("lib/liba.1.dylib")).unwrap();
            nix::unistd::mkfifo(
                &t.src().join("lib/liba.1.dylib"),
                nix::sys::stat::Mode::S_IRWXU,
            )
            .unwrap();
        }),
        ("file mode 0600", |t| {
            fs::set_permissions(
                t.src().join("etc/vpnc-script"),
                fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }),
        ("file mode 0640", |t| {
            fs::set_permissions(
                t.src().join("lib/libb.2.dylib"),
                fs::Permissions::from_mode(0o640),
            )
            .unwrap();
        }),
        ("bin/extra", |t| t.put("bin/extra", b"x", 0o755)),
        ("etc/extra", |t| t.put("etc/extra", b"x", 0o755)),
        ("etc missing vpnc-wrapper", |t| {
            fs::remove_file(t.src().join("etc/vpnc-wrapper")).unwrap();
        }),
        // T8 (task 031.02): the priority file is required; no CA file is accepted beside it.
        ("etc missing gnutls-config", |t| {
            fs::remove_file(t.src().join("etc/gnutls-config")).unwrap();
        }),
        ("etc/cert.pem", |t| t.put("etc/cert.pem", b"x", 0o644)),
        ("gnutls-config a symlink", |t| {
            fs::remove_file(t.src().join("etc/gnutls-config")).unwrap();
            symlink("/etc/hosts", t.src().join("etc/gnutls-config")).unwrap();
        }),
        ("test-defined share/", |t| {
            fs::create_dir(t.src().join("share")).unwrap();
        }),
        ("lib/sub/", |t| {
            fs::create_dir(t.src().join("lib/sub")).unwrap();
        }),
        ("lib/x.so", |t| t.put("lib/x.so", b"x", 0o644)),
        ("lib/.x.dylib", |t| t.put("lib/.x.dylib", b"x", 0o644)),
        ("sparse file over 64 MiB", |t| {
            let f = fs::OpenOptions::new()
                .write(true)
                .open(t.src().join("lib/liba.1.dylib"))
                .unwrap();
            f.set_len(MAX_COPY_FILE + 1).unwrap();
        }),
        ("lib a symlink", |t| {
            let real = t.tmp.path().join("real-lib");
            fs::rename(t.src().join("lib"), &real).unwrap();
            symlink(&real, t.src().join("lib")).unwrap();
        }),
        ("source root a symlink", |t| {
            let real = t.tmp.path().join("real-src");
            fs::rename(t.src(), &real).unwrap();
            symlink(&real, t.src()).unwrap();
        }),
    ];
    for (name, shape) in rows {
        let t = T::new();
        t.install().unwrap();
        let before = t.snapshot();
        shape(&t);
        let start = Instant::now();
        let got = t.install();
        assert!(got.is_err(), "{name}: {got:?}");
        assert!(start.elapsed() < Duration::from_secs(5), "{name}: hang");
        assert_eq!(t.snapshot(), before, "{name}: prior copy changed");
        assert!(
            !t.id().join("openconnect.new").exists(),
            "{name}: stage left"
        );
        assert!(!t.id().join("openconnect.old").exists(), "{name}");
    }
}

/// T41 boundary: 253 dylibs install, 254 are refused.
#[test]
fn install_lib_count_boundary() {
    let t = T::new();
    for i in 2..MAX_LIBS {
        t.put(&format!("lib/l{i:03}.dylib"), b"x", 0o644);
    }
    assert_eq!(fs::read_dir(t.src().join("lib")).unwrap().count(), MAX_LIBS);
    assert_eq!(t.install().unwrap(), MAX_LIBS + 4);
    t.put("lib/zzz.dylib", b"x", 0o644);
    assert!(matches!(t.install(), Err(InstallError::SourceLayout(_))));
}

fn xattr(path: &Path, args: &[&str]) -> String {
    let out = Command::new("/usr/bin/xattr")
        .args(args)
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn chflags(path: &Path, flag: &str) {
    assert!(
        Command::new("/usr/bin/chflags")
            .arg(flag)
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}

/// T42 (G3): xattrs, file flags and inherited ACLs are not carried into the copy.
#[test]
fn install_drops_xattrs_flags_acls() {
    let t = T::new();
    let oc = t.src().join("bin/openconnect");
    assert!(
        Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "0081;00000000;test;"])
            .arg(&oc)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("/usr/bin/xattr")
            .args(["-w", "org.test.x", "v"])
            .arg(t.src().join("lib/liba.1.dylib"))
            .status()
            .unwrap()
            .success()
    );
    let lib_b = t.src().join("lib/libb.2.dylib");
    chflags(&lib_b, "uchg");
    let ok = Command::new("/bin/chmod")
        .args(["+a", "everyone allow read,file_inherit,directory_inherit"])
        .arg(t.pht())
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let r = t.install();
    chflags(&lib_b, "nouchg");
    assert!(r.is_ok(), "{r:?}");
    for rel in t.tree() {
        let p = t.copy().join(&rel);
        let names = xattr(&p, &[]);
        assert!(!names.contains("com.apple.quarantine"), "{rel}: {names}");
        assert!(!names.contains("org.test.x"), "{rel}: {names}");
        assert_eq!(fs::symlink_metadata(&p).unwrap().st_flags(), 0, "{rel}");
        assert!(!has_acl(&p), "{rel}");
    }
    assert!(!has_acl(&t.id()), "<id> created without the inherited ACL");
}

/// T43 (D4 destination states): one row per state.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per destination state")]
fn install_replaces_and_cleans() {
    // First install, then a changed source replaces the copy; no .old / .new after.
    let t = T::new();
    t.install().unwrap();
    t.put("lib/liba.1.dylib", b"liba v2", 0o644);
    t.install().unwrap();
    assert_eq!(
        fs::read(t.copy().join("lib/liba.1.dylib")).unwrap(),
        b"liba v2"
    );
    assert!(check_copy(&RealFs, &CopyLayout::at(&t.copy()), me()).is_ok());
    assert_eq!(fs::read_dir(t.id()).unwrap().count(), 1);

    // A leftover stage (with a symlink inside: removed, its target kept) → removed.
    let t = T::new();
    let target = t.tmp.path().join("keep");
    fs::write(&target, b"keep").unwrap();
    fs::create_dir_all(t.id().join("openconnect.new/bin")).unwrap();
    symlink(&target, t.id().join("openconnect.new/bin/openconnect")).unwrap();
    t.install().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"keep");
    assert_eq!(fs::read_dir(t.id()).unwrap().count(), 1);

    // A leftover `.old` beside a prior copy → removed.
    let t = T::new();
    t.install().unwrap();
    fs::create_dir(t.id().join("openconnect.old")).unwrap();
    t.install().unwrap();
    assert!(!t.id().join("openconnect.old").exists());

    // Only `.old` (a crash after the first rename) → installed, `.old` gone.
    let t = T::new();
    t.install().unwrap();
    fs::rename(t.copy(), t.id().join("openconnect.old")).unwrap();
    t.install().unwrap();
    assert!(t.copy().is_dir());
    assert!(!t.id().join("openconnect.old").exists());

    // A leftover `.new` that is a regular file → removed.
    let t = T::new();
    fs::create_dir(t.id()).unwrap();
    fs::write(t.id().join("openconnect.new"), b"x").unwrap();
    t.install().unwrap();
    assert_eq!(fs::read_dir(t.id()).unwrap().count(), 1);

    // `<id>/` missing → created 0755 with the owner and no ACL entry, even under an inheritable
    // ACL on its parent.
    let t = T::new();
    assert!(
        Command::new("/bin/chmod")
            .args([
                "+a",
                "everyone allow add_file,file_inherit,directory_inherit"
            ])
            .arg(t.pht())
            .status()
            .unwrap()
            .success()
    );
    t.install().unwrap();
    let m = fs::symlink_metadata(t.id()).unwrap();
    assert_eq!(m.mode() & 0o7777, 0o755);
    assert_eq!((m.uid(), m.gid()), (me().uid, me().gid));
    assert!(!has_acl(&t.id()));

    // `<id>/` a symlink → refused, its target unchanged.
    let t = T::new();
    let elsewhere = t.tmp.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, t.id()).unwrap();
    assert!(matches!(t.install(), Err(InstallError::Destination(_))));
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert!(
        fs::symlink_metadata(t.id())
            .unwrap()
            .file_type()
            .is_symlink()
    );

    // `openconnect` a symlink → refused, link and target unchanged.
    let t = T::new();
    fs::create_dir(t.id()).unwrap();
    let tgt = t.tmp.path().join("tgt");
    fs::create_dir(&tgt).unwrap();
    symlink(&tgt, t.copy()).unwrap();
    assert!(matches!(t.install(), Err(InstallError::Destination(_))));
    assert!(
        fs::symlink_metadata(t.copy())
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_dir(&tgt).unwrap().count(), 0);
    assert!(!t.id().join("openconnect.new").exists());

    // `openconnect` a regular file → refused, unchanged.
    let t = T::new();
    fs::create_dir(t.id()).unwrap();
    fs::write(t.copy(), b"file").unwrap();
    assert!(matches!(t.install(), Err(InstallError::Destination(_))));
    assert_eq!(fs::read(t.copy()).unwrap(), b"file");

    // No PrivilegedHelperTools → refused.
    let t = T::new();
    fs::remove_dir(t.pht()).unwrap();
    assert!(matches!(t.install(), Err(InstallError::Destination(_))));
}

/// The installed copy is what the Helper's check passes, and a byte changed after the install
/// is refused (QA note: an edit to the copy is refused until reinstalled).
#[test]
fn installed_copy_then_edited_is_refused() {
    let t = T::new();
    t.install().unwrap();
    let p = t.copy().join("etc/vpnc-script");
    let mut b = fs::read(&p).unwrap();
    b.push(b'\n');
    fs::write(&p, b).unwrap();
    assert_eq!(
        check_copy(&RealFs, &CopyLayout::at(&t.copy()), me()).map(|_| ()),
        Err(CopyReason::HashMismatch)
    );
    t.install().unwrap();
    assert!(check_copy(&RealFs, &CopyLayout::at(&t.copy()), me()).is_ok());
}
