//! `packaging/bundle-openconnect.sh` (task 031: T60–T71) against a fake Homebrew built here with
//! `cc` under a temp prefix (`<p>/opt/homebrew`: `Cellar/<formula>/<version>/…`, `opt/<formula>`
//! links, `bin/openconnect`, `etc/vpnc/vpnc-script` and a stub `bin/brew` printing
//! `<p>/brewinfo.json`), then the installed copy (`helper --install-openconnect
//! --test-install-root`) run with Homebrew gone. The fixture's formulae carry real names
//! (openconnect, gnutls, nettle, gmp) so the committed licence map applies.
//!
//! Load graph of the default fixture: `bin/openconnect` → `@rpath/libopenconnect.5.dylib` (rpath
//! `@loader_path/../lib`, formula openconnect) → `<brew>/opt/gnutls/lib/liba.1.dylib` →
//! `@rpath/libb.1.dylib` (rpath `<brew>/opt/nettle/lib`) → `@loader_path/../../../gmp/6.3.0/lib/libc.1.dylib`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]
#![allow(
    clippy::too_many_lines,
    clippy::items_after_statements,
    reason = "fixture builders and one-row-per-shape tables"
)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ocui_core::BUNDLE_ID as ID;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn sh(cmd: &str, args: &[&str]) {
    let out = Command::new(cmd).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{cmd} {args:?}: {}",
        text(&out.stderr)
    );
}

/// Options of one fixture (defaults: the chain in the module docs).
#[derive(Clone)]
struct Opts {
    /// The file name of the openconnect formula's library.
    ocx_name: &'static str,
    /// Extra C source of that library (to import a symbol).
    ocx_extra: &'static str,
    /// Extra C source of `liba` (gnutls).
    a_extra: &'static str,
    /// Marker string compiled into `liba`.
    a_marker: &'static str,
    /// gnutls's Cellar version.
    a_version: &'static str,
    /// Extra linker flags of the binary.
    bin_flags: Vec<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            ocx_name: "libopenconnect.5.dylib",
            ocx_extra: "",
            a_extra: "",
            a_marker: "liba-v1.0",
            a_version: "3.8.14",
            bin_flags: Vec::new(),
        }
    }
}

struct Fx {
    tmp: tempfile::TempDir,
}

const OC_MAIN: &str = r#"#include <stdio.h>
#include <string.h>
int ocx(void);
int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "--version") == 0) {
        printf("OpenConnect version v9.21\n");
        return ocx() == 6 ? 0 : 3;
    }
    return 0;
}
"#;

impl Fx {
    fn new(o: &Opts) -> Self {
        let fx = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        fx.build(o);
        fx
    }

    fn p(&self) -> PathBuf {
        self.tmp.path().join("p")
    }

    fn brew(&self) -> PathBuf {
        self.p().join("opt/homebrew")
    }

    fn cellar(&self, f: &str, v: &str) -> PathBuf {
        self.brew().join("Cellar").join(f).join(v)
    }

    fn out(&self) -> PathBuf {
        self.tmp.path().join("out")
    }

    fn notices(&self) -> PathBuf {
        self.tmp.path().join("THIRD-PARTY.md")
    }

    fn src(&self, name: &str, body: &str) -> PathBuf {
        let p = self.tmp.path().join(name);
        fs::write(&p, body).unwrap();
        p
    }

    fn cc(args: &[&str]) {
        let mut all = vec![
            "-Wl,-headerpad_max_install_names",
            "-mmacosx-version-min=13.0",
        ];
        all.extend(args);
        sh("cc", &all);
    }

    fn dylib(out: &Path, id: &str, src: &Path, link: &[&str]) {
        fs::create_dir_all(out.parent().unwrap()).unwrap();
        let mut args = vec![
            "-dynamiclib",
            "-install_name",
            id,
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ];
        args.extend(link);
        Self::cc(&args);
    }

    fn opt(&self, f: &str, v: &str) {
        let link = self.brew().join("opt").join(f);
        let _ = fs::remove_file(&link);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(format!("../Cellar/{f}/{v}"), link).unwrap();
    }

    fn build(&self, o: &Opts) {
        let brew = self.brew();
        let b = brew.to_str().unwrap().to_owned();
        // gmp: libc.1.dylib.
        let c_out = self.cellar("gmp", "6.3.0").join("lib/libc.1.dylib");
        let c_src = self.src("c.c", "int c(void) { return 1; }\n");
        Self::dylib(
            &c_out,
            &format!("{b}/opt/gmp/lib/libc.1.dylib"),
            &c_src,
            &[],
        );
        self.opt("gmp", "6.3.0");
        // nettle: libb.1.dylib (@rpath id), loads libc through @loader_path.
        let b_out = self.cellar("nettle", "4.0").join("lib/libb.1.dylib");
        let b_src = self.src("b.c", "int c(void); int b(void) { return c() + 1; }\n");
        Self::dylib(
            &b_out,
            "@rpath/libb.1.dylib",
            &b_src,
            &[c_out.to_str().unwrap()],
        );
        sh(
            "install_name_tool",
            &[
                "-change",
                &format!("{b}/opt/gmp/lib/libc.1.dylib"),
                "@loader_path/../../../gmp/6.3.0/lib/libc.1.dylib",
                b_out.to_str().unwrap(),
            ],
        );
        self.opt("nettle", "4.0");
        // gnutls: liba.1.dylib, loads @rpath/libb with an absolute brew rpath.
        let a_out = self.cellar("gnutls", o.a_version).join("lib/liba.1.dylib");
        let a_src = self.src(
            "a.c",
            &format!(
                "const char *marker = \"{}\";\nint b(void);\nint a(void) {{ return b() + 1; }}\n{}",
                o.a_marker, o.a_extra
            ),
        );
        let rpath = format!("-Wl,-rpath,{b}/opt/nettle/lib");
        Self::dylib(
            &a_out,
            &format!("{b}/opt/gnutls/lib/liba.1.dylib"),
            &a_src,
            &[b_out.to_str().unwrap(), &rpath],
        );
        self.opt("gnutls", o.a_version);
        // openconnect: its library (@rpath, rpath @loader_path/../lib) and the binary.
        let oc_dir = self.cellar("openconnect", "9.21");
        let x_out = oc_dir.join("lib").join(o.ocx_name);
        let x_src = self.src(
            "x.c",
            &format!(
                "int a(void);\nint ocx(void) {{ return a() + 3; }}\n{}",
                o.ocx_extra
            ),
        );
        Self::dylib(
            &x_out,
            &format!("@rpath/{}", o.ocx_name),
            &x_src,
            &[a_out.to_str().unwrap()],
        );
        self.opt("openconnect", "9.21");
        let main = self.src("main.c", OC_MAIN);
        let bin = oc_dir.join("bin/openconnect");
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        let mut args = vec![
            main.to_str().unwrap().to_owned(),
            x_out.to_str().unwrap().to_owned(),
            "-Wl,-rpath,@loader_path/../lib".to_owned(),
            "-o".to_owned(),
            bin.to_str().unwrap().to_owned(),
        ];
        args.extend(o.bin_flags.iter().cloned());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        Self::cc(&refs);
        for f in [&c_out, &b_out, &a_out, &x_out, &bin] {
            sh("codesign", &["--force", "--sign", "-", f.to_str().unwrap()]);
        }
        fs::create_dir_all(brew.join("bin")).unwrap();
        symlink(
            "../Cellar/openconnect/9.21/bin/openconnect",
            brew.join("bin/openconnect"),
        )
        .unwrap();
        fs::create_dir_all(brew.join("etc/vpnc")).unwrap();
        fs::write(
            brew.join("etc/vpnc/vpnc-script"),
            "#!/bin/sh\n# vpnc-script\nexit 0\n",
        )
        .unwrap();
        fs::set_permissions(
            brew.join("etc/vpnc/vpnc-script"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let stub = format!(
            "#!/bin/sh\n/bin/cat '{}'\n",
            self.p().join("brewinfo.json").display()
        );
        fs::write(brew.join("bin/brew"), stub).unwrap();
        fs::set_permissions(brew.join("bin/brew"), fs::Permissions::from_mode(0o755)).unwrap();
        self.info(&[
            ("openconnect", "LGPL-2.1-only", "9.21"),
            ("gnutls", "LGPL-2.1-or-later AND GPL-3.0-only", o.a_version),
            ("nettle", "GPL-2.0-or-later OR LGPL-3.0-or-later", "4.0"),
            ("gmp", "LGPL-3.0-or-later OR GPL-2.0-or-later", "6.3.0"),
        ]);
    }

    /// Writes the stub `brew info --json=v2` answer: (name, licence, stable version).
    fn info(&self, formulae: &[(&str, &str, &str)]) {
        let list: Vec<serde_json::Value> = formulae
            .iter()
            .map(|(n, l, v)| {
                serde_json::json!({
                    "name": n,
                    "license": l,
                    "versions": { "stable": v },
                    "urls": { "stable": { "url": format!("https://example.invalid/{n}-{v}.tar.gz") } }
                })
            })
            .collect();
        fs::write(
            self.p().join("brewinfo.json"),
            serde_json::json!({ "formulae": list }).to_string(),
        )
        .unwrap();
    }

    fn run(&self) -> Output {
        self.run_with_prefix(&self.p())
    }

    fn run_with_prefix(&self, prefix: &Path) -> Output {
        Command::new("bash")
            .arg(repo().join("packaging/bundle-openconnect.sh"))
            .args(["--out", self.out().to_str().unwrap()])
            .args(["--notices", self.notices().to_str().unwrap()])
            .args(["--prefix", prefix.to_str().unwrap()])
            .output()
            .unwrap()
    }
}

/// (cmd, value) per load command of every slice (`otool -arch all -l`, parsed per block).
fn load_commands(file: &Path) -> Vec<(String, String)> {
    let out = Command::new("otool")
        .args(["-arch", "all", "-l"])
        .arg(file)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", file.display());
    let mut cmds = Vec::new();
    let mut cur: Option<(String, String)> = None;
    for line in text(&out.stdout).lines() {
        let t = line.trim_start();
        if t.starts_with("Load command ") {
            if let Some(c) = cur.take() {
                cmds.push(c);
            }
            cur = Some((String::new(), String::new()));
        } else if let Some(c) = cur.as_mut() {
            if let Some(v) = t.strip_prefix("cmd ") {
                v.clone_into(&mut c.0);
            } else if let Some(v) = t.strip_prefix("name ").or_else(|| t.strip_prefix("path ")) {
                v.rsplit_once(" (offset")
                    .map_or(v, |(p, _)| p)
                    .clone_into(&mut c.1);
            }
        }
    }
    cmds.extend(cur);
    cmds
}

fn exit(out: &Output, code: i32, name: &str) {
    assert_eq!(
        out.status.code(),
        Some(code),
        "{name}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

fn tree(root: &Path) -> Vec<String> {
    let mut v = Vec::new();
    for d in ["bin", "etc", "lib"] {
        for e in fs::read_dir(root.join(d)).unwrap() {
            v.push(format!("{d}/{}", e.unwrap().file_name().to_string_lossy()));
        }
    }
    v.sort();
    v
}

/// T60 (AC1): the load graph is resolved and every path points inside the bundle.
#[test]
fn bundle_openconnect_rewrites_graph_inside() {
    let fx = Fx::new(&Opts::default());
    let out = fx.run();
    exit(&out, 0, "bundle");
    let root = fx.out();
    assert_eq!(
        tree(&root),
        [
            "bin/openconnect",
            "etc/vpnc-script",
            "etc/vpnc-wrapper",
            "lib/liba.1.dylib",
            "lib/libb.1.dylib",
            "lib/libc.1.dylib",
            "lib/libopenconnect.5.dylib",
        ]
    );
    for rel in tree(&root).iter().filter(|r| !r.starts_with("etc/")) {
        let f = root.join(rel);
        let name = rel.rsplit('/').next().unwrap();
        let mut ids = 0;
        for (cmd, val) in load_commands(&f) {
            match cmd.as_str() {
                "LC_LOAD_DYLIB" => {
                    let inside = val
                        .strip_prefix(if rel.starts_with("bin/") {
                            "@loader_path/../lib/"
                        } else {
                            "@loader_path/"
                        })
                        .is_some_and(|n| root.join("lib").join(n).is_file());
                    assert!(val.starts_with("/usr/lib/") || inside, "{rel}: {val}");
                }
                "LC_ID_DYLIB" => {
                    ids += 1;
                    assert_eq!(val, format!("@loader_path/{name}"), "{rel}");
                }
                "LC_RPATH" => panic!("{rel}: LC_RPATH {val} left"),
                _ => {}
            }
        }
        assert_eq!(ids, usize::from(rel.starts_with("lib/")), "{rel}");
        sh("codesign", &["--verify", "--strict", f.to_str().unwrap()]);
    }
    assert_eq!(
        fs::read(root.join("etc/vpnc-wrapper")).unwrap(),
        fs::read(repo().join("packaging/vpnc-wrapper.sh")).unwrap()
    );
    for (rel, mode) in [
        ("bin/openconnect", 0o755),
        ("etc/vpnc-script", 0o755),
        ("lib/liba.1.dylib", 0o644),
    ] {
        assert_eq!(
            fs::metadata(root.join(rel)).unwrap().permissions().mode() & 0o7777,
            mode,
            "{rel}"
        );
    }
    // It runs from the tree alone.
    let run = Command::new(root.join("bin/openconnect"))
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&run, 0, "--version");
}

/// T61 (AC1): a planted path outside the bundle fails the step, naming it; `--out` is absent.
#[test]
fn bundle_openconnect_refuses_outside_paths() {
    let liba = |fx: &Fx| {
        fx.cellar("openconnect", "9.21")
            .join("lib/libopenconnect.5.dylib")
    };
    type Plant = fn(&Fx, &Path) -> String;
    let rows: Vec<(&str, Plant)> = vec![
        ("dylib under /tmp", |fx, ocx| {
            let evil = fx.tmp.path().join("evil/libevil.dylib");
            fs::create_dir_all(evil.parent().unwrap()).unwrap();
            fs::copy(fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib"), &evil).unwrap();
            change(fx, ocx, evil.to_str().unwrap())
        }),
        ("usr/local while brew is opt/homebrew", |fx, ocx| {
            let other = fx.p().join("usr/local/lib/x.dylib");
            fs::create_dir_all(other.parent().unwrap()).unwrap();
            fs::copy(fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib"), &other).unwrap();
            change(fx, ocx, other.to_str().unwrap())
        }),
        ("/usr/lib/../../tmp", |fx, ocx| {
            change(
                fx,
                ocx,
                &format!("/usr/lib/../..{}/x.dylib", fx.tmp.path().display()),
            )
        }),
        ("/usr/lib//x.dylib", |fx, ocx| {
            change(fx, ocx, "/usr/lib//x.dylib")
        }),
        ("/System/./x", |fx, ocx| change(fx, ocx, "/System/./x")),
    ];
    for (name, plant) in rows {
        let fx = Fx::new(&Opts::default());
        let want = plant(&fx, &liba(&fx));
        let out = fx.run();
        exit(&out, 1, name);
        assert!(
            text(&out.stderr).contains(&want),
            "{name}: {}",
            text(&out.stderr)
        );
        assert!(!fx.out().exists(), "{name}: --out left");
        assert!(!fx.notices().exists(), "{name}: notices left");
    }
    // An unlisted load command kind (LC_DYLD_ENVIRONMENT).
    let fx = Fx::new(&Opts {
        bin_flags: vec!["-Wl,-dyld_env,DYLD_LIBRARY_PATH=/tmp".into()],
        ..Opts::default()
    });
    let out = fx.run();
    exit(&out, 1, "dyld_env");
    assert!(
        text(&out.stderr).contains("load command LC_DYLD_ENVIRONMENT is not allowed"),
        "{}",
        text(&out.stderr)
    );
    assert!(!fx.out().exists());
}

/// Changes `file`'s dependency on liba to `to` (re-signed) and returns `to`.
fn change(fx: &Fx, file: &Path, to: &str) -> String {
    let from = format!("{}/opt/gnutls/lib/liba.1.dylib", fx.brew().display());
    sh(
        "install_name_tool",
        &["-change", &from, to, file.to_str().unwrap()],
    );
    sh(
        "codesign",
        &["--force", "--sign", "-", file.to_str().unwrap()],
    );
    to.to_owned()
}

/// T62 (§8 rpath): `@rpath` resolves through `@loader_path/../lib` and an absolute brew rpath
/// (the default fixture, T60); no rpath hit fails with `missing rpath target`.
#[test]
fn bundle_openconnect_rpath_cases() {
    let fx = Fx::new(&Opts::default());
    fs::remove_file(fx.cellar("nettle", "4.0").join("lib/libb.1.dylib")).unwrap();
    let out = fx.run();
    exit(&out, 1, "no rpath hit");
    assert!(
        text(&out.stderr).contains("missing rpath target for @rpath/libb.1.dylib"),
        "{}",
        text(&out.stderr)
    );
    assert!(!fx.out().exists());
}

/// T63 (§2 skip): no Homebrew openconnect → the notice, exit 0, stale outputs removed.
#[test]
fn bundle_openconnect_skips_without_homebrew() {
    let fx = Fx::new(&Opts::default());
    fs::create_dir_all(fx.out().join("lib")).unwrap();
    fs::write(fx.notices(), "stale").unwrap();
    let empty = fx.tmp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let out = fx.run_with_prefix(&empty);
    exit(&out, 0, "skip");
    assert_eq!(
        text(&out.stdout),
        "bundle-openconnect: skipped: no Homebrew openconnect at /opt/homebrew or /usr/local\n"
    );
    assert!(!fx.out().exists());
    assert!(!fx.notices().exists());
}

/// T64 (§8 upgrade): a second run after gnutls moved to a new Cellar version bundles the new
/// bytes and the notices name the new version.
#[test]
fn bundle_openconnect_picks_up_upgrade() {
    let fx = Fx::new(&Opts::default());
    exit(&fx.run(), 0, "first");
    let first = fs::read(fx.out().join("lib/liba.1.dylib")).unwrap();
    assert!(first.windows(9).any(|w| w == b"liba-v1.0"));
    // Upgrade: rebuild the chain with gnutls 3.8.15 and a new marker.
    let up = Opts {
        a_marker: "liba-v1.1",
        a_version: "3.8.15",
        ..Opts::default()
    };
    fs::remove_dir_all(fx.p()).unwrap();
    fx.build(&up);
    exit(&fx.run(), 0, "second");
    let second = fs::read(fx.out().join("lib/liba.1.dylib")).unwrap();
    assert!(second.windows(9).any(|w| w == b"liba-v1.1"));
    let notes = fs::read_to_string(fx.notices()).unwrap();
    assert!(
        notes.contains(
            "| lib/liba.1.dylib | gnutls | 3.8.15 | LGPL-2.1-or-later AND GPL-3.0-only |"
        ),
        "{notes}"
    );
}

/// T65 (AC6): one row per bundled file, the written offer and the ADR link; a licence outside the
/// map, a formula without a row, and an installed version other than brew's stable fail.
#[test]
fn third_party_complete_and_licences_closed() {
    let fx = Fx::new(&Opts::default());
    exit(&fx.run(), 0, "bundle");
    let notes = fs::read_to_string(fx.notices()).unwrap();
    assert!(notes.lines().any(|l| l == "## Written offer"), "{notes}");
    assert!(
        notes.contains("0014-ship-lgpl-openconnect-dynamically-linked.md"),
        "{notes}"
    );
    for row in [
        "| bin/openconnect | openconnect | 9.21 | LGPL-2.1-only | https://example.invalid/openconnect-9.21.tar.gz |",
        "| lib/libopenconnect.5.dylib | openconnect | 9.21 | LGPL-2.1-only |",
        "| lib/liba.1.dylib | gnutls | 3.8.14 | LGPL-2.1-or-later AND GPL-3.0-only |",
        "| lib/libb.1.dylib | nettle | 4.0 | GPL-2.0-or-later OR LGPL-3.0-or-later |",
        "| lib/libc.1.dylib | gmp | 6.3.0 | LGPL-3.0-or-later OR GPL-2.0-or-later |",
        "| etc/vpnc-script | vpnc-script | openconnect 9.21 formula resource | GPL-2.0-or-later | https://gitlab.com/openconnect/vpnc-scripts |",
        "| etc/vpnc-wrapper | openconnect-ui |",
    ] {
        assert!(notes.contains(row), "{row}: {notes}");
    }
    assert_eq!(
        notes
            .lines()
            .filter(|l| l.starts_with("| lib/")
                || l.starts_with("| bin/")
                || l.starts_with("| etc/"))
            .count(),
        7
    );
    type Info = [(&'static str, &'static str, &'static str); 4];
    let base: Info = [
        ("openconnect", "LGPL-2.1-only", "9.21"),
        ("gnutls", "LGPL-2.1-or-later AND GPL-3.0-only", "3.8.14"),
        ("nettle", "GPL-2.0-or-later OR LGPL-3.0-or-later", "4.0"),
        ("gmp", "LGPL-3.0-or-later OR GPL-2.0-or-later", "6.3.0"),
    ];
    let rows: Vec<(&str, Info, &str)> = vec![
        (
            "AGPL",
            {
                let mut i = base;
                i[1].1 = "AGPL-3.0-only";
                i
            },
            "formula gnutls: licence 'AGPL-3.0-only' differs from packaging/bundled-licences.txt",
        ),
        (
            "expression differs",
            {
                let mut i = base;
                i[3].1 = "LGPL-3.0-or-later";
                i
            },
            "formula gmp: licence 'LGPL-3.0-or-later' differs",
        ),
        (
            "stable differs",
            {
                let mut i = base;
                i[2].2 = "4.1";
                i
            },
            "formula nettle: installed 4.0 is not the stable 4.1",
        ),
    ];
    for (name, info, want) in rows {
        let fx = Fx::new(&Opts::default());
        fx.info(&info);
        let out = fx.run();
        exit(&out, 1, name);
        assert!(
            text(&out.stderr).contains(want),
            "{name}: {}",
            text(&out.stderr)
        );
        assert!(!fx.notices().exists() && !fx.out().exists(), "{name}");
    }
    // A formula without a row: brew info lists none for it.
    let fx = Fx::new(&Opts::default());
    fx.info(&base[..3]);
    let out = fx.run();
    exit(&out, 1, "no formula");
    assert!(
        text(&out.stderr).contains("brew info has no formula gmp"),
        "{}",
        text(&out.stderr)
    );
    // A formula the map does not list: move gmp's Cellar to an unlisted name.
    let fx = Fx::new(&Opts::default());
    let cellar = fx.brew().join("Cellar");
    fs::rename(cellar.join("gmp"), cellar.join("zzlib")).unwrap();
    fx.info(&[base[0], base[1], base[2], ("zzlib", "MIT", "6.3.0")]);
    // libb loads libc through @loader_path/../../../gmp/…: point it at zzlib.
    let b = fx.cellar("nettle", "4.0").join("lib/libb.1.dylib");
    sh(
        "install_name_tool",
        &[
            "-change",
            "@loader_path/../../../gmp/6.3.0/lib/libc.1.dylib",
            "@loader_path/../../../zzlib/6.3.0/lib/libc.1.dylib",
            b.to_str().unwrap(),
        ],
    );
    sh("codesign", &["--force", "--sign", "-", b.to_str().unwrap()]);
    let out = fx.run();
    exit(&out, 1, "unlisted formula");
    assert!(
        text(&out.stderr)
            .contains("formula zzlib (MIT) has no row in packaging/bundled-licences.txt"),
        "{}",
        text(&out.stderr)
    );
}

/// T69 (AC6): the LGPL ADR and the library-validation ADR exist; app.md names 0015.
#[test]
fn lgpl_adr_present_and_linked() {
    let dir = repo().join("docs/01-technical-specs/01-architecture/decisions");
    assert!(
        dir.join("0014-ship-lgpl-openconnect-dynamically-linked.md")
            .is_file()
    );
    assert!(
        dir.join("0015-disable-library-validation-for-bundled-openconnect.md")
            .is_file()
    );
    let header = fs::read_to_string(repo().join("packaging/third-party-header.md")).unwrap();
    assert!(header.contains("0014-ship-lgpl-openconnect-dynamically-linked.md"));
    let app = fs::read_to_string(repo().join("docs/01-technical-specs/07-coding-standards/app.md"))
        .unwrap();
    assert!(app.contains("ADR 0015"), "app.md does not name ADR 0015");
}

/// T66 (D9, G5): a loader or exec import is refused unless its (file, symbol) pair is listed.
#[test]
fn bundle_openconnect_loader_imports() {
    const DLOPEN: &str = "#include <dlfcn.h>\nvoid *l(void) { return dlopen(\"/x\", 0); }\n";
    const PREFLIGHT: &str =
        "#include <dlfcn.h>\nint l(void) { return dlopen_preflight(\"/x\"); }\n";
    const SPAWN: &str = "#include <spawn.h>\nint l(char **a) { pid_t p; return posix_spawn(&p, \"/x\", 0, 0, a, a); }\n";
    const SYSTEM: &str = "#include <stdlib.h>\nint l(void) { return system(\"x\"); }\n";
    const POPEN: &str = "#include <stdio.h>\nvoid *l(void) { return popen(\"x\", \"r\"); }\n";
    const EXECL: &str =
        "#include <unistd.h>\nint l(void) { return execl(\"/bin/sh\", \"sh\", (char *)0); }\n";
    const EXECVE: &str = "#include <unistd.h>\nint l(char **a) { return execve(\"/x\", a, a); }\n";
    let rows: Vec<(&str, Opts, Option<&str>)> = vec![
        (
            "_dlopen in liba",
            Opts {
                a_extra: DLOPEN,
                ..Opts::default()
            },
            Some("lib/liba.1.dylib: imports _dlopen"),
        ),
        (
            "_dlopen_preflight in liba",
            Opts {
                a_extra: PREFLIGHT,
                ..Opts::default()
            },
            Some("imports _dlopen_preflight"),
        ),
        (
            "_posix_spawn in liba",
            Opts {
                a_extra: SPAWN,
                ..Opts::default()
            },
            Some("imports _posix_spawn"),
        ),
        (
            "_system in liba",
            Opts {
                a_extra: SYSTEM,
                ..Opts::default()
            },
            Some("imports _system"),
        ),
        (
            "_popen in liba",
            Opts {
                a_extra: POPEN,
                ..Opts::default()
            },
            Some("imports _popen"),
        ),
        (
            "_dlopen in a file named libp11-kit.0.dylib",
            Opts {
                ocx_name: "libp11-kit.0.dylib",
                ocx_extra: DLOPEN,
                ..Opts::default()
            },
            None,
        ),
        (
            "_execl in libopenconnect.5.dylib",
            Opts {
                ocx_extra: EXECL,
                ..Opts::default()
            },
            None,
        ),
        (
            "_execve in libopenconnect.5.dylib",
            Opts {
                ocx_extra: EXECVE,
                ..Opts::default()
            },
            Some("lib/libopenconnect.5.dylib: imports _execve"),
        ),
        (
            "_execl in libp11-kit.0.dylib",
            Opts {
                ocx_name: "libp11-kit.0.dylib",
                ocx_extra: EXECL,
                ..Opts::default()
            },
            Some("lib/libp11-kit.0.dylib: imports _execl"),
        ),
    ];
    for (name, o, want) in rows {
        let fx = Fx::new(&o);
        let out = fx.run();
        match want {
            Some(w) => {
                exit(&out, 1, name);
                assert!(
                    text(&out.stderr).contains(w),
                    "{name}: {}",
                    text(&out.stderr)
                );
                assert!(!fx.out().exists(), "{name}");
            }
            None => exit(&out, 0, name),
        }
    }
}

/// T67 (§2 names and counts): one basename for two realpaths, a framework binary, a `.so`, a
/// 129-byte name fail; a 128-byte name passes.
#[test]
fn bundle_openconnect_name_rules() {
    // Two realpaths with one basename: gmp's libc renamed to libb.1.dylib.
    let fx = Fx::new(&Opts::default());
    let gmp = fx.cellar("gmp", "6.3.0").join("lib");
    fs::rename(gmp.join("libc.1.dylib"), gmp.join("libb.1.dylib")).unwrap();
    let b = fx.cellar("nettle", "4.0").join("lib/libb.1.dylib");
    sh(
        "install_name_tool",
        &[
            "-change",
            "@loader_path/../../../gmp/6.3.0/lib/libc.1.dylib",
            "@loader_path/../../../gmp/6.3.0/lib/libb.1.dylib",
            b.to_str().unwrap(),
        ],
    );
    sh("codesign", &["--force", "--sign", "-", b.to_str().unwrap()]);
    let out = fx.run();
    exit(&out, 1, "duplicate basename");
    assert!(
        text(&out.stderr).contains("two libraries named libb.1.dylib"),
        "{}",
        text(&out.stderr)
    );

    let renamed = |name: &str| -> Output {
        let fx = Fx::new(&Opts::default());
        let to = fx.cellar("gmp", "6.3.0").join(name);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib"), &to).unwrap();
        let b = fx.cellar("nettle", "4.0").join("lib/libb.1.dylib");
        let rel = format!("@loader_path/../../../gmp/6.3.0/{name}");
        sh(
            "install_name_tool",
            &[
                "-change",
                "@loader_path/../../../gmp/6.3.0/lib/libc.1.dylib",
                &rel,
                b.to_str().unwrap(),
            ],
        );
        sh("codesign", &["--force", "--sign", "-", b.to_str().unwrap()]);
        let out = fx.run();
        drop(fx);
        out
    };
    for (name, file) in [
        (
            "framework binary",
            "Foo.framework/Versions/A/Foo".to_owned(),
        ),
        (".so", "lib/libx.so".to_owned()),
        ("129-byte name", format!("lib/{}.dylib", "n".repeat(123))),
    ] {
        let out = renamed(&file);
        exit(&out, 1, name);
        assert!(
            text(&out.stderr).contains("is not a dylib name"),
            "{name}: {}",
            text(&out.stderr)
        );
    }
    let n128 = format!("lib/{}.dylib", "n".repeat(122));
    exit(&renamed(&n128), 0, "128-byte name");
}

/// T67 (count): 253 bundled dylibs pass, 254 fail. The binary links `n` generated dylibs of
/// gmp besides the default chain's 4.
#[test]
fn bundle_openconnect_dylib_cap() {
    for (extra, code) in [(249_usize, 0), (250, 1)] {
        let fx = Fx::new(&Opts::default());
        let b = fx.brew();
        let base = fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib");
        let mut libs = Vec::new();
        for i in 0..extra {
            let f = fx.cellar("gmp", "6.3.0").join(format!("lib/g{i:03}.dylib"));
            fs::copy(&base, &f).unwrap();
            sh(
                "install_name_tool",
                &[
                    "-id",
                    &format!("{}/opt/gmp/lib/g{i:03}.dylib", b.display()),
                    f.to_str().unwrap(),
                ],
            );
            libs.push(f.to_str().unwrap().to_owned());
        }
        let bin = fx.cellar("openconnect", "9.21").join("bin/openconnect");
        let main = fx.tmp.path().join("main.c");
        let x = fx
            .cellar("openconnect", "9.21")
            .join("lib/libopenconnect.5.dylib");
        let mut args = vec![
            "-Wl,-headerpad_max_install_names".to_owned(),
            main.to_str().unwrap().to_owned(),
            x.to_str().unwrap().to_owned(),
            "-Wl,-rpath,@loader_path/../lib".to_owned(),
            "-o".to_owned(),
            bin.to_str().unwrap().to_owned(),
        ];
        args.extend(libs.iter().cloned());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        sh("cc", &refs);
        let out = fx.run();
        exit(&out, code, &format!("{} dylibs", extra + 4));
        if code == 1 {
            assert!(
                text(&out.stderr).contains("more than 253 dylibs"),
                "{}",
                text(&out.stderr)
            );
        } else {
            assert_eq!(fs::read_dir(fx.out().join("lib")).unwrap().count(), 253);
        }
    }
}

/// T68: the vpnc-script missing, a symlink outside brew, or a directory fails the step.
#[test]
fn bundle_openconnect_vpnc_script_shapes() {
    type Plant = fn(&Fx, &Path);
    let rows: Vec<(&str, Plant, &str)> = vec![
        (
            "missing",
            |_, s| fs::remove_file(s).unwrap(),
            "vpnc-script missing",
        ),
        (
            "a symlink outside brew",
            |fx, s| {
                let out = fx.tmp.path().join("outside-script");
                fs::write(&out, "#!/bin/sh\n").unwrap();
                fs::remove_file(s).unwrap();
                symlink(&out, s).unwrap();
            },
            "vpnc-script resolves outside",
        ),
        (
            "a directory",
            |_, s| {
                fs::remove_file(s).unwrap();
                fs::create_dir(s).unwrap();
            },
            "vpnc-script is not a regular file",
        ),
    ];
    for (name, plant, want) in rows {
        let fx = Fx::new(&Opts::default());
        plant(&fx, &fx.brew().join("etc/vpnc/vpnc-script"));
        let out = fx.run();
        exit(&out, 1, name);
        assert!(
            text(&out.stderr).contains(want),
            "{name}: {}",
            text(&out.stderr)
        );
        assert!(!fx.out().exists(), "{name}");
    }
}

/// Installs `tree` with the debug Helper into `<root>/Library/PrivilegedHelperTools/<id>/openconnect`
/// (owner: the test user) and returns the installed `bin/openconnect`.
fn install(tree: &Path, root: &Path) -> PathBuf {
    fs::create_dir_all(root.join("Library/PrivilegedHelperTools")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_helper"))
        .args(["--install-openconnect", tree.to_str().unwrap()])
        .args(["--test-install-root", root.to_str().unwrap()])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&out, 0, "helper --install-openconnect");
    assert!(
        text(&out.stdout).starts_with("helper: openconnect copy installed ("),
        "{}",
        text(&out.stdout)
    );
    root.join(format!(
        "Library/PrivilegedHelperTools/{ID}/openconnect/bin/openconnect"
    ))
}

/// T70 (AC5, fixture): the installed copy runs `--version` with an empty environment plus PATH,
/// its dylibs loading from the copy through `@loader_path`, with the fake Homebrew and the bundle
/// tree deleted.
#[test]
fn installed_copy_runs_without_homebrew() {
    let fx = Fx::new(&Opts::default());
    exit(&fx.run(), 0, "bundle");
    let root = fx.tmp.path().join("root");
    let bin = install(&fx.out(), &root);
    fs::remove_dir_all(fx.p()).unwrap();
    fs::remove_dir_all(fx.out()).unwrap();
    let out = Command::new(&bin)
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&out, 0, "--version");
    assert_eq!(text(&out.stdout), "OpenConnect version v9.21\n");
}

/// T80 (run part, ADR 0015): with the hardened runtime, the ad-hoc `bin/openconnect` loads its
/// ad-hoc dylibs only with `disable-library-validation`; without it dyld refuses them.
#[test]
fn runtime_signed_copy_needs_library_validation_off() {
    let fx = Fx::new(&Opts::default());
    exit(&fx.run(), 0, "bundle");
    let root = fx.out();
    for e in fs::read_dir(root.join("lib")).unwrap() {
        let f = e.unwrap().path();
        sh(
            "codesign",
            &[
                "--force",
                "--options",
                "runtime",
                "--sign",
                "-",
                f.to_str().unwrap(),
            ],
        );
    }
    let bin = root.join("bin/openconnect");
    let run = || {
        Command::new(&bin)
            .arg("--version")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stderr(Stdio::null())
            .output()
            .unwrap()
    };
    sh(
        "codesign",
        &[
            "--force",
            "--options",
            "runtime",
            "--sign",
            "-",
            bin.to_str().unwrap(),
        ],
    );
    assert_ne!(
        run().status.code(),
        Some(0),
        "loaded without disable-library-validation"
    );
    let ents = repo().join("packaging/openconnect.entitlements");
    sh(
        "codesign",
        &[
            "--force",
            "--options",
            "runtime",
            "--entitlements",
            ents.to_str().unwrap(),
            "--sign",
            "-",
            bin.to_str().unwrap(),
        ],
    );
    exit(&run(), 0, "with disable-library-validation");
}

/// T71 (AC5, real Homebrew; run explicitly): the host's Homebrew openconnect, bundled and
/// installed, runs `--version` 9.x with an empty environment plus PATH while `sandbox-exec`
/// denies every read under /opt/homebrew and /usr/local, the bundle tree deleted.
#[test]
#[ignore = "needs Homebrew openconnect; run with --run-ignored"]
fn real_homebrew_openconnect_runs_hidden() {
    let tmp = tempfile::tempdir().unwrap();
    let out_dir = tmp.path().join("tree");
    let out = Command::new("bash")
        .arg(repo().join("packaging/bundle-openconnect.sh"))
        .args(["--out", out_dir.to_str().unwrap()])
        .args(["--notices", tmp.path().join("N.md").to_str().unwrap()])
        .output()
        .unwrap();
    exit(&out, 0, "bundle");
    assert!(
        out_dir.join("bin/openconnect").is_file(),
        "skipped: {}",
        text(&out.stdout)
    );
    let root = tmp.path().join("root");
    let bin = install(&out_dir, &root);
    fs::remove_dir_all(&out_dir).unwrap();
    let profile = tmp.path().join("deny.sb");
    fs::write(&profile, "(version 1)\n(allow default)\n(deny file-read* (subpath \"/opt/homebrew\") (subpath \"/usr/local\"))\n").unwrap();
    let run = Command::new("/usr/bin/sandbox-exec")
        .arg("-f")
        .arg(&profile)
        .arg(&bin)
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&run, 0, "--version");
    assert!(
        text(&run.stdout).starts_with("OpenConnect version v9."),
        "{}",
        text(&run.stdout)
    );
}

/// T44 (task 031): `--install-openconnect` without root and without `--test-install-root` exits
/// 2 with `must run as root`, writing nothing; a refused source exits 1 naming the reason; a
/// relative path or a daemon flag beside it exits 2 (clap).
#[test]
fn install_cli_exit_codes() {
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_helper"))
            .args(args)
            .env_clear()
            .output()
            .unwrap()
    };
    let out = run(&["--install-openconnect", tmp.path().to_str().unwrap()]);
    exit(&out, 2, "not root");
    assert_eq!(
        text(&out.stderr),
        "helper: --install-openconnect must run as root\n"
    );
    let root = tmp.path().join("root");
    fs::create_dir_all(root.join("Library/PrivilegedHelperTools")).unwrap();
    let empty = tmp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let out = run(&[
        "--install-openconnect",
        empty.to_str().unwrap(),
        "--test-install-root",
        root.to_str().unwrap(),
    ]);
    exit(&out, 1, "empty source");
    assert!(
        text(&out.stderr).starts_with("helper: source layout refused"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(
        fs::read_dir(root.join("Library/PrivilegedHelperTools"))
            .unwrap()
            .count(),
        0,
        "nothing written: the source is checked first"
    );
    exit(&run(&["--install-openconnect", "rel"]), 2, "relative");
    exit(
        &run(&["--install-openconnect", "/x", "--allowed-uid", "501"]),
        2,
        "daemon flag",
    );
}
