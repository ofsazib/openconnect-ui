//! `packaging/bundle-openconnect.sh` (task 031: T60–T71) against a fake Homebrew built here with
//! `cc` under a temp prefix (`<p>/opt/homebrew`: `Cellar/<formula>/<version>/…`, `opt/<formula>`
//! links, `bin/openconnect`, `etc/vpnc/vpnc-script` and a stub `bin/brew` printing
//! `<p>/brewinfo.json`), then the installed copy (`helper --install-openconnect
//! --test-install-root`) run with Homebrew gone. The fixture's formulae carry real names
//! (openconnect, gnutls, nettle, gmp) so the committed licence map applies.
//! `Opts.a_formula` (default gnutls) renames liba's formula (034.03: p11-kit). The snapshot tests
//! (task 034.03; task 034.05: the snapshot `scripts/release/brew-install.mjs` writes from the lock)
//! set `RUNNER_TEMP` and `OCUI_BREW_SNAPSHOT`; every other test runs with
//! `OCUI_BREW_SNAPSHOT` removed (local mode, `brew info`).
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
    /// liba's Cellar version.
    a_version: &'static str,
    /// liba's formula (`gnutls` or `p11-kit`: each has a row in the committed licence map).
    a_formula: &'static str,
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
            a_formula: "gnutls",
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
        // gnutls (or o.a_formula): liba.1.dylib, loads @rpath/libb with an absolute brew rpath.
        let af = o.a_formula;
        let a_out = self.cellar(af, o.a_version).join("lib/liba.1.dylib");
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
            &format!("{b}/opt/{af}/lib/liba.1.dylib"),
            &a_src,
            &[b_out.to_str().unwrap(), &rpath],
        );
        self.opt(af, o.a_version);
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
            (af, licence_of(af), o.a_version),
            ("nettle", "GPL-2.0-or-later OR LGPL-3.0-or-later", "4.0"),
            ("gmp", "LGPL-3.0-or-later OR GPL-2.0-or-later", "6.3.0"),
        ]);
    }

    /// Writes the stub `brew info --json=v2` answer: (name, licence, stable version).
    fn info(&self, formulae: &[(&str, &str, &str)]) {
        fs::write(
            self.p().join("brewinfo.json"),
            info_json(formulae, "").to_string(),
        )
        .unwrap();
    }

    fn run(&self) -> Output {
        self.run_with_prefix(&self.p())
    }

    fn run_with_prefix(&self, prefix: &Path) -> Output {
        self.run_env(prefix, &[])
    }

    /// Runs the step with `OCUI_BREW_SNAPSHOT` removed, then each (name, value) set (`None`
    /// removes it).
    fn run_env(&self, prefix: &Path, env: &[(&str, Option<&str>)]) -> Output {
        let mut c = Command::new("bash");
        c.arg(repo().join("packaging/bundle-openconnect.sh"))
            .args(["--out", self.out().to_str().unwrap()])
            .args(["--notices", self.notices().to_str().unwrap()])
            .args(["--prefix", prefix.to_str().unwrap()])
            .env_remove("OCUI_BREW_SNAPSHOT");
        for (k, v) in env {
            match v {
                Some(v) => c.env(k, v),
                None => c.env_remove(k),
            };
        }
        c.output().unwrap()
    }
}

/// The licence the committed map gives each fixture formula.
fn licence_of(f: &str) -> &'static str {
    match f {
        "openconnect" => "LGPL-2.1-only",
        "gnutls" => "LGPL-2.1-or-later AND GPL-3.0-only",
        "nettle" => "GPL-2.0-or-later OR LGPL-3.0-or-later",
        "gmp" => "LGPL-3.0-or-later OR GPL-2.0-or-later",
        "p11-kit" => "BSD-3-Clause",
        // Task 034.04: a formula without a row in packaging/bundled-licences.txt.
        "ocui-test-formula" => "MIT",
        other => panic!("no fixture licence for {other}"),
    }
}

/// A `brew info --json=v2` document: (name, licence, stable version) each, installed at stable,
/// source URL `https://example.invalid/<url_dir><name>-<stable>.tar.gz`.
fn info_json(formulae: &[(&str, &str, &str)], url_dir: &str) -> serde_json::Value {
    let list: Vec<serde_json::Value> = formulae
        .iter()
        .map(|(n, l, v)| {
            serde_json::json!({
                "name": n,
                "license": l,
                "versions": { "stable": v },
                "installed": [{ "version": v }],
                "urls": { "stable": { "url": format!("https://example.invalid/{url_dir}{n}-{v}.tar.gz") } }
            })
        })
        .collect();
    serde_json::json!({ "formulae": list })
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
            "etc/gnutls-config",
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
    // T10 (task 031.02): the priority file is packaging/gnutls-config, a regular 0644 file.
    assert_eq!(
        fs::read(root.join("etc/gnutls-config")).unwrap(),
        fs::read(repo().join("packaging/gnutls-config")).unwrap()
    );
    assert!(
        fs::symlink_metadata(root.join("etc/gnutls-config"))
            .unwrap()
            .file_type()
            .is_file()
    );
    for (rel, mode) in [
        ("bin/openconnect", 0o755),
        ("etc/gnutls-config", 0o644),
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

/// T10 (task 031.02): `packaging/gnutls-config` sets nothing (every line empty or a comment);
/// a copy of the packaging directory whose `gnutls-config` is missing, a symlink, or holds a
/// setting line fails the step, naming it, with `--out` absent.
#[test]
fn bundle_openconnect_gnutls_config_shapes() {
    let committed = fs::read_to_string(repo().join("packaging/gnutls-config")).unwrap();
    assert_ne!(committed, "");
    for line in committed.lines() {
        assert!(line.is_empty() || line.starts_with('#'), "{line}");
    }
    type Shape = fn(&Path);
    let rows: [(&str, Shape, &str); 4] = [
        (
            "missing",
            |f| fs::remove_file(f).unwrap(),
            "gnutls-config missing or not a regular file",
        ),
        (
            "a symlink",
            |f| {
                fs::remove_file(f).unwrap();
                symlink("/etc/hosts", f).unwrap();
            },
            "gnutls-config missing or not a regular file",
        ),
        (
            "a section line",
            |f| fs::write(f, "# c\n[overrides]\n").unwrap(),
            "gnutls-config holds a line that is neither empty nor a comment",
        ),
        (
            "an indented setting",
            |f| fs::write(f, " disabled-version = tls1.3\n").unwrap(),
            "gnutls-config holds a line that is neither empty nor a comment",
        ),
    ];
    for (name, shape, want) in rows {
        let fx = Fx::new(&Opts::default());
        let pk = fx.tmp.path().join("pk/packaging");
        fs::create_dir_all(&pk).unwrap();
        for e in fs::read_dir(repo().join("packaging")).unwrap() {
            let e = e.unwrap();
            if e.file_type().unwrap().is_file() {
                fs::copy(e.path(), pk.join(e.file_name())).unwrap();
            }
        }
        shape(&pk.join("gnutls-config"));
        let out = Command::new("bash")
            .arg(pk.join("bundle-openconnect.sh"))
            .args(["--out", fx.out().to_str().unwrap()])
            .args(["--notices", fx.notices().to_str().unwrap()])
            .args(["--prefix", fx.p().to_str().unwrap()])
            .output()
            .unwrap();
        exit(&out, 1, name);
        assert!(
            text(&out.stderr).contains(want),
            "{name}: {}",
            text(&out.stderr)
        );
        assert!(!fx.out().exists(), "{name}");
    }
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
        // Review round 2 F1: the Data volume and firmlinked dirs are not the sealed system volume.
        (
            "/System/Volumes/Data<tmp> (a real dylib there)",
            |fx, ocx| {
                let evil = fx.tmp.path().join("evil/libevil.dylib");
                fs::create_dir_all(evil.parent().unwrap()).unwrap();
                fs::copy(fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib"), &evil).unwrap();
                let real = fs::canonicalize(&evil).unwrap();
                change(fx, ocx, &format!("/System/Volumes/Data{}", real.display()))
            },
        ),
        ("/System/Volumes/Data/Users/Shared", |fx, ocx| {
            change(fx, ocx, "/System/Volumes/Data/Users/Shared/x.dylib")
        }),
        ("/System/Volumes/Data/opt/homebrew", |fx, ocx| {
            change(fx, ocx, "/System/Volumes/Data/opt/homebrew/lib/x.dylib")
        }),
        ("/System/Library/Caches (firmlink)", |fx, ocx| {
            change(fx, ocx, "/System/Library/Caches/x.dylib")
        }),
        ("/System outside Library/Frameworks", |fx, ocx| {
            change(fx, ocx, "/System/ocui-test-defined/x.dylib")
        }),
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

/// T60b (review round 2 F1, the reviewer's probe): `check_load_graph` refuses a bundled dylib
/// whose `LC_LOAD_DYLIB` names a file on the Data volume through `/System/Volumes/Data/…`.
#[test]
fn check_load_graph_refuses_data_volume_dependency() {
    let tmp = tempfile::tempdir().unwrap();
    let w = fs::canonicalize(tmp.path()).unwrap();
    let wd = w.display();
    for d in ["tree/bin", "tree/lib", "dep"] {
        fs::create_dir_all(w.join(d)).unwrap();
    }
    let src = |n: &str, body: &str| {
        let p = w.join(n);
        fs::write(&p, body).unwrap();
        p.to_str().unwrap().to_owned()
    };
    let evil_id = format!("/System/Volumes/Data{wd}/dep/libevil.dylib");
    let evil = w.join("dep/libevil.dylib");
    Fx::dylib(
        &evil,
        &evil_id,
        Path::new(&src("evil.c", "int evil(void) { return 1; }\n")),
        &[],
    );
    let gmp = w.join("tree/lib/libgmp.10.dylib");
    Fx::dylib(
        &gmp,
        "@loader_path/libgmp.10.dylib",
        Path::new(&src(
            "g.c",
            "int evil(void); int g(void) { return evil(); }\n",
        )),
        &[evil.to_str().unwrap()],
    );
    let bin = w.join("tree/bin/openconnect");
    Fx::cc(&[
        &src("m.c", "int g(void); int main(void) { return g() - 1; }\n"),
        gmp.to_str().unwrap(),
        "-o",
        bin.to_str().unwrap(),
    ]);
    sh(
        "install_name_tool",
        &[
            "-change",
            "@loader_path/libgmp.10.dylib",
            "@loader_path/../lib/libgmp.10.dylib",
            bin.to_str().unwrap(),
        ],
    );
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!(
            ". '{}'; check_load_graph \"$1\"",
            repo().join("packaging/lib.sh").display()
        ))
        .arg("_")
        .arg(w.join("tree"))
        .output()
        .unwrap();
    exit(&out, 1, "check_load_graph");
    assert!(
        text(&out.stdout).contains(&format!(
            "lib/libgmp.10.dylib: loads {evil_id} (outside the bundle)"
        )),
        "{}",
        text(&out.stdout)
    );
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
        "| etc/gnutls-config | openconnect-ui |",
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
        8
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
    // Malformed brew info JSON (local mode, task 034.03 AC2): no formula is found, the step fails.
    let fx = Fx::new(&Opts::default());
    fs::write(fx.p().join("brewinfo.json"), "nope").unwrap();
    let out = fx.run();
    exit(&out, 1, "malformed brew info");
    assert!(
        text(&out.stderr).contains("brew info has no formula openconnect"),
        "{}",
        text(&out.stderr)
    );
    assert!(!fx.notices().exists() && !fx.out().exists());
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
    const DLOPEN: &str =
        "#include <dlfcn.h>\nvoid *l(void) { return dlopen((const char *)0, 0); }\n";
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

/// Occurrences of `needle` in `hay`.
fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// T72 (rounds 2-4, G9): a run holding a `/` in a bundled Mach-O fails the step unless it is, as a
/// whole, /System/ocui-none or a system path, plain (task 034.02), or a `keep` row of its own file in
/// `packaging/bundled-paths.txt`; every section that holds file bytes is read but the listed code
/// sections (`lib.sh CODE_SECTIONS` with the instruction flags; task 034.01) (cstring,
/// `__TEXT,__const`, `__DATA,__data`).
#[test]
fn bundle_openconnect_compiled_in_paths() {
    let rows: Vec<(&str, Opts, Option<&str>)> = vec![
        (
            "test-defined path in liba's cstrings (default branch)",
            Opts {
                a_extra: "const char *p = \"/ocui-test-defined/never/listed\";\n",
                ..Opts::default()
            },
            Some(
                "lib/liba.1.dylib: compiled-in path /ocui-test-defined/never/listed is not in bundled-paths.txt",
            ),
        ),
        (
            "brew path in a __TEXT,__const array",
            Opts {
                a_extra: "const char p[] = \"/opt/homebrew/etc/evil/x\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /opt/homebrew/etc/evil/x is not in bundled-paths.txt"),
        ),
        (
            "brew path in a __DATA,__data array",
            Opts {
                a_extra: "char p[] = \"/opt/homebrew/var/evil/x\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /opt/homebrew/var/evil/x is not in bundled-paths.txt"),
        ),
        (
            "two-component path in a __TEXT,__const array (rule b)",
            Opts {
                a_extra: "const char p[] = \"/ocui-test-defined/const/x\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /ocui-test-defined/const/x is not in bundled-paths.txt"),
        ),
        (
            "one-component non-root path in cstrings is plain (task 034.02)",
            Opts {
                a_extra: "const char *p = \"/ocui1\";\n",
                ..Opts::default()
            },
            None,
        ),
        (
            "one-component non-root run in a __TEXT,__const array is plain (task 034.02)",
            Opts {
                a_extra: "const char p[] = \"/ocui1\";\n",
                ..Opts::default()
            },
            None,
        ),
        (
            "one-component root entry in cstrings (task 034.02)",
            Opts {
                a_extra: "const char *p = \"/Users\";\n",
                ..Opts::default()
            },
            Some("lib/liba.1.dylib: compiled-in path /Users is not in bundled-paths.txt"),
        ),
        (
            "one-component root entry, letter case folded (task 034.02)",
            Opts {
                a_extra: "const char p[] = \"/TMP\";\n",
                ..Opts::default()
            },
            Some("lib/liba.1.dylib: compiled-in path /TMP is not in bundled-paths.txt"),
        ),
        (
            "volfs path after a prefix in cstrings (review r3 F1)",
            Opts {
                a_extra: "const char *p = \"module: /.vol/16777233/130372979\";\n",
                ..Opts::default()
            },
            Some(
                "lib/liba.1.dylib: compiled-in path module: /.vol/16777233/130372979 is not in bundled-paths.txt",
            ),
        ),
        (
            "volfs path in a __TEXT,__const array (review r3 F1)",
            Opts {
                a_extra: "const char p[] = \"x=/.vol/1/2\";\n",
                ..Opts::default()
            },
            Some("lib/liba.1.dylib: compiled-in path x=/.vol/1/2 is not in bundled-paths.txt"),
        ),
        (
            "home path",
            Opts {
                a_extra: "const char *p = \"~/.config/ocui-test/x\";\n",
                ..Opts::default()
            },
            Some("compiled-in path ~/.config/ocui-test/x is not in bundled-paths.txt"),
        ),
        (
            "brew inside a longer string",
            Opts {
                a_extra: "const char *p = \"PATH=/opt/homebrew/bin\";\n",
                ..Opts::default()
            },
            Some("compiled-in path PATH=/opt/homebrew/bin is not in bundled-paths.txt"),
        ),
        (
            "path after a newline",
            Opts {
                a_extra: "const char *p = \"abc\\n/ocui-test-defined/x/y\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /ocui-test-defined/x/y is not in bundled-paths.txt"),
        ),
        (
            "system prefix with ..",
            Opts {
                a_extra: "const char *p = \"/usr/lib/../../tmp/x\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /usr/lib/../../tmp/x is not in bundled-paths.txt"),
        ),
        (
            "keep row of another file",
            Opts {
                a_extra: "const char *p = \"/dev/urandom\";\n",
                ..Opts::default()
            },
            Some("lib/liba.1.dylib: compiled-in path /dev/urandom is not in bundled-paths.txt"),
        ),
        (
            "patch row of another file",
            Opts {
                a_extra: "const char *p = \"/opt/homebrew/etc/pkcs11/modules\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /opt/homebrew/etc/pkcs11/modules is not in bundled-paths.txt"),
        ),
        (
            "<v> that is ..",
            Opts {
                ocx_extra: "const char *l = \"/opt/homebrew/Cellar/openconnect/../share/locale\";\n",
                ..Opts::default()
            },
            Some(
                "lib/libopenconnect.5.dylib: compiled-in path /opt/homebrew/Cellar/openconnect/../share/locale is not in bundled-paths.txt",
            ),
        ),
        (
            "whole-run sealed system paths",
            Opts {
                a_extra: "const char *p = \"/usr/lib/libz.1.dylib\";\nconst char *q = \"/System/ocui-none\";\n",
                ..Opts::default()
            },
            None,
        ),
        (
            "/System/Library/x is no system_path: refused without a row",
            Opts {
                a_extra: "const char *q = \"/System/Library/x\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /System/Library/x is not in bundled-paths.txt"),
        ),
        (
            "Data volume /private/tmp (review r2 F1)",
            Opts {
                a_extra: "const char *p = \"/System/Volumes/Data/private/tmp/x\";\n",
                ..Opts::default()
            },
            Some(
                "lib/liba.1.dylib: compiled-in path /System/Volumes/Data/private/tmp/x is not in bundled-paths.txt",
            ),
        ),
        (
            "Data volume /Users/Shared (review r2 F1)",
            Opts {
                a_extra: "const char *p = \"/System/Volumes/Data/Users/Shared/evil.module\";\n",
                ..Opts::default()
            },
            Some(
                "compiled-in path /System/Volumes/Data/Users/Shared/evil.module is not in bundled-paths.txt",
            ),
        ),
        (
            "Data volume p11-kit module dir (review r2 F1)",
            Opts {
                a_extra: "const char *p = \"/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules\";\n",
                ..Opts::default()
            },
            Some(
                "compiled-in path /System/Volumes/Data/opt/homebrew/etc/pkcs11/modules is not in bundled-paths.txt",
            ),
        ),
        (
            "root after a prefix (review r2 F1)",
            Opts {
                a_extra: "const char *p = \"module: /tmp/x/evil.dylib\";\n",
                ..Opts::default()
            },
            Some("compiled-in path module: /tmp/x/evil.dylib is not in bundled-paths.txt"),
        ),
        (
            "file URL (review r2 F1)",
            Opts {
                a_extra: "const char *p = \"file:///Users/Shared/evil.dylib\";\n",
                ..Opts::default()
            },
            Some("compiled-in path file:///Users/Shared/evil.dylib is not in bundled-paths.txt"),
        ),
        (
            "const array with a space (review r2 F1)",
            Opts {
                a_extra: "const char p[] = \"/Library/Application Support/x/evil.dylib\";\n",
                ..Opts::default()
            },
            Some(
                "compiled-in path /Library/Application Support/x/evil.dylib is not in bundled-paths.txt",
            ),
        ),
        (
            "const array colon list (review r2 F1)",
            Opts {
                a_extra: "const char p[] = \"/Users/Shared/a:/Users/Shared/b\";\n",
                ..Opts::default()
            },
            Some("compiled-in path /Users/Shared/a:/Users/Shared/b is not in bundled-paths.txt"),
        ),
        (
            "keep row of its own file",
            Opts {
                ocx_extra: "const char *l = \"/opt/homebrew/Cellar/openconnect/9.21/share/locale\";\n",
                ..Opts::default()
            },
            None,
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
    // A keep row leaves the bytes as they are.
    let fx = Fx::new(&Opts {
        ocx_extra: "const char *l = \"/opt/homebrew/Cellar/openconnect/9.21/share/locale\";\n",
        ..Opts::default()
    });
    exit(&fx.run(), 0, "keep");
    let lib = fs::read(fx.out().join("lib/libopenconnect.5.dylib")).unwrap();
    assert_eq!(
        count(
            &lib,
            b"/opt/homebrew/Cellar/openconnect/9.21/share/locale\0"
        ),
        1
    );
}

/// The byte runs task 034.01 reported from the Intel build (`/t`, `5/L`, `Xh/`, `</L`, `t/H`), each
/// between non-printable bytes, as a C array placed in section `sect`.
fn reported_runs_in(sect: &str) -> String {
    format!(
        "__attribute__((section(\"{sect}\"))) const unsigned char junk[] = {{0x90, '/', 't', 0x90, '5', '/', 'L', 0x90, 'X', 'h', '/', 0x90, '<', '/', 'L', 0x90, 't', '/', 'H', 0x90}};\n"
    )
}

/// B4 (task 034.01 AC3, repro): the reported runs in `__TEXT,__text` (a listed code section with
/// the instruction flags) are not read, so the bundle step passes.
#[test]
fn bundle_openconnect_code_bytes_pass() {
    let o = Opts {
        a_extra: Box::leak(reported_runs_in("__TEXT,__text").into_boxed_str()),
        ..Opts::default()
    };
    let fx = Fx::new(&o);
    exit(&fx.run(), 0, "code bytes");
    assert!(fx.out().join("lib/liba.1.dylib").exists());
}

/// B4b (task 034.01 AC3, other side; task 034.02): the same bytes in a data section are plain
/// (one name after `/` that is not an entry of `/`, or a relative word: the shape of 034.02's
/// `/S`) and pass; a two-name path in the same sections still needs a `keep` row.
#[test]
fn bundle_openconnect_data_bytes_plain_or_refused() {
    for sect in ["__TEXT,__const", "__DATA,__data"] {
        let o = Opts {
            a_extra: Box::leak(reported_runs_in(sect).into_boxed_str()),
            ..Opts::default()
        };
        let fx = Fx::new(&o);
        exit(&fx.run(), 0, sect);
        let konst = sect == "__TEXT,__const";
        let o = Opts {
            a_extra: Box::leak(
                runs_array("ocui_b4b", sect, konst, &["/ocui-test-defined/b4b"]).into_boxed_str(),
            ),
            ..Opts::default()
        };
        let fx = Fx::new(&o);
        let out = fx.run();
        exit(&out, 1, sect);
        assert!(
            text(&out.stderr).contains(
                "lib/liba.1.dylib: compiled-in path /ocui-test-defined/b4b is not in bundled-paths.txt"
            ),
            "{sect}: {}",
            text(&out.stderr)
        );
        assert!(!fx.out().exists(), "{sect}");
    }
}

/// B2 (task 034.01 AC2, §13, §8b G1 refused): real Homebrew paths not listed for the file fail the
/// bundle step in a cstring, with a trailing slash, in a `__TEXT,__const` and a `__DATA,__data`
/// array; nothing is written.
#[test]
fn bundle_openconnect_real_brew_paths_refused() {
    for (src, run) in [
        (
            "const char *p = \"/usr/local/etc/gnutls/config\";\n",
            "/usr/local/etc/gnutls/config",
        ),
        (
            "const char *p = \"/opt/homebrew/lib/libocui-evil.dylib\";\n",
            "/opt/homebrew/lib/libocui-evil.dylib",
        ),
        (
            "const char *p = \"/usr/local/Cellar/ocui-evil/1.0/lib/x\";\n",
            "/usr/local/Cellar/ocui-evil/1.0/lib/x",
        ),
        ("const char *p = \"/usr/local/etc/\";\n", "/usr/local/etc/"),
        (
            "const char *p = \"/opt/homebrew/lib/\";\n",
            "/opt/homebrew/lib/",
        ),
        (
            "const char p[] = \"/usr/local/etc/ocui/x\";\n",
            "/usr/local/etc/ocui/x",
        ),
        (
            "char p[] = \"/opt/homebrew/var/ocui/x\";\n",
            "/opt/homebrew/var/ocui/x",
        ),
    ] {
        let o = Opts {
            a_extra: src,
            ..Opts::default()
        };
        let fx = Fx::new(&o);
        let out = fx.run();
        exit(&out, 1, run);
        let w = format!("lib/liba.1.dylib: compiled-in path {run} is not in bundled-paths.txt");
        assert!(
            text(&out.stderr).contains(&w),
            "{run}: {}",
            text(&out.stderr)
        );
        assert!(!fx.out().exists(), "{run}");
    }
}

/// B3 (task 034.01 §13 "with a listed path → allowed"): in `libgnutls.30.dylib` the `keep` row
/// `<brew>/Cellar/gnutls/<v>/share/locale` admits the `/usr/local` form unchanged, and the `patch`
/// row `<brew>/etc/gnutls/config` admits `/usr/local/etc/gnutls/config` and overwrites it.
#[test]
fn bundle_openconnect_listed_usr_local_paths_allowed() {
    let o = Opts {
        ocx_name: "libgnutls.30.dylib",
        ocx_extra: "const char *l = \"/usr/local/Cellar/gnutls/3.8.14/share/locale\";\nconst char *c = \"/usr/local/etc/gnutls/config\";\n",
        ..Opts::default()
    };
    let fx = Fx::new(&o);
    exit(&fx.run(), 0, "listed");
    let bytes = fs::read(fx.out().join("lib/libgnutls.30.dylib")).unwrap();
    assert_eq!(
        count(&bytes, b"/usr/local/Cellar/gnutls/3.8.14/share/locale\0"),
        1
    );
    assert_eq!(count(&bytes, b"/usr/local/etc/gnutls/config"), 0);
    assert_eq!(count(&bytes, b"/System/ocui-none\0"), 1);
}

/// B8 (task 034.01, G1 default branch): a section the test defines (`__DATA,__ocui_q9`) is read,
/// and a test-defined path in it is refused.
#[test]
fn bundle_openconnect_test_defined_section_refused() {
    let o = Opts {
        a_extra: "__attribute__((section(\"__DATA,__ocui_q9\"))) const char q9[] = \"/ocui-test-defined/q9\";\n",
        ..Opts::default()
    };
    let fx = Fx::new(&o);
    let out = fx.run();
    exit(&out, 1, "q9");
    assert!(
        text(&out.stderr).contains(
            "lib/liba.1.dylib: compiled-in path /ocui-test-defined/q9 is not in bundled-paths.txt"
        ),
        "{}",
        text(&out.stderr)
    );
}

/// B10 (task 034.01 F5, G1 section rule): a section is skipped only when its name is on
/// `CODE_SECTIONS` and its flags have an instruction bit. Built dylibs: a test-defined
/// `pure_instructions` section, `__TEXT,__const` declared `pure_instructions` and `__DATA,__ocui_q9`
/// are read (the path in them refused); `__TEXT,__text` is not. With a stub `otool`: a listed name
/// without the flags and an unlisted name with them are listed; `__TEXT,__stubs` and
/// `__TEXT,__stub_helper` with the flags are skipped.
#[test]
fn macho_sections_skips_only_listed_code_sections() {
    for sect in [
        "__TEXT,__ocui_q9,regular,pure_instructions",
        "__TEXT,__const,regular,pure_instructions",
        "__DATA,__ocui_q9",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let c = format!("__asm__(\".section {sect}\\n.asciz \\\"/tmp/ocui-q9\\\"\\n\");\n");
        let out = lib_sh_c(dir.path(), &c, "", "check_paths tree list.txt");
        exit(&out, 1, sect);
        assert!(
            text(&out.stdout).contains(
                "lib/libx.dylib: compiled-in path /tmp/ocui-q9 is not in bundled-paths.txt"
            ),
            "{sect}: {}",
            text(&out.stdout)
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let c = "__asm__(\".section __TEXT,__text,regular,pure_instructions\\n.asciz \\\"/tmp/ocui-q9\\\"\\n\");\n";
    exit(
        &lib_sh_c(dir.path(), c, "", "check_paths tree list.txt"),
        0,
        "__TEXT,__text",
    );

    // Stub otool: one section per (segment, section, offset, flags).
    let rows = [
        ("__TEXT", "__text", 1000, "0x00000000"),
        ("__TEXT", "__ocui_q9", 2000, "0x80000400"),
        ("__TEXT", "__stubs", 3000, "0x80000408"),
        ("__TEXT", "__stub_helper", 4000, "0x80000400"),
        ("__TEXT", "__text", 5000, "0x80000400"),
        ("__DATA", "__ocui_q9", 6000, "0x00000400"),
        ("__TEXT", "__cstring", 7000, "0x00000002"),
    ];
    let out = stub_macho_sections(&stub_listing(&rows), 0);
    exit(&out, 0, "stub");
    assert_eq!(text(&out.stdout), "1000 16\n2000 16\n6000 16\n7000 16\n");
}

/// The bytes of the file `x` the stub-otool rows run on (every stub offset + size lies inside).
const STUB_FILE_SIZE: usize = 8192;

/// An `otool -l` listing (otool's exact key prefixes) of one segment holding one section per
/// (segment name, section name, offset, flags) row, each of size 0x10.
fn stub_listing(rows: &[(&str, &str, u32, &str)]) -> String {
    use std::fmt::Write as _;
    let mut listing = String::from("x:\nLoad command 1\n      cmd LC_SEGMENT_64\n");
    for (seg, sect, off, flags) in rows {
        write!(
            listing,
            "Section\n  sectname {sect}\n   segname {seg}\n      addr 0x0\n      size 0x10\n    offset {off}\n     align 2^0 (1)\n    reloff 0\n    nreloc 0\n     flags {flags}\n reserved1 0\n reserved2 0\n"
        )
        .unwrap();
    }
    listing
}

/// `macho_sections x` in a temp directory holding `x` (`STUB_FILE_SIZE` bytes) with a stub `otool`
/// that prints `listing` and exits `code`. A file `Q` there after the run means a section name
/// ran as a command.
fn stub_macho_sections(listing: &str, code: i32) -> Output {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("listing"), listing).unwrap();
    fs::write(dir.path().join("x"), vec![0u8; STUB_FILE_SIZE]).unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(
        bin.join("otool"),
        format!(
            "#!/bin/sh\ncat '{}'\nexit {code}\n",
            dir.path().join("listing").display()
        ),
    )
    .unwrap();
    fs::set_permissions(bin.join("otool"), fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!(
            ". '{}'; macho_sections x",
            repo().join("packaging/lib.sh").display()
        ))
        .current_dir(dir.path())
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    assert!(
        !dir.path().join("Q").exists(),
        "a section name ran as a command"
    );
    out
}

/// B13 (task 034.01 round 2, F1 of both reviews, stub otool): a section is on `CODE_SECTIONS` only
/// when its whole segment name and whole section name equal an entry's two halves; any other
/// name, with the instruction flags, is listed (read). Each row is one section at offset 2000
/// with flags 0x80000400; a listed `__TEXT,__text` at 1000 is the control (skipped).
#[test]
fn macho_sections_compares_whole_names() {
    let names = [
        ("__TEXT", "__text x"),
        ("__TEXT", "__stubs q"),
        ("__TEXT", "__stubs zz"),
        ("__TEXT", "__stub_helper z"),
        ("__TEXT", "__text\tq"),
        ("__TEXT", "__text "),
        ("__TEXT", " __text"),
        ("__TEXT", "__textx"),
        ("__TEXT", "__TEXT,__text"),
        ("__TEXT", "__text __TEXT,__stubs"),
        ("__TEXT", ""),
        ("__TEXT x", "__text"),
        ("__TEXT\tx", "__stubs"),
        ("__TEXT (does not match segment)", "__text"),
        ("__TEXT x (does not match segment)", "__text"),
        ("__DATA", "__text"),
        ("__TEXT,__text", "__stubs"),
        ("", "__text"),
        ("__text", "__TEXT"),
    ];
    for (seg, sect) in names {
        let rows = [
            ("__TEXT", "__text", 1000, "0x80000400"),
            (seg, sect, 2000, "0x80000400"),
        ];
        let out = stub_macho_sections(&stub_listing(&rows), 0);
        exit(&out, 0, sect);
        assert_eq!(text(&out.stdout), "2000 16\n", "({seg:?},{sect:?})");
    }
}

/// B14 (task 034.01 round 2, F1 class: anything otool prints off its grammar is read): a listing
/// whose section blocks do not parse, an otool failure, or a section past the end of the file
/// gives the one line `0 <file size>` (the whole file is read). Section names holding a newline
/// (the line after the name is then not otool's next key) and a name that would put an arithmetic
/// expression in the flags field are among them; neither runs as a command (no file `Q`).
#[test]
fn macho_sections_reads_whole_file_off_grammar() {
    let good = stub_listing(&[("__TEXT", "__text", 1000, "0x80000400")]);
    let whole = format!("0 {STUB_FILE_SIZE}\n");
    let cases: Vec<(&str, String, i32)> = vec![
        (
            "newline in sectname",
            good.replace("  sectname __text\n", "  sectname __text\nx\n"),
            0,
        ),
        (
            "newline in segname",
            good.replace("   segname __TEXT\n", "   segname __TEXT\n\n"),
            0,
        ),
        (
            "flags line injected by a name",
            good.replace("  sectname __text\n", "  sectname \nflags x[$(:>Q)]\n"),
            0,
        ),
        (
            "offset not decimal",
            good.replace("    offset 1000\n", "    offset x[$(:>Q)]\n"),
            0,
        ),
        (
            "flags not hex",
            good.replace("     flags 0x80000400\n", "     flags x[$(:>Q)]\n"),
            0,
        ),
        (
            "size not hex",
            good.replace("      size 0x10\n", "      size 16\n"),
            0,
        ),
        (
            "size over 64 bits",
            good.replace("      size 0x10\n", "      size 0x10000000000000000\n"),
            0,
        ),
        (
            "missing offset line",
            good.replace("    offset 1000\n", ""),
            0,
        ),
        (
            "segname before sectname",
            good.replace(
                "  sectname __text\n   segname __TEXT\n",
                "   segname __TEXT\n  sectname __text\n",
            ),
            0,
        ),
        (
            "key with other spacing",
            good.replace("  sectname __text\n", " sectname __text\n"),
            0,
        ),
        (
            "listing ends inside a block",
            good[..good.find("     align").unwrap()].to_owned(),
            0,
        ),
        (
            "section past the end of the file",
            good.replace("    offset 1000\n", "    offset 8180\n"),
            0,
        ),
        (
            "size negative in 64-bit arithmetic",
            good.replace("      size 0x10\n", "      size 0xffffffffffffffff\n"),
            0,
        ),
        ("otool fails", good.clone(), 1),
    ];
    for (name, listing, code) in cases {
        let out = stub_macho_sections(&listing, code);
        exit(&out, 0, name);
        assert_eq!(text(&out.stdout), whole, "{name}");
    }
    // Control: the unchanged listing skips its listed code section.
    let out = stub_macho_sections(&good, 0);
    assert_eq!(text(&out.stdout), "", "control");
}

/// Builds `tree/lib/libx.dylib` in `dir` from a section `__TEXT,__ocui_pat` (`pure_instructions`)
/// holding `/tmp/ocui-sp`, then writes `sect` (and `seg`, when given) over that section's 16-byte
/// name fields in the load commands (NUL padded).
fn patched_dylib(dir: &Path, sect: &[u8], seg: Option<&[u8]>) {
    let c = "__asm__(\".section __TEXT,__ocui_pat,regular,pure_instructions\\n.asciz \\\"/tmp/ocui-sp\\\"\\n\");\n";
    exit(&lib_sh_c(dir, c, "", ":"), 0, "build");
    let lib = dir.join("tree/lib/libx.dylib");
    let mut b = fs::read(&lib).unwrap();
    let mut field = [0u8; 16];
    field[..10].copy_from_slice(b"__ocui_pat");
    let at: Vec<usize> = (0..4096 - 16).filter(|&i| b[i..i + 16] == field).collect();
    assert_eq!(at.len(), 1, "one __ocui_pat name field in the header");
    let put = |b: &mut Vec<u8>, i: usize, v: &[u8]| {
        assert!(v.len() <= 16);
        b[i..i + 16].fill(0);
        b[i..i + v.len()].copy_from_slice(v);
    };
    put(&mut b, at[0], sect);
    if let Some(seg) = seg {
        assert_eq!(&b[at[0] + 16..at[0] + 22], b"__TEXT");
        put(&mut b, at[0] + 16, seg);
    }
    fs::write(&lib, b).unwrap();
}

/// One B15 header-patched row: (section name, segment name if changed, refused).
type PatchRow = (&'static [u8], Option<&'static [u8]>, bool);

/// B15 (task 034.01 round 2, F1 of both reviews, built dylibs): `check_paths` refuses the path in
/// a section with the instruction flags whose name is not, as a whole, on `CODE_SECTIONS`, built by
/// the compiler (a section attribute, `.section` asm) or written into the header. Rows reading the
/// whole file (a name holding a newline, a name writing an arithmetic expression into the flags
/// line) are refused too and run nothing. Control: a section renamed to exactly `__TEXT,__text` is
/// skipped (exit 0), so the patching alone refuses nothing.
#[test]
fn check_paths_refuses_unlisted_code_section_names() {
    let line = "lib/libx.dylib: compiled-in path /tmp/ocui-sp is not in bundled-paths.txt";
    for sect in [
        "__TEXT,__text x",
        "__TEXT,__stubs q",
        "__TEXT,__stubs x",
        "__DATA,__text x",
        "__TEXT,__textx",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let c = format!(
            "__asm__(\".section {sect},regular,pure_instructions\\n.asciz \\\"/tmp/ocui-sp\\\"\\n\");\nint f(void) {{ return 1; }}\n"
        );
        let out = lib_sh_c(dir.path(), &c, "", "check_paths tree list.txt");
        exit(&out, 1, sect);
        assert!(
            text(&out.stdout).contains(line),
            "{sect}: {}",
            text(&out.stdout)
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let c = "__attribute__((section(\"__TEXT,__text x,regular,pure_instructions\"))) const char q[] = \"/usr/local/etc/gnutls/config\";\n";
    let out = lib_sh_c(dir.path(), c, "", "check_paths tree list.txt");
    exit(&out, 1, "attribute __text x");
    assert!(
        text(&out.stdout).contains(
            "lib/libx.dylib: compiled-in path /usr/local/etc/gnutls/config is not in bundled-paths.txt"
        ),
        "{}",
        text(&out.stdout)
    );

    let patched: [PatchRow; 10] = [
        (b"__text\tq", None, true),
        (b"__stubs zz", None, true),
        (b"__stub_helper z", None, true),
        (b"__text ", None, true),
        (b"__text", Some(b"__TEXT x"), true),
        (b"__stubs", Some(b"__TEXT\tx"), true),
        (b"__text\nx", None, true),
        (b"__text", Some(b"__TEXT\n"), true),
        (b"\nflags x[$(:>Q)]", None, true),
        (b"__text", None, false),
    ];
    for (sect, seg, refused) in patched {
        let dir = tempfile::tempdir().unwrap();
        patched_dylib(dir.path(), sect, seg);
        let out = Command::new("bash")
            .arg("-c")
            .arg(format!(
                ". '{}'; check_paths tree list.txt",
                repo().join("packaging/lib.sh").display()
            ))
            .current_dir(dir.path())
            .output()
            .unwrap();
        let name = format!(
            "{:?},{:?}",
            seg.map(String::from_utf8_lossy),
            String::from_utf8_lossy(sect)
        );
        assert!(
            !dir.path().join("Q").exists(),
            "{name}: a name ran as a command"
        );
        if refused {
            exit(&out, 1, &name);
            assert!(
                text(&out.stdout).contains(line),
                "{name}: {}",
                text(&out.stdout)
            );
        } else {
            exit(&out, 0, &name);
        }
    }
}

/// B12 (task 034.01): no row of `bundled-paths.txt` covers instruction bytes only (those sections
/// are not read, so such a row is dead).
#[test]
fn no_rows_for_instruction_sections_only() {
    let list = fs::read_to_string(repo().join("packaging/bundled-paths.txt")).unwrap();
    let dead: Vec<&str> = list
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter(|l| {
            l.split('\t').nth(3).is_some_and(|r| {
                r == "P6 __TEXT,__text" || r.starts_with("instruction bytes in __TEXT,__text")
            })
        })
        .collect();
    assert!(dead.is_empty(), "{dead:#?}");
}

/// The six compiled-in config and module paths of p11-kit 0.26.6 (probe R3), written here.
const P11_PATHS: [&str; 6] = [
    "/opt/homebrew/etc/pkcs11.conf",
    "~/.config/pkcs11/pkcs11.conf",
    "/opt/homebrew/etc/pkcs11/modules",
    "/opt/homebrew/etc/modules",
    "~/.config/pkcs11/modules",
    "/opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11",
];

const P11_SRC: &str = "const char *p11[] = {\"/opt/homebrew/etc/pkcs11.conf\", \"~/.config/pkcs11/pkcs11.conf\", \"/opt/homebrew/etc/pkcs11/modules\", \"/opt/homebrew/etc/modules\", \"~/.config/pkcs11/modules\", \"/opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11\"};\n";

/// gnutls 3.8.14's compiled-in CA file and system priority file (task 031.02), written here.
const GNUTLS_TLS_PATHS: [&str; 2] = [
    "/opt/homebrew/etc/gnutls/cert.pem",
    "/opt/homebrew/etc/gnutls/config",
];

const GNUTLS_TLS_SRC: &str = "const char *gtls[] = {\"/opt/homebrew/etc/gnutls/cert.pem\", \"/opt/homebrew/etc/gnutls/config\"};\n";

/// T9 (task 031.02, G4, §8b shapes 1-2 at build time): in a library named `libgnutls.30.dylib`
/// the CA file and priority file paths are overwritten with `/System/ocui-none` (NUL padded);
/// the file still verifies and loads. Red: with the two rows `keep`, both strings stay.
#[test]
fn bundle_openconnect_neutralises_gnutls_tls_paths() {
    let o = Opts {
        ocx_name: "libgnutls.30.dylib",
        ocx_extra: GNUTLS_TLS_SRC,
        ..Opts::default()
    };
    let fx = Fx::new(&o);
    let src = fs::read(
        fx.cellar("openconnect", "9.21")
            .join("lib/libgnutls.30.dylib"),
    )
    .unwrap();
    for p in GNUTLS_TLS_PATHS {
        assert_eq!(count(&src, p.as_bytes()), 1, "fixture holds {p}");
    }
    let out = fx.run();
    exit(&out, 0, "bundle");
    let lib = fx.out().join("lib/libgnutls.30.dylib");
    let bytes = fs::read(&lib).unwrap();
    for p in GNUTLS_TLS_PATHS {
        assert_eq!(count(&bytes, p.as_bytes()), 0, "{p} left");
    }
    assert_eq!(count(&bytes, b"/System/ocui-none\0"), 2);
    sh("codesign", &["--verify", "--strict", lib.to_str().unwrap()]);
    let run = Command::new(fx.out().join("bin/openconnect"))
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&run, 0, "--version");
}

/// T73 (round 2, F1): the `patch` rows of a library named `libp11-kit.0.dylib` are overwritten
/// with `/System/ocui-none` (NUL padded); the file still verifies and loads; a universal file
/// holding a `patch` string fails the step.
#[test]
fn bundle_openconnect_neutralises_p11kit_paths() {
    assert!(!Path::new("/System/ocui-none").exists());
    let o = Opts {
        ocx_name: "libp11-kit.0.dylib",
        ocx_extra: P11_SRC,
        ..Opts::default()
    };
    let fx = Fx::new(&o);
    let src = fs::read(
        fx.cellar("openconnect", "9.21")
            .join("lib/libp11-kit.0.dylib"),
    )
    .unwrap();
    for p in P11_PATHS {
        assert_eq!(count(&src, p.as_bytes()), 1, "fixture holds {p}");
    }
    let out = fx.run();
    exit(&out, 0, "bundle");
    let lib = fx.out().join("lib/libp11-kit.0.dylib");
    let bytes = fs::read(&lib).unwrap();
    for p in P11_PATHS {
        assert_eq!(count(&bytes, p.as_bytes()), 0, "{p} left");
    }
    assert_eq!(count(&bytes, b"/System/ocui-none\0"), 6);
    sh("codesign", &["--verify", "--strict", lib.to_str().unwrap()]);
    let run = Command::new(fx.out().join("bin/openconnect"))
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&run, 0, "--version");

    // The same library built universal (arm64 + x86_64): refused.
    let fx = Fx::new(&o);
    let x_out = fx
        .cellar("openconnect", "9.21")
        .join("lib/libp11-kit.0.dylib");
    let x86 = fx.tmp.path().join("x86.dylib");
    sh(
        "cc",
        &[
            "-arch",
            "x86_64",
            "-dynamiclib",
            "-mmacosx-version-min=13.0",
            "-Wl,-headerpad_max_install_names",
            "-Wl,-undefined,dynamic_lookup",
            "-install_name",
            "@rpath/libp11-kit.0.dylib",
            fx.tmp.path().join("x.c").to_str().unwrap(),
            "-o",
            x86.to_str().unwrap(),
        ],
    );
    let fat = fx.tmp.path().join("fat.dylib");
    sh(
        "lipo",
        &[
            "-create",
            x_out.to_str().unwrap(),
            x86.to_str().unwrap(),
            "-output",
            fat.to_str().unwrap(),
        ],
    );
    fs::copy(&fat, &x_out).unwrap();
    sh(
        "codesign",
        &["--force", "--sign", "-", x_out.to_str().unwrap()],
    );
    let out = fx.run();
    exit(&out, 1, "universal");
    assert!(
        text(&out.stderr).contains("lib/libp11-kit.0.dylib: cannot patch a universal file"),
        "{}",
        text(&out.stderr)
    );
    assert!(!fx.out().exists());
}

/// Builds `<tree>/lib/libx.dylib` holding `strings` (cstrings), writes `list` (a test-defined
/// `bundled-paths.txt`) and runs `lib.sh <function> <args…>` with `PATHS_BREW=/ocui-brew`.
fn lib_sh(dir: &Path, strings: &[&str], list: &str, call: &str) -> Output {
    use std::fmt::Write as _;
    let mut body = String::new();
    for (i, s) in strings.iter().enumerate() {
        writeln!(body, "const char *s{i} = \"{s}\";").unwrap();
    }
    lib_sh_c(dir, &body, list, call)
}

/// As [`lib_sh`], with `body` as the whole C source of `libx.dylib`.
fn lib_sh_c(dir: &Path, body: &str, list: &str, call: &str) -> Output {
    let tree = dir.join("tree");
    fs::create_dir_all(tree.join("lib")).unwrap();
    let c = dir.join("x.c");
    fs::write(&c, body).unwrap();
    sh(
        "cc",
        &[
            "-dynamiclib",
            c.to_str().unwrap(),
            "-o",
            tree.join("lib/libx.dylib").to_str().unwrap(),
        ],
    );
    fs::write(dir.join("list.txt"), list).unwrap();
    Command::new("bash")
        .arg("-c")
        .arg(format!(
            ". '{}'; {call}",
            repo().join("packaging/lib.sh").display()
        ))
        .current_dir(dir)
        .env("PATHS_BREW", "/ocui-brew")
        .output()
        .unwrap()
}

/// T74 (round 2, G9 lib.sh): the row kinds and template tokens of `bundled-paths.txt`, with
/// test-defined lists: a kind other than `patch` / `keep` matches nothing; `<brew>` stands for
/// `/opt/homebrew`, `/usr/local` and `PATHS_BREW`; `<v>` is one component; `patch_paths` refuses a
/// `patch` string shorter than /System/ocui-none and leaves a file without a match unchanged.
#[test]
fn bundled_paths_rows_and_tokens() {
    // (strings, list rows, want: None = check_paths passes, Some(line) = that line, exit 1)
    let rows: Vec<(&str, Vec<&str>, &str, Option<&str>)> = vec![
        (
            "unknown kind matches nothing",
            vec!["/ocui-test/x/y"],
            "libx.dylib\tallow\t/ocui-test/x/y\twhy\n",
            Some("lib/libx.dylib: compiled-in path /ocui-test/x/y is not in bundled-paths.txt"),
        ),
        (
            "keep row passes",
            vec!["/ocui-test/x/y"],
            "libx.dylib\tkeep\t/ocui-test/x/y\twhy\n",
            None,
        ),
        (
            "comment row is not a row",
            vec!["/ocui-test/x/y"],
            "# libx.dylib\tkeep\t/ocui-test/x/y\twhy\n",
            Some("compiled-in path /ocui-test/x/y is not in bundled-paths.txt"),
        ),
        (
            "<brew> = PATHS_BREW",
            vec!["/ocui-brew/Cellar/f/1.0/share"],
            "libx.dylib\tkeep\t<brew>/Cellar/f/<v>/share\twhy\n",
            None,
        ),
        (
            "<brew> = /usr/local",
            vec!["/usr/local/etc/gnutls/cert.pem"],
            "libx.dylib\tkeep\t<brew>/etc/gnutls/cert.pem\twhy\n",
            None,
        ),
        (
            "<brew> = /opt/homebrew",
            vec!["/opt/homebrew/etc/gnutls/cert.pem"],
            "libx.dylib\tkeep\t<brew>/etc/gnutls/cert.pem\twhy\n",
            None,
        ),
        (
            "<brew> is no other prefix",
            vec!["/ocui-other/etc/gnutls/cert.pem"],
            "libx.dylib\tkeep\t<brew>/etc/gnutls/cert.pem\twhy\n",
            Some("compiled-in path /ocui-other/etc/gnutls/cert.pem is not in bundled-paths.txt"),
        ),
        (
            "<v> of two components",
            vec!["/ocui-brew/Cellar/f/1.0/x/share"],
            "libx.dylib\tkeep\t<brew>/Cellar/f/<v>/share\twhy\n",
            Some("compiled-in path /ocui-brew/Cellar/f/1.0/x/share is not in bundled-paths.txt"),
        ),
        (
            "<v> empty",
            vec!["/ocui-brew/Cellar/f//share"],
            "libx.dylib\tkeep\t<brew>/Cellar/f/<v>/share\twhy\n",
            Some("compiled-in path /ocui-brew/Cellar/f//share is not in bundled-paths.txt"),
        ),
        (
            "row of another file",
            vec!["/ocui-test/x/y"],
            "liby.dylib\tkeep\t/ocui-test/x/y\twhy\n",
            Some("compiled-in path /ocui-test/x/y is not in bundled-paths.txt"),
        ),
        (
            "patch row left in place",
            vec!["/ocui-test/config/dir"],
            "libx.dylib\tpatch\t/ocui-test/config/dir\twhy\n",
            Some("lib/libx.dylib: compiled-in path /ocui-test/config/dir is not neutralised"),
        ),
    ];
    for (name, strings, list, want) in rows {
        let dir = tempfile::tempdir().unwrap();
        let out = lib_sh(dir.path(), &strings, list, "check_paths tree list.txt");
        match want {
            None => exit(&out, 0, name),
            Some(w) => {
                exit(&out, 1, name);
                assert!(
                    text(&out.stdout).contains(w),
                    "{name}: {}",
                    text(&out.stdout)
                );
            }
        }
    }
    // Rounds 3-4 (review rounds 2-3 F1): a run holding a `/`, anywhere, in any scanned section (task 034.01: not the listed code sections), passes
    // only by a `keep` row of its file, as plain (task 034.02) or as a whole-run /System/ocui-none
    // or system_path.
    // (C source, list, want)
    let nf = "is not in bundled-paths.txt";
    let c_rows: Vec<(&str, &str, Option<String>)> = vec![
        (
            "const char *p = \"module: /tmp/x/evil.dylib\";\n",
            "",
            Some(format!("compiled-in path module: /tmp/x/evil.dylib {nf}")),
        ),
        (
            "const char *p = \"file:///Users/Shared/evil.dylib\";\n",
            "",
            Some(format!(
                "compiled-in path file:///Users/Shared/evil.dylib {nf}"
            )),
        ),
        (
            "const char p[] = \"/Library/Application Support/x/evil.dylib\";\n",
            "",
            Some(format!(
                "compiled-in path /Library/Application Support/x/evil.dylib {nf}"
            )),
        ),
        (
            "const char p[] = \"/Users/Shared/a:/Users/Shared/b\";\n",
            "",
            Some(format!(
                "compiled-in path /Users/Shared/a:/Users/Shared/b {nf}"
            )),
        ),
        // Letter case: the file system is case-insensitive.
        (
            "const char *p = \"x=/USERS/Shared/x\";\n",
            "",
            Some(format!("compiled-in path x=/USERS/Shared/x {nf}")),
        ),
        // A non-printable byte before the path splits the run; it is not skipped.
        (
            "const char p[] = \"\\x01/Users/Shared/x\";\n",
            "",
            Some(format!("compiled-in path /Users/Shared/x {nf}")),
        ),
        (
            "const char *p = \"/System/Volumes/Data/private/tmp/x\";\n",
            "",
            Some(format!(
                "compiled-in path /System/Volumes/Data/private/tmp/x {nf}"
            )),
        ),
        // Round 4: a whole-run system_path passes without a row.
        (
            "const char *p = \"/System/Library/Frameworks/X.framework/X\";\n",
            "",
            None,
        ),
        (
            "const char *p = \"/System/Library/Frameworks/X.framework/X\";\n",
            "libx.dylib\tkeep\t/System/Library/Frameworks/X.framework/X\twhy\n",
            None,
        ),
        // Task 034.01 (ruling (ii), Known limit 2): bytes in a listed code section
        // (`__TEXT,__text` with the instruction flags) are not read; the same strings in a data
        // section are still refused.
        (
            "__attribute__((section(\"__TEXT,__text\"))) const char p[] = \"/Users/Shared/evil\";\n",
            "",
            None,
        ),
        (
            "__attribute__((section(\"__TEXT,__text\"))) const char p[] = \"/ocui-test/a/b\";\n",
            "",
            None,
        ),
        (
            "const char p[] = \"/Users/Shared/evil\";\n",
            "",
            Some(format!("compiled-in path /Users/Shared/evil {nf}")),
        ),
        (
            "const char p[] = \"/ocui-test/a/b\";\n",
            "",
            Some(format!("compiled-in path /ocui-test/a/b {nf}")),
        ),
        // The default arm: a test-defined root-holding string, no row / a keep row.
        (
            "const char *p = \"ocui-test-defined /private/ocui\";\n",
            "",
            Some(format!(
                "compiled-in path ocui-test-defined /private/ocui {nf}"
            )),
        ),
        (
            "const char *p = \"ocui-test-defined /private/ocui\";\n",
            "libx.dylib\tkeep\tocui-test-defined /private/ocui\twhy\n",
            None,
        ),
        (
            "const char *p = \"/System/ocui-none\";\nconst char *q = \"/usr/lib/libz.1.dylib\";\n",
            "",
            None,
        ),
        (
            "const char *p = \"/System/ocui-test-defined/x/y\";\n",
            "",
            Some(format!(
                "compiled-in path /System/ocui-test-defined/x/y {nf}"
            )),
        ),
    ];
    for (c, list, want) in c_rows {
        let dir = tempfile::tempdir().unwrap();
        let out = lib_sh_c(dir.path(), c, list, "check_paths tree list.txt");
        match want {
            None => exit(&out, 0, c),
            Some(w) => {
                exit(&out, 1, c);
                assert!(text(&out.stdout).contains(&w), "{c}: {}", text(&out.stdout));
            }
        }
    }
    // Round 4 (review round 3 F1, human ruling A): every run holding a `/`, in any scanned section (task 034.01),
    // passes only as a whole-run /System/ocui-none or system_path, plain (task 034.02), or by a
    // `keep` row of its file. The review's volfs shapes first, then the default arm with test-defined paths.
    let tx = "__attribute__((section(\"__TEXT,__text\"))) ";
    for (c, run) in [
        (
            "const char *p = \"module: /.vol/16777233/130372979\";\n".to_string(),
            "module: /.vol/16777233/130372979",
        ),
        (
            "const char p[] = \"x=/.vol/1/2\";\n".to_string(),
            "x=/.vol/1/2",
        ),
        ("const char p[] = \"/.vol/1/2\";\n".to_string(), "/.vol/1/2"),
        (
            "const char p[] = \"\\x01/.vol/1/2\";\n".to_string(),
            "/.vol/1/2",
        ),
        (
            "const char *p = \"/ocui-test-defined-r4/x\";\n".to_string(),
            "/ocui-test-defined-r4/x",
        ),
        (
            "const char *p = \"tmp/ocui-test-defined-r4\";\n".to_string(),
            "tmp/ocui-test-defined-r4",
        ),
        ("const char *p = \"/TMP/x\";\n".to_string(), "/TMP/x"),
        (
            "const char p[] = \"/.NOFOLLOW/x\";\n".to_string(),
            "/.NOFOLLOW/x",
        ),
        (
            "const char p[] = \"/.resolve/1/2\";\n".to_string(),
            "/.resolve/1/2",
        ),
        (
            "const char *p = \"module: /usr/lib/libz.1.dylib\";\n".to_string(),
            "module: /usr/lib/libz.1.dylib",
        ),
        (
            "const char *p = \"/System/ocui-none/x\";\n".to_string(),
            "/System/ocui-none/x",
        ),
        (
            "const char *p = \"/USR/LIB/libz.1.dylib\";\n".to_string(),
            "/USR/LIB/libz.1.dylib",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let out = lib_sh_c(dir.path(), &c, "", "check_paths tree list.txt");
        exit(&out, 1, &c);
        let w = format!("lib/libx.dylib: compiled-in path {run} {nf}");
        assert!(text(&out.stdout).contains(&w), "{c}: {}", text(&out.stdout));
    }
    // Task 034.02 (AC2): a relative word whose first name is not an entry of `/` and a single
    // name after `/` that is not one are plain (the shapes of the Intel build's `s/p`, `/JfB`).
    for c in [
        "const char *p = \"a/ocui-test-defined-r4\";\n",
        "const char p[] = \"x=/ocui-test-defined-r4\";\n",
        "const char p[] = \"/ocui1\";\n",
    ] {
        let dir = tempfile::tempdir().unwrap();
        exit(
            &lib_sh_c(dir.path(), c, "", "check_paths tree list.txt"),
            0,
            c,
        );
    }
    // Task 034.01 (ruling (ii), Known limit 2): round 4's volfs shapes placed in `__TEXT,__text`
    // (a listed code section with the instruction flags) are not read.
    for run in ["/.vol/1/2", "/.resolve/1/2"] {
        let dir = tempfile::tempdir().unwrap();
        let c = format!("{tx}const char p[] = \"{run}\";\n");
        exit(
            &lib_sh_c(dir.path(), &c, "", "check_paths tree list.txt"),
            0,
            &c,
        );
    }
    // system_path: the closed list of sealed-volume prefixes (/usr/lib/, /System/Library/
    // Frameworks/), every component [A-Za-z0-9._+-]+ and not . or ..
    for (p, ok) in [
        ("/usr/lib/libz.1.dylib", true),
        (
            "/System/Library/Frameworks/Security.framework/Versions/A/Security",
            true,
        ),
        ("/System/ocui-test-defined/x/y", false),
        ("/System/Volumes/Data/x/y", false),
        ("/System/Volumes/Data/usr/lib/x", false),
        ("/system/library/frameworks/x", false),
        ("/System/Library/Caches/x", false),
        ("/System/Library/x", false),
        ("/usr/lib/a:/tmp/b", false),
        ("/usr/lib/a b", false),
        ("/usr/lib/", false),
        ("/usr/lib/x/", false),
        ("/usr/lib//x", false),
        ("/usr/lib/./x", false),
        ("/usr/lib/../x", false),
        ("/usr/libexec/cups/x", false),
        ("/usr/local/lib/x", false),
        ("usr/lib/x", false),
    ] {
        let out = Command::new("bash")
            .arg("-c")
            .arg(format!(
                ". '{}'; system_path \"$1\"",
                repo().join("packaging/lib.sh").display()
            ))
            .arg("_")
            .arg(p)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok, "system_path {p}");
    }
    // patch_paths: a patch string shorter than /System/ocui-none (17 bytes) is refused.
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(
        dir.path(),
        &["/ocui-short/x"],
        "libx.dylib\tpatch\t/ocui-short/x\twhy\n",
        "patch_paths tree/lib/libx.dylib lib/libx.dylib list.txt",
    );
    exit(&out, 1, "short");
    assert!(
        text(&out.stdout)
            .contains("lib/libx.dylib: /ocui-short/x is shorter than /System/ocui-none"),
        "{}",
        text(&out.stdout)
    );
    // patch_paths: a patch row overwrites; no match leaves the bytes as they are.
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(
        dir.path(),
        &["/ocui-test/config/dir/long", "/ocui-test/kept/x"],
        "libx.dylib\tpatch\t/ocui-test/config/dir/long\twhy\nlibx.dylib\tkeep\t/ocui-test/kept/x\twhy\n",
        "cp tree/lib/libx.dylib before && patch_paths tree/lib/libx.dylib lib/libx.dylib list.txt && check_paths tree list.txt",
    );
    exit(&out, 0, "patch then check");
    let before = fs::read(dir.path().join("before")).unwrap();
    let after = fs::read(dir.path().join("tree/lib/libx.dylib")).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(count(&after, b"/ocui-test/config/dir/long"), 0);
    // 26 bytes become /System/ocui-none (17) + 9 NUL, then the string's own NUL.
    let mut want = b"/System/ocui-none".to_vec();
    want.extend([0u8; 10]);
    assert_eq!(count(&after, &want), 1);
    assert_eq!(count(&after, b"/ocui-test/kept/x\0"), 1);
    let diff: Vec<usize> = (0..before.len())
        .filter(|&i| before[i] != after[i])
        .collect();
    assert!(diff.len() <= "/ocui-test/config/dir/long".len(), "{diff:?}");
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(
        dir.path(),
        &["/ocui-test/kept/x"],
        "libx.dylib\tkeep\t/ocui-test/kept/x\twhy\n",
        "cp tree/lib/libx.dylib before && patch_paths tree/lib/libx.dylib lib/libx.dylib list.txt",
    );
    exit(&out, 0, "no patch match");
    assert_eq!(
        fs::read(dir.path().join("before")).unwrap(),
        fs::read(dir.path().join("tree/lib/libx.dylib")).unwrap()
    );
}

/// The first part of the P6 claim (`packaging/bundled-paths.txt` header) that `s` breaks, or
/// `None`: no printf conversion; no `$NAME/`, `${…}/` or `$(…)/`; no `~/`; every non-empty
/// suffix of `s` passes [`p6_suffix_fails`] (the Helper runs openconnect with cwd `/`).
fn p6_claim_fails(s: &str) -> Option<String> {
    let b = s.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'%' {
            let mut j = i + 1;
            while j < b.len() && b"-#0 +'0123456789.*".contains(&b[j]) {
                j += 1;
            }
            while j < b.len() && b"hlLqjzt".contains(&b[j]) {
                j += 1;
            }
            if j < b.len() && b"diouxXeEfFgGaAcspnCS@".contains(&b[j]) {
                return Some(format!("printf conversion at {i}"));
            }
        }
        if b[i] == b'$' {
            let close = match b.get(i + 1) {
                Some(b'{') => b[i + 1..]
                    .iter()
                    .position(|&c| c == b'}')
                    .map(|k| i + 1 + k),
                Some(b'(') => b[i + 1..]
                    .iter()
                    .position(|&c| c == b')')
                    .map(|k| i + 1 + k),
                Some(c) if c.is_ascii_alphabetic() || *c == b'_' => {
                    let k = b[i + 1..]
                        .iter()
                        .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
                        .unwrap_or(b.len() - i - 1);
                    Some(i + k)
                }
                _ => None,
            };
            if close.is_some_and(|e| b.get(e + 1) == Some(&b'/')) {
                return Some(format!("variable before / at {i}"));
            }
        }
        if b[i] == b'/' && i > 0 && b[i - 1] == b'~' {
            return Some(format!("~/ at {}", i - 1));
        }
    }
    p6_suffix_fails(s)
}

/// The first non-empty suffix of `s` that, walked from `/` (`""` and `.` skipped, `..` up
/// but never above `/`), reaches a component directly under `/` that [`root_entry_absent`] does
/// not clear, or `None`. Components below depth 0 are not looked up: their parent is absent
/// from `/`, and only root adds entries to `/`.
fn p6_suffix_fails(s: &str) -> Option<String> {
    for (k, _) in s.char_indices() {
        let suffix = &s[k..];
        let mut depth = 0usize;
        for c in suffix.split('/') {
            match c {
                "" | "." => {}
                ".." => depth = depth.saturating_sub(1),
                _ => {
                    if depth == 0 {
                        let r = Path::new("/").join(c).symlink_metadata().map(|_| ());
                        let why = match &r {
                            Ok(()) => "is an entry of /".to_owned(),
                            Err(e) => format!("lstat: {e}"),
                        };
                        if !root_entry_absent(r) {
                            return Some(format!("suffix at {k} ({suffix:?}): /{c} {why}"));
                        }
                    }
                    depth += 1;
                }
            }
        }
    }
    None
}

/// Closed allow-list of `lstat("/<c>")` outcomes that mean "absent": `NotFound`
/// (ENOENT) and `InvalidFilename` (ENAMETOOLONG). Every other outcome (`Ok`, EACCES, any other
/// error) is `false`, so the row is refused.
fn root_entry_absent(r: std::io::Result<()>) -> bool {
    use std::io::ErrorKind;
    match r {
        Err(e) => matches!(e.kind(), ErrorKind::NotFound | ErrorKind::InvalidFilename),
        Ok(()) => false,
    }
}

/// One message per line of `list` that breaks T84's row rules: not four TAB-separated
/// fields, a kind outside (`patch`, `keep`), an empty file name, string or reason, or a `P6 `
/// reason on a non-`keep` row, a string holding `<brew>` or `<v>` (`path_classify` matches a
/// `P6` row literally), or a string [`p6_claim_fails`] refuses.
fn p6_rows_fail(list: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for (n, line) in list.lines().enumerate() {
        if line.starts_with('#') {
            continue;
        }
        let n = n + 1;
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            bad.push(format!("line {n}: {} fields: {line}", f.len()));
            continue;
        }
        if !matches!(f[1], "patch" | "keep") {
            bad.push(format!("line {n}: kind {:?}", f[1]));
        }
        if f[0].is_empty() || f[2].is_empty() {
            bad.push(format!("line {n}: empty file name or string"));
        }
        if f[3].trim().is_empty() {
            bad.push(format!("line {n}: no reason"));
        }
        if f[3].starts_with("P6 ") {
            if f[1] != "keep" {
                bad.push(format!("line {n}: P6 row of kind {:?}", f[1]));
            }
            if f[2].contains("<brew>") || f[2].contains("<v>") {
                bad.push(format!(
                    "line {n}: P6 row holds a template token: {:?}",
                    f[2]
                ));
            }
            if let Some(why) = p6_claim_fails(f[2]) {
                bad.push(format!("line {n}: {:?} fails the P6 claim: {why}", f[2]));
            }
        }
    }
    bad
}

/// T84 (round 4, G9 rows; 031.01): [`p6_rows_fail`] finds nothing in
/// `packaging/bundled-paths.txt` (four TAB-separated fields, kind `patch` or `keep`, a file name
/// and a reason; every `P6 ` row a `keep` row meeting the P6 claim on this Mac, [`p6_claim_fails`],
/// itself checked on test-defined strings first) and there is at least one `P6` row.
#[test]
fn bundled_paths_rows_are_justified() {
    for (s, ok) in [
        ("/ocui-test-defined-r4/x", true),
        ("/ocui-test-defined-r4/", true),
        ("a$/b", true),
        ("100%/ocui-r4", true),
        ("/tmp/x", false),
        ("/TMP/x", false),
        ("x=/.vol/1/2", false),
        // 031.01: `/.` and `./` normalise to `/`; `../ocui-r5` to `/ocui-r5` (absent).
        ("/.", true),
        ("./", true),
        ("../ocui-r5", true),
        ("../tmp", false),
        ("tmp/ocui-r4", false),
        ("~/ocui-r4", false),
        ("%s/ocui-r4", false),
        ("/ocui-r4/%d", false),
        ("%-2.3ld", false),
        ("$HOME/ocui-r4", false),
        ("${H}/ocui-r4", false),
        ("$(H)/ocui-r4", false),
    ] {
        assert_eq!(
            p6_claim_fails(s).is_none(),
            ok,
            "{s}: {:?}",
            p6_claim_fails(s)
        );
    }
    for (list, want) in [
        ("libx.dylib\tkeep\t/ocui-r5\tP6 t\n", 0),
        ("libx.dylib\tpatch\t/ocui-r5\tP6 t\n", 1),
        ("libx.dylib\tkeep\t/ocui-r5\n", 1),
        ("libx.dylib\tallow\t/ocui-r5\tt\n", 1),
        ("\tkeep\t/ocui-r5\tt\n", 1),
        ("libx.dylib\tkeep\t/ocui-r5\t \n", 1),
        ("# libx.dylib\tkeep\txtmp/evil\tP6 t\n", 0),
        // 031.01 round 2 (sec F1): a `P6` row holds no template token; literal `<` / `>` bytes pass.
        ("libx.dylib\tkeep\t<v>/evil\tP6 t\n", 1),
        ("libx.dylib\tkeep\t<brew>/lib/evil\tP6 t\n", 1),
        ("libx.dylib\tkeep\tx<v>/y\tP6 t\n", 1),
        ("libx.dylib\tkeep\t<brew>/x\tP6 t\n", 1),
        ("libx.dylib\tkeep\t<v>/Shared/q\tP6 t\n", 1),
        ("libx.dylib\tkeep\t;<=>?/ocui-r6\tP6 t\n", 0),
        ("libx.dylib\tkeep\t<V>/ocui-r6\tP6 t\n", 0),
    ] {
        assert_eq!(
            p6_rows_fail(list).len(),
            want,
            "{list:?}: {:?}",
            p6_rows_fail(list)
        );
    }
    let list = fs::read_to_string(repo().join("packaging/bundled-paths.txt")).unwrap();
    let bad = p6_rows_fail(&list);
    assert!(bad.is_empty(), "{bad:#?}");
    let p6 = list
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter(|l| l.split('\t').nth(3).is_some_and(|r| r.starts_with("P6 ")))
        .count();
    assert!(p6 > 0, "no P6 rows");
}

/// T4 (031.01 round 2, sec F1): `path_classify` matches a `P6` row literally, so a `P6` row
/// holding `<v>` or `<brew>` never admits the run its expansion would name (`check_paths` exit 1);
/// the same row with a non-`P6` reason still expands (exit 0), and a `P6` row matches its own
/// literal string (exit 0).
#[test]
fn p6_rows_match_literally() {
    let nf = "is not in bundled-paths.txt";
    for (template, run) in [
        ("<v>/evil", "tmp/evil"),
        ("<brew>/lib/evil", "/opt/homebrew/lib/evil"),
        ("x<v>/y", "xtmp/y"),
        ("<brew>/x", "/usr/local/x"),
        ("<v>/Shared/q", "Users/Shared/q"),
    ] {
        for (why, code) in [("P6 t", 1), ("t", 0)] {
            let name = format!("{template} ({why}) vs {run}");
            let dir = tempfile::tempdir().unwrap();
            let list = format!("libx.dylib\tkeep\t{template}\t{why}\n");
            let out = lib_sh(dir.path(), &[run], &list, "check_paths tree list.txt");
            exit(&out, code, &name);
            if code == 1 {
                assert!(
                    text(&out.stdout).contains(&format!("compiled-in path {run} {nf}")),
                    "{name}: {}",
                    text(&out.stdout)
                );
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let list = format!("libx.dylib\tkeep\t{template}\tP6 t\n");
        let out = lib_sh(dir.path(), &[template], &list, "check_paths tree list.txt");
        exit(&out, 0, &format!("{template} literal"));
    }
}

/// T1 (031.01, §8b): each hostile shape, whose suffix reaches an existing entry of `/`, fails
/// the bundle step without a row (`check_paths` exit 1) and fails T84 with a `P6` row
/// ([`p6_rows_fail`]); [`p6_claim_fails`] names the entry.
#[test]
fn p6_suffix_shapes_refused() {
    for (s, entry) in [
        ("xtmp/evil", "/tmp"),
        ("-tmp/x", "/tmp"),
        ("a..tmp/x", "/tmp"),
        ("./tmp/x", "/tmp"),
        ("ocuiUsers/Shared/x", "/Users"),
        ("ocui.vol/1/2", "/.vol"),
    ] {
        let why = p6_claim_fails(s).unwrap_or_else(|| panic!("{s}: passes the P6 claim"));
        assert!(why.contains(&format!("{entry} ")), "{s}: {why}");
        let bad = p6_rows_fail(&format!("libx.dylib\tkeep\t{s}\tP6 t\n"));
        assert_eq!(bad.len(), 1, "{s}: {bad:?}");
        assert!(bad[0].starts_with("line 1: "), "{s}: {bad:?}");
        let dir = tempfile::tempdir().unwrap();
        let out = lib_sh(dir.path(), &[s], "", "check_paths tree list.txt");
        exit(&out, 1, s);
        assert!(
            text(&out.stdout)
                .contains(&format!("compiled-in path {s} is not in bundled-paths.txt")),
            "{s}: {}",
            text(&out.stdout)
        );
    }
}

/// T2 (031.01, §8): [`p6_suffix_fails`] normalises `.` and `..` (never above `/`), ignores the
/// empty suffix, walks suffixes with no `/`, and refuses entries of `/` reached through symlinks,
/// case folding and hidden names; a component over `NAME_MAX` passes on the kernel's ENAMETOOLONG.
#[test]
fn p6_suffix_normalisation() {
    let long = format!("{}/ocui-r5", "x".repeat(300));
    for (s, ok) in [
        ("../../tmp/x", false),
        ("../../ocui-r5/x", true),
        ("..", true),
        ("ocui-r5/../tmp", false),
        ("ocui-r5/../../ocui-r6", true),
        ("/ocui-r5/xtmp", false),
        ("/ocui-r5/tmp", false),
        ("/ocui-r5/./tmp", false),
        ("/ocui-r5/../tmp", false),
        ("", true),
        ("/", true),
        ("/.", true),
        ("./", true),
        ("a.", true),
        ("xTMP/x", false),
        ("xetc/x", false),
        ("x.file", false),
        (long.as_str(), true),
    ] {
        assert_eq!(
            p6_suffix_fails(s).is_none(),
            ok,
            "{s}: {:?}",
            p6_suffix_fails(s)
        );
    }
}

/// T3 (031.01, guard default): [`root_entry_absent`] clears only `NotFound` and
/// `InvalidFilename`; `Ok`, EACCES and a test-defined error are refused.
#[test]
fn root_entry_absent_closed_list() {
    use nix::errno::Errno;
    use std::io;
    for (r, want) in [
        (Err(io::ErrorKind::NotFound.into()), true),
        (
            Err(io::Error::from_raw_os_error(Errno::ENOENT as i32)),
            true,
        ),
        (
            Err(io::Error::from_raw_os_error(Errno::ENAMETOOLONG as i32)),
            true,
        ),
        (Ok(()), false),
        (
            Err(io::Error::from_raw_os_error(Errno::EACCES as i32)),
            false,
        ),
        (Err(io::Error::other("ocui-test-defined")), false),
    ] {
        let name = format!("{r:?}");
        assert_eq!(root_entry_absent(r), want, "{name}");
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

/// Whether this host's dyld enforces library validation: a program and its dylib, built here
/// apart from the bundle and both ad-hoc signed, run with the program signed without the hardened
/// runtime (the control: must run, else the probe panics) and then with it; enforced when the
/// second run fails.
fn library_validation_enforced() -> bool {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("p.c"), "int p(void) { return 0; }\n").unwrap();
    fs::write(
        d.join("m.c"),
        "int p(void);\nint main(void) { return p(); }\n",
    )
    .unwrap();
    let path = |n: &str| d.join(n).to_str().unwrap().to_owned();
    sh(
        "cc",
        &[
            "-dynamiclib",
            "-install_name",
            "@loader_path/libp.dylib",
            "-o",
            &path("libp.dylib"),
            &path("p.c"),
        ],
    );
    sh(
        "cc",
        &[&path("m.c"), "-L", &path(""), "-lp", "-o", &path("m")],
    );
    let sign = |runtime: bool, f: &str| {
        let mut args = vec!["--force"];
        if runtime {
            args.extend(["--options", "runtime"]);
        }
        let f = path(f);
        args.extend(["--sign", "-", &f]);
        sh("codesign", &args);
    };
    let run = || {
        Command::new(d.join("m"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stderr(Stdio::null())
            .output()
            .unwrap()
            .status
            .success()
    };
    sign(true, "libp.dylib");
    sign(false, "m");
    assert!(
        run(),
        "library-validation probe: the control (no runtime) did not run"
    );
    sign(true, "m");
    !run()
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
    // KF-021 (task 047): the refusal is dyld's library validation, which the GitHub macOS runner
    // does not enforce (there the copy loaded). The refusal half runs where an independent probe
    // shows it enforced (every Mac with the default security settings, so it stays on locally);
    // the entitlement half below runs everywhere.
    if library_validation_enforced() {
        assert_ne!(
            run().status.code(),
            Some(0),
            "loaded without disable-library-validation"
        );
    } else {
        eprintln!(
            "refusal half not run: this host's dyld does not enforce library validation (probe)"
        );
    }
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

/// What T71 planted or created outside its temp dir; removed on drop (files first, then the
/// directories it created, deepest first). Homebrew's own files are never touched.
#[derive(Default)]
struct Planted {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

impl Planted {
    /// Writes `<dir>/zz-ocui031-<pid>.module` with `body`, creating `dir` (and each missing
    /// parent) when absent.
    fn module(&mut self, dir: &Path, body: &str) {
        let mut missing = Vec::new();
        let mut d = dir.to_path_buf();
        while !d.exists() {
            missing.push(d.clone());
            d = d.parent().unwrap().to_path_buf();
        }
        for m in missing.iter().rev() {
            fs::create_dir(m).unwrap();
            self.dirs.push(m.clone());
        }
        let f = dir.join(format!("zz-ocui031-{}.module", std::process::id()));
        assert!(!f.exists(), "{} exists", f.display());
        fs::write(&f, body).unwrap();
        self.files.push(f);
    }
}

impl Drop for Planted {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = fs::remove_file(f);
        }
        for d in self.dirs.iter().rev() {
            let _ = fs::remove_dir(d);
        }
    }
}

/// A child killed on drop (the local TLS server).
struct Killed(std::process::Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs `cmd` with `input` on its stdin (then closed) until it exits, or until its stdout +
/// stderr contain `stop` (then SIGKILL); fails after 30 s. Returns stdout + stderr.
fn run_until(cmd: &mut Command, input: &[u8], stop: Option<&str>) -> String {
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(input);
    }
    let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let mut readers = Vec::new();
    let outs: Vec<Box<dyn Read + Send>> = vec![
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    for mut r in outs {
        let b = Arc::clone(&buf);
        readers.push(std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = r.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                b.lock().unwrap().extend_from_slice(&chunk[..n]);
            }
        }));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if stop.is_some_and(|s| text(&buf.lock().unwrap()).contains(s)) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("no exit after 30 s: {}", text(&buf.lock().unwrap()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for r in readers {
        r.join().unwrap();
    }
    text(&buf.lock().unwrap())
}

/// The image paths of a `DYLD_PRINT_LIBRARIES=1` run: lines `dyld[<pid>]: <<uuid>> <path>`.
fn images(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("dyld[")?;
            let (_, rest) = rest.split_once("]: <")?;
            let (_, path) = rest.split_once("> ")?;
            path.starts_with('/').then(|| path.to_owned())
        })
        .collect()
}

/// Every image of `out` is under `copy` (canonical, with a trailing `/`), `/usr/lib/` or
/// `/System/Library/` (so never `/System/Volumes/…`), and at least one is under `copy`.
fn assert_only_copy_images(out: &str, copy: &str, name: &str) {
    let imgs = images(out);
    assert!(
        imgs.iter().any(|i| i.starts_with(copy)),
        "{name}: no image under {copy}: {out}"
    );
    for i in &imgs {
        assert!(
            i.starts_with(copy) || i.starts_with("/usr/lib/") || i.starts_with("/System/Library/"),
            "{name}: loaded {i}"
        );
    }
}

/// T71 (AC5 and review round 1 F1, real Homebrew; run explicitly, no sandbox): the host's
/// Homebrew openconnect, bundled, installed with the debug Helper and its tree deleted, loads
/// only images under the installed copy, `/usr/lib/` or `/System/Library/`, and never a PKCS#11 module
/// planted in p11-kit's Homebrew and home module directories (while Homebrew's own openconnect
/// does load it), for `--version` (the Helper's environment), the probe argv of every protocol
/// against a local TLS server (array stops at its login form, before TLS), and a password and a
/// cookie argv pinned to that server's key until the TLS session is up.
#[test]
#[ignore = "needs Homebrew openconnect; run with --run-ignored"]
fn real_homebrew_openconnect_loads_only_the_copy() {
    let _lock = real_homebrew_lock();
    // (protocol, a line its probe run prints): array asks its login form (an auth group) before
    // any TLS, so its run ends at that form; every other protocol reaches the server's TLS.
    const PROTOCOLS: [(&str, &str); 7] = [
        ("anyconnect", "SSL negotiation with 127.0.0.1"),
        ("nc", "SSL negotiation with 127.0.0.1"),
        ("gp", "SSL negotiation with 127.0.0.1"),
        ("pulse", "SSL negotiation with 127.0.0.1"),
        ("f5", "SSL negotiation with 127.0.0.1"),
        ("fortinet", "SSL negotiation with 127.0.0.1"),
        ("array", "User input required in non-interactive mode"),
    ];
    const PROBE_PIN: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    let brew = ["/opt/homebrew", "/usr/local"]
        .into_iter()
        .map(PathBuf::from)
        .find(|b| b.join("bin/openconnect").exists())
        .expect("no Homebrew openconnect");
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let out_dir = base.join("tree");
    let out = Command::new("bash")
        .arg(repo().join("packaging/bundle-openconnect.sh"))
        .args(["--out", out_dir.to_str().unwrap()])
        .args(["--notices", base.join("N.md").to_str().unwrap()])
        .output()
        .unwrap();
    exit(&out, 0, "bundle");
    let root = base.join("root");
    let bin = install(&out_dir, &root);
    fs::remove_dir_all(&out_dir).unwrap();
    let copy = format!("{}/", bin.parent().unwrap().parent().unwrap().display());
    let wrapper = format!("{copy}etc/vpnc-wrapper");

    // The marker module and its plants.
    let marker = base.join("MARKER");
    let c = base.join("marker.c");
    fs::write(
        &c,
        format!(
            "#include <stdio.h>\n__attribute__((constructor)) static void m(void) {{ FILE *f = fopen(\"{}\", \"a\"); if (f) {{ fputs(\"loaded\\n\", f); fclose(f); }} }}\n",
            marker.display()
        ),
    )
    .unwrap();
    let dylib = base.join("marker.dylib");
    sh(
        "cc",
        &[
            "-dynamiclib",
            c.to_str().unwrap(),
            "-o",
            dylib.to_str().unwrap(),
        ],
    );
    let body = format!("module: {}\n", dylib.display());
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let mut planted = Planted::default();
    for d in [
        brew.join("etc/pkcs11/modules"),
        brew.join("etc/modules"),
        home.join(".config/pkcs11/modules"),
    ] {
        planted.module(&d, &body);
    }
    let trust = brew.join("etc/pkcs11/modules/p11-kit-trust.module");
    let trust_before = fs::read(&trust).ok();

    // Control: Homebrew's own openconnect loads the planted module.
    let control = Command::new(brew.join("bin/openconnect"))
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&control, 0, "control --version");
    assert!(
        marker.exists(),
        "the plant is not loaded by Homebrew's openconnect"
    );
    fs::remove_file(&marker).unwrap();

    // (1) --version with the Helper's environment.
    let v = run_until(
        Command::new(&bin)
            .arg("--version")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("DYLD_PRINT_LIBRARIES", "1"),
        b"",
        None,
    );
    assert!(v.contains("OpenConnect version v9."), "{v}");
    assert_only_copy_images(&v, &copy, "--version");
    assert!(!marker.exists(), "--version loaded the planted module");

    // A local TLS server (LibreSSL s_server; stdin held open so it keeps serving).
    let key = base.join("k.pem");
    let cert = base.join("c.pem");
    sh(
        "/usr/bin/openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key.to_str().unwrap(),
            "-out",
            cert.to_str().unwrap(),
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
        ],
    );
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let _server = Killed(
        Command::new("/usr/bin/openssl")
            .args(["s_server", "-accept", &port.to_string()])
            .args([
                "-cert",
                cert.to_str().unwrap(),
                "-key",
                key.to_str().unwrap(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let up = std::time::Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(up.elapsed().as_secs() < 10, "s_server did not start");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let url = format!("https://127.0.0.1:{port}");
    let tunnel = |c: &mut Command| {
        c.env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("STDBUF1", "L")
            .env("LC_ALL", "C")
            .env("DYLD_PRINT_LIBRARIES", "1");
    };

    // (2) The probe argv, every protocol.
    let mut pin = String::new();
    for (p, line) in PROTOCOLS {
        let mut c = Command::new(&bin);
        c.args([
            format!("--protocol={p}"),
            "--user=ocui-test".to_owned(),
            "--non-inter".to_owned(),
            format!("--servercert={PROBE_PIN}"),
            "--external-browser=/usr/bin/false".to_owned(),
            format!("--script={wrapper}"),
            "--".to_owned(),
            url.clone(),
        ]);
        tunnel(&mut c);
        let o = run_until(&mut c, b"", None);
        assert!(o.contains(line), "{p}: {o}");
        assert_only_copy_images(&o, &copy, p);
        assert!(!marker.exists(), "{p} loaded the planted module");
        if let Some(l) = o
            .lines()
            .find(|l| l.contains("match server's certificate: pin-sha256:"))
        {
            pin = l.rsplit(": ").next().unwrap().to_owned();
        }
    }
    assert!(pin.starts_with("pin-sha256:"), "no server pin printed");

    // (3) A password argv pinned to the server: the TLS session comes up.
    let mut c = Command::new(&bin);
    c.args([
        "--protocol=anyconnect".to_owned(),
        "--user=ocui-test".to_owned(),
        "--passwd-on-stdin".to_owned(),
        "--printcookie".to_owned(),
        format!("--servercert={pin}"),
        "--external-browser=/usr/bin/false".to_owned(),
        format!("--script={wrapper}"),
        "--".to_owned(),
        url.clone(),
    ]);
    tunnel(&mut c);
    let o = run_until(
        &mut c,
        b"ocui-test-not-a-secret\n",
        Some("Connected to HTTPS on 127.0.0.1"),
    );
    assert!(o.contains("Connected to HTTPS on 127.0.0.1"), "{o}");
    assert_only_copy_images(&o, &copy, "password, pinned");
    assert!(!marker.exists(), "the pinned run loaded the planted module");

    // (4) A cookie argv pinned to the server: the TLS session comes up.
    let mut c = Command::new(&bin);
    c.args([
        "--protocol=anyconnect".to_owned(),
        "--user=ocui-test".to_owned(),
        "--cookie-on-stdin".to_owned(),
        "--non-inter".to_owned(),
        format!("--servercert={pin}"),
        "--external-browser=/usr/bin/false".to_owned(),
        format!("--script={wrapper}"),
        "--".to_owned(),
        url,
    ]);
    tunnel(&mut c);
    let o = run_until(
        &mut c,
        b"webvpn=ocui-test-not-a-secret\n",
        Some("Connected to HTTPS on 127.0.0.1"),
    );
    assert!(o.contains("Connected to HTTPS on 127.0.0.1"), "{o}");
    assert_only_copy_images(&o, &copy, "cookie, pinned");
    assert!(!marker.exists(), "the cookie run loaded the planted module");

    assert_eq!(
        fs::read(&trust).ok(),
        trust_before,
        "p11-kit-trust.module changed"
    );
    drop(planted);
    for d in [
        brew.join("etc/pkcs11/modules"),
        brew.join("etc/modules"),
        home.join(".config/pkcs11/modules"),
    ] {
        assert!(
            !d.join(format!("zz-ocui031-{}.module", std::process::id()))
                .exists(),
            "plant left in {}",
            d.display()
        );
    }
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
    // Review round 2 F2: every flag but --test-install-root is refused beside the install flag
    // (closed list); without the refusal these rows reach the empty-source check (exit 1).
    for extra in [
        &["--test-mach-service", "a.b"][..],
        &["--test-peer-requirement", "identifier \"x\""],
        &["--test-version-deadline-secs", "5"],
        &["--log-level", "info"],
    ] {
        let mut argv = vec![
            "--install-openconnect",
            empty.to_str().unwrap(),
            "--test-install-root",
            root.to_str().unwrap(),
        ];
        argv.extend(extra);
        let out = run(&argv);
        exit(&out, 2, extra[0]);
        assert!(
            text(&out.stderr).contains("cannot be used with"),
            "{extra:?}: {}",
            text(&out.stderr)
        );
    }
}

/// Serialises the two real-Homebrew tests (T71, T14, task 031.02) across processes: T71 plants
/// PKCS#11 modules under `<brew>` and fails when any Homebrew openconnect loads them, which T14's
/// control runs do; held until the returned lock drops.
fn real_homebrew_lock() -> nix::fcntl::Flock<fs::File> {
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(Path::new(env!("CARGO_TARGET_TMPDIR")).join("ocui-real-homebrew-tests.lock"))
        .unwrap();
    nix::fcntl::Flock::lock(f, nix::fcntl::FlockArg::LockExclusive)
        .map_err(|(_, e)| e)
        .unwrap()
}

/// One entry of `<brew>/etc/gnutls` T14 moved aside (task 031.02): on drop, whatever the test
/// left at `at` is removed and the original is renamed back. A SIGKILL of the test leaves the
/// original at `<at>.ocui03102-<pid>`; `mv` it back by hand.
struct Aside {
    at: PathBuf,
    saved: Option<PathBuf>,
}

impl Aside {
    /// Moves `at` (when present) aside.
    fn new(at: PathBuf) -> Self {
        let saved = fs::symlink_metadata(&at).ok().map(|_| {
            let to = PathBuf::from(format!("{}.ocui03102-{}", at.display(), std::process::id()));
            fs::rename(&at, &to).unwrap();
            to
        });
        Self { at, saved }
    }

    /// Moves `at` aside and writes `body` there.
    fn plant(at: PathBuf, body: &[u8]) -> Self {
        let a = Self::new(at);
        fs::write(&a.at, body).unwrap();
        a
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        match fs::symlink_metadata(&self.at) {
            Ok(m) if m.is_dir() => {
                let _ = fs::remove_dir_all(&self.at);
            }
            Ok(_) => {
                let _ = fs::remove_file(&self.at);
            }
            Err(_) => {}
        }
        if let Some(saved) = &self.saved {
            let _ = fs::rename(saved, &self.at);
        }
    }
}

/// A gnutls system priority file that disables TLS 1.2 and 1.3: read, it fails a TLS1.3-only
/// server with `Error in protocol version` (the plan's probe F-d).
const WEAK_CONFIG: &str = "[overrides]\ndisabled-version = tls1.2\ndisabled-version = tls1.3\n";

/// T14 (task 031.02, AC3, AC4, §8 bullet 1, §8b shapes 1, 2 and 5, Known limit 2; real
/// Homebrew; run explicitly, no sandbox): the host's Homebrew openconnect, bundled and installed
/// with the debug Helper, against a local TLS1.3-only server whose self-signed certificate
/// (`subjectAltName=IP:127.0.0.1`) is planted as `<brew>/etc/gnutls/cert.pem`, with a
/// TLS-disabling `<brew>/etc/gnutls/config` planted too (both restored on drop). Controls:
/// Homebrew's own openconnect connects a pinless run through the planted CA and reads the
/// planted config. The copy, with the Helper's argv shape (`--no-system-trust`) and env
/// (`GNUTLS_SYSTEM_PRIORITY_FILE=<copy>/etc/gnutls-config`): a wrong pin is refused, the probe
/// prints the server's pin, the right pin connects at TLS1.3 (password and cookie), a pinless run
/// is refused; the Agent's SSO shape (no `--no-system-trust`, env `PATH` only) connects with the
/// right pin and refuses a wrong one. With `<brew>/etc/gnutls` hidden: the pinned password run,
/// the probe and `--version` work.
#[test]
#[ignore = "needs Homebrew openconnect and changes <brew>/etc/gnutls for its run; run with --run-ignored"]
#[allow(
    clippy::too_many_lines,
    reason = "one end-to-end scenario, step by step"
)]
fn real_homebrew_tls_trust_only_from_the_copy() {
    let _lock = real_homebrew_lock();
    const WRONG_PIN: &str = "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    const UP: &str = "Connected to HTTPS on 127.0.0.1";
    const MISMATCH: &str = "None of the 1 fingerprint(s) specified via --servercert";
    let brew = ["/opt/homebrew", "/usr/local"]
        .into_iter()
        .map(PathBuf::from)
        .find(|b| b.join("bin/openconnect").exists())
        .expect("no Homebrew openconnect");
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let out_dir = base.join("tree");
    let out = Command::new("bash")
        .arg(repo().join("packaging/bundle-openconnect.sh"))
        .args(["--out", out_dir.to_str().unwrap()])
        .args(["--notices", base.join("N.md").to_str().unwrap()])
        .output()
        .unwrap();
    exit(&out, 0, "bundle");
    let lib = fs::read(out_dir.join("lib/libgnutls.30.dylib")).unwrap();
    for p in ["etc/gnutls/cert.pem", "etc/gnutls/config"] {
        let s = format!("{}/{p}", brew.display());
        assert_eq!(
            count(&lib, s.as_bytes()),
            0,
            "{s} left in the bundled gnutls"
        );
    }
    let bin = install(&out_dir, &base.join("root"));
    fs::remove_dir_all(&out_dir).unwrap();
    let copy = bin.parent().unwrap().parent().unwrap().to_path_buf();
    let wrapper = copy.join("etc/vpnc-wrapper");
    let priority = copy.join("etc/gnutls-config");
    assert!(priority.is_file());

    // The server: TLS 1.3 only, a self-signed certificate valid for 127.0.0.1.
    let key = base.join("k.pem");
    let cert = base.join("c.pem");
    sh(
        "/usr/bin/openssl",
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key.to_str().unwrap(),
            "-out",
            cert.to_str().unwrap(),
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
        ],
    );
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let _server = Killed(
        Command::new("/usr/bin/openssl")
            .args(["s_server", "-tls1_3", "-accept", &port.to_string()])
            .args([
                "-cert",
                cert.to_str().unwrap(),
                "-key",
                key.to_str().unwrap(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let up = std::time::Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(up.elapsed().as_secs() < 10, "s_server did not start");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let url = format!("https://127.0.0.1:{port}");
    let script = format!("--script={}", wrapper.display());
    // The Helper's argv shape (args::build) and environment (apply_tunnel_env).
    let helper_run = |prog: &Path, auth: &[&str], pin: Option<&str>, input: &[u8]| {
        let mut c = Command::new(prog);
        c.args(["--protocol=anyconnect", "--user=ocui-test"])
            .args(auth);
        if let Some(p) = pin {
            c.arg(format!("--servercert={p}"));
        }
        c.args(["--no-system-trust", "--external-browser=/usr/bin/false"])
            .arg(&script)
            .args(["--", &url])
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("STDBUF1", "L")
            .env("LC_ALL", "C")
            .env("GNUTLS_SYSTEM_PRIORITY_FILE", &priority);
        run_until(&mut c, input, Some(UP))
    };
    let cookie = ["--cookie-on-stdin", "--non-inter"];
    let password = ["--passwd-on-stdin", "--printcookie"];
    let probe = ["--non-inter"];
    // The Agent's SSO shape (sso::authenticate_args): no --no-system-trust, env PATH only.
    let sso_run = |pin: &str| {
        let mut c = Command::new(&bin);
        c.args([
            "--protocol=anyconnect".to_owned(),
            "--authenticate".to_owned(),
            "--external-browser=/usr/bin/false".to_owned(),
            "--non-inter".to_owned(),
            format!("--servercert={pin}"),
            "--useragent=OpenConnect UI/test".to_owned(),
            "--".to_owned(),
            url.clone(),
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
        run_until(&mut c, b"", Some(UP))
    };

    // The server's pin, from the copy's probe (no plant yet).
    let o = helper_run(&bin, &probe, Some(WRONG_PIN), b"");
    let line = o
        .lines()
        .find(|l| l.contains("match server's certificate: pin-sha256:"))
        .unwrap_or_else(|| panic!("no pin printed: {o}"));
    let pin = line.rsplit(": ").next().unwrap().to_owned();

    let gnutls = brew.join("etc/gnutls");
    assert!(gnutls.is_dir(), "{} missing", gnutls.display());
    let brew_oc = brew.join("bin/openconnect");
    {
        // Control c1: Homebrew's openconnect (unpatched, no --no-system-trust) loads its system
        // trust file when no `--servercert` is given, so a pinless run connects through the
        // planted CA.
        let _ca = Aside::plant(gnutls.join("cert.pem"), &fs::read(&cert).unwrap());
        let mut c = Command::new(&brew_oc);
        c.args(["--protocol=anyconnect", "--user=ocui-test"])
            .args(cookie)
            .args(["--", &url])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C");
        let o = run_until(&mut c, b"x\n", Some(UP));
        assert!(
            o.contains(UP),
            "control c1: the planted CA is not read: {o}"
        );

        // Control c2: Homebrew's openconnect reads the planted config: the right pin fails.
        let _conf = Aside::plant(gnutls.join("config"), WEAK_CONFIG.as_bytes());
        let mut c = Command::new(&brew_oc);
        c.args(["--protocol=anyconnect", "--user=ocui-test"])
            .args(cookie)
            .arg(format!("--servercert={pin}"))
            .args(["--", &url])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C");
        let o = run_until(&mut c, b"x\n", Some(UP));
        assert!(
            o.contains("Error in protocol version") && !o.contains(UP),
            "control c2: the planted config is not read: {o}"
        );

        // (1) The copy refuses a wrong pin although the planted CA would validate the server.
        for (name, auth, input) in [
            ("cookie", &cookie[..], &b"x\n"[..]),
            ("password", &password[..], b"ocui-test-not-a-secret\n"),
        ] {
            let o = helper_run(&bin, auth, Some(WRONG_PIN), input);
            assert!(o.contains(MISMATCH) && !o.contains(UP), "(1) {name}: {o}");
        }
        // (2) The probe prints the server's pin.
        let o = helper_run(&bin, &probe, Some(WRONG_PIN), b"");
        assert!(
            o.contains(&format!("match server's certificate: {pin}")),
            "(2): {o}"
        );
        assert!(!o.contains(UP), "(2): {o}");
        // (3) The right pin connects at TLS 1.3: the planted config is not read.
        for (name, auth, input) in [
            ("cookie", &cookie[..], &b"x\n"[..]),
            ("password", &password[..], b"ocui-test-not-a-secret\n"),
        ] {
            let o = helper_run(&bin, auth, Some(&pin), input);
            assert!(o.contains(UP) && o.contains("(TLS1.3)"), "(3) {name}: {o}");
        }
        // (4) A pinless run trusts no CA, the planted one included: refused (c1's red side).
        let o = helper_run(&bin, &cookie, None, b"x\n");
        assert!(
            o.contains("signer not found") && !o.contains(UP),
            "(4): {o}"
        );
        // (6) The SSO shape: the missing default trust file is not fatal; the pin decides.
        let o = sso_run(&pin);
        assert!(o.contains(UP), "(6) right pin: {o}");
        assert!(!o.contains("Failed to open CA file"), "(6): {o}");
        let o = sso_run(WRONG_PIN);
        assert!(
            o.contains(MISMATCH) && !o.contains(UP),
            "(6) wrong pin: {o}"
        );
        // --version with both plants in place.
        let v = Command::new(&bin)
            .arg("--version")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        exit(&v, 0, "--version with plants");
    }

    // (5) Homebrew's gnutls directory hidden.
    let _hidden = Aside::new(gnutls.clone());
    assert!(!gnutls.exists());
    let o = helper_run(&bin, &password, Some(&pin), b"ocui-test-not-a-secret\n");
    assert!(o.contains(UP), "(5a): {o}");
    let o = helper_run(&bin, &probe, Some(WRONG_PIN), b"");
    assert!(
        o.contains(&format!("match server's certificate: {pin}")),
        "(5b): {o}"
    );
    let v = Command::new(&bin)
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    exit(&v, 0, "(5c) --version");
}

// ---- Task 034.02: plain runs (lib.sh PLAIN_AWK) and the fail-closed path check ----

/// The `(file, run)` lines of the failing v0.1.1 Intel release log (run 46828337405), in log order.
fn intel_v011_runs() -> Vec<(String, String)> {
    let raw = fs::read_to_string(repo().join("crates/helper/tests/fixtures/intel-v0.1.1-runs.txt"))
        .unwrap();
    raw.lines()
        .map(|l| {
            let (f, r) = l.split_once('\t').unwrap();
            (f.to_owned(), r.to_owned())
        })
        .collect()
}

/// A C array of `runs`, each between `0x90` bytes, in section `sect` (`konst`: `const`).
fn runs_array(name: &str, sect: &str, konst: bool, runs: &[&str]) -> String {
    use std::fmt::Write as _;
    let mut bytes = String::from("0x90");
    for r in runs {
        for b in r.bytes() {
            write!(bytes, ",0x{b:02x}").unwrap();
        }
        bytes.push_str(",0x90");
    }
    let k = if konst { "const " } else { "" };
    format!("__attribute__((used, section(\"{sect}\"))) {k}unsigned char {name}[] = {{{bytes}}};\n")
}

/// Runs `lib.sh` then `script` in `dir` with `stdin`; `PATHS_BREW` unset unless `env` sets it.
fn lib_call(dir: &Path, script: &str, stdin: &str, env: &[(&str, &str)]) -> Output {
    use std::io::Write as _;
    let mut cmd = Command::new("bash");
    cmd.arg("-c")
        .arg(format!(
            ". '{}'; {script}",
            repo().join("packaging/lib.sh").display()
        ))
        .current_dir(dir)
        .env_remove("PATHS_BREW")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// The kinds `path_classify` (empty list, file `libx.dylib`) gives `lines` (`<offset>\t<run>`).
fn kinds_of(lines: &str, env: &[(&str, &str)]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("list.txt"), "").unwrap();
    let out = lib_call(dir.path(), "path_classify list.txt libx.dylib", lines, env);
    exit(&out, 0, "path_classify");
    text(&out.stdout)
        .lines()
        .map(|l| l.split('\t').nth(1).unwrap().to_owned())
        .collect()
}

/// N1 (task 034.02 repro, AC2, §13): every run the v0.1.1 Intel build reported, in a
/// `__DATA,__data` and a `__TEXT,__const` array of `liba`, passes the bundle step.
#[test]
fn bundle_openconnect_intel_v011_runs_pass() {
    let all = intel_v011_runs();
    let runs: Vec<&str> = all.iter().map(|(_, r)| r.as_str()).collect();
    let src = format!(
        "{}{}",
        runs_array("ocui_data", "__DATA,__data", false, &runs),
        runs_array("ocui_const", "__TEXT,__const", true, &runs)
    );
    let o = Opts {
        a_extra: Box::leak(src.into_boxed_str()),
        ..Opts::default()
    };
    let fx = Fx::new(&o);
    exit(&fx.run(), 0, "intel v0.1.1 runs");
    assert!(fx.out().join("lib/liba.1.dylib").exists());
}

/// N1b (task 034.02 AC2): the fixture is the failing log's 548 lines (305 distinct runs) of three
/// files, all printable, holding every string the task doc lists and the ASCII table run.
#[test]
fn intel_v011_fixture_is_the_log() {
    let all = intel_v011_runs();
    assert_eq!(all.len(), 548);
    let distinct: std::collections::BTreeSet<&str> = all.iter().map(|(_, r)| r.as_str()).collect();
    assert_eq!(distinct.len(), 305);
    for (f, r) in &all {
        assert!(
            [
                "lib/libunistring.5.dylib",
                "lib/libp11-kit.0.dylib",
                "lib/libgnutls.30.dylib"
            ]
            .contains(&f.as_str()),
            "{f}"
        );
        assert!(r.bytes().all(|b| (0x20..=0x7e).contains(&b)), "{r}");
        assert!(r.contains('/'), "{r}");
    }
    for s in [
        "/S", "/'", "/:", "2/", ";/", "#/", "'/", "!:V/", "\"$Q/Q", "\"(S*S/S", "\"/&", "\"/VX@1V",
        "#:B/", "%:./", "&/,", "'#/;",
    ] {
        assert!(distinct.contains(s), "{s}");
    }
    let table: String = (0x21u8..=0x7e).flat_map(|b| [' ', b as char]).collect();
    assert!(
        distinct.iter().any(|r| r.contains(&table)),
        "the printable-ASCII table run"
    );
}

/// N2 (task 034.02 AC1/AC2, unit): `path_classify` gives every fixture run the kind `plain`.
#[test]
fn path_classify_intel_v011_runs_plain() {
    use std::fmt::Write as _;
    let mut lines = String::new();
    for (i, (_, r)) in intel_v011_runs().iter().enumerate() {
        writeln!(lines, "{i}\t{r}").unwrap();
    }
    let kinds = kinds_of(&lines, &[]);
    assert_eq!(kinds.len(), 548);
    let bad: Vec<_> = kinds
        .iter()
        .zip(intel_v011_runs())
        .filter(|(k, _)| k.as_str() != "plain")
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// N3 (task 034.02 §13): the printable-ASCII table run alone, in `__TEXT,__const` and in
/// `__DATA,__data`, passes the bundle step.
#[test]
fn bundle_openconnect_ascii_table_run_passes() {
    let table: String = std::iter::once(' ')
        .chain((0x21u8..=0x7e).flat_map(|b| [' ', b as char]))
        .collect();
    for (sect, konst) in [("__TEXT,__const", true), ("__DATA,__data", false)] {
        let o = Opts {
            a_extra: Box::leak(runs_array("ocui_t", sect, konst, &[&table]).into_boxed_str()),
            ..Opts::default()
        };
        let fx = Fx::new(&o);
        exit(&fx.run(), 0, sect);
    }
}

/// N4 (task 034.02 AC1, AC5, §8): `path_candidate` (exit 0 = reported, 1 = plain) on both sides of
/// each clause: install prefix, W1, W2, two names, W3, the tail rule T, the word class, home.
#[test]
fn path_candidate_rule_table() {
    let reported = [
        // Prefix (T reports these too).
        "x/usr/local",
        "x/opt/homebrew",
        "x/USR/LOCAL",
        "x/Opt/HomeBrew",
        // W2 side: one name that is a root entry.
        "/tmp",
        "/TMP",
        "/tmp/",
        "//tmp",
        "/Users",
        "/.vol",
        "/.VolumeIcon.icns",
        "x=/var",
        // Two names.
        "/a/b",
        "/./x",
        "/../x",
        "/ocui-test-defined-03402/x",
        "x /a/b",
        // W3 side: first name a root entry.
        "tmp/evil",
        "TMP/x",
        "./tmp/x",
        "../../usr/x",
        "Users/Shared/q",
        ".vol/1",
        // T: a root-entry name just before a `/`.
        "xtmp/evil",
        "-tmp/x",
        "..tmp/x",
        "a..tmp/x",
        "abc/tmp/x",
        "ocuiUsers/Shared/x",
        "ocui.vol/1/2",
        "zvar/db/x",
        "foo/usr/lib/x.dylib",
        "zbin/",
        // T at the word's end (task 034.02 round 2, review F1): a word holding a `/` whose text
        // ends with a root-entry name.
        "abc/tmp",
        "abc/TMP",
        "x/Users",
        "x/Volumes",
        "foo/var",
        "s/etc",
        "lib/private",
        "x/.vol",
        "x//tmp",
        "x/./tmp",
        "x/../tmp",
        "a/xtmp",
        "a/b/tmp/",
        "/abin",
        "%s/tmp",
        // Class bytes keep a word whole.
        "/a.b/c",
        "/a_b/c",
        "/a+b/c",
        "/a@b/c",
        "/a-b/c",
        "/tmp:x",
        "~/tmp",
        "~/.config/ocui/x",
    ];
    let plain = [
        "/",
        "//",
        "/S",
        "/AA",
        "/ocui1",
        "/tmpx",
        "/..",
        "\"/VX@1V",
        "a/b",
        "s/p",
        "a/ocui-test-defined-r4",
        "%s/gnutls.conf",
        "./",
        "../",
        "abc/ocui/x/y",
        "tmpx/y",
        // T at the word's end, other side: the word's last name is not a root entry, or the word
        // holds no `/` (W0).
        "abc/tmpx",
        "x/Userz",
        "a/tm",
        "tmp",
        "/a-b",
        "/x:b/c",
        "/x b/c",
        "/x=b/c",
        "/x~b/c",
        "/x%b/c",
        "/x$b/c",
        "/x\"b/c",
        "/x,b/c",
        "/x\\b/c",
        "/x*b/c",
        "/x'b/c",
        "~/W",
        "~/.x",
        "x/ocui-brew",
    ];
    let dir = tempfile::tempdir().unwrap();
    for (set, code) in [(&reported[..], 0), (&plain[..], 1)] {
        for s in set {
            let out = lib_call(
                dir.path(),
                "path_candidate \"$OCUI_T\"",
                "",
                &[("OCUI_T", s)],
            );
            assert_eq!(out.status.code(), Some(code), "{s}: {}", text(&out.stderr));
        }
    }
    // PATHS_BREW: only the prefix clause decides these.
    for (s, brew, code) in [
        ("x/ocui-brew", "/ocui-brew", 0),
        ("x/ocui-bre", "/ocui-brew", 1),
        ("x/OCUI-BREW/y", "/ocui-brew", 0),
        ("x/ocui-b\\t", "/ocui-b\\t", 0),
        ("x/ocui-b", "/ocui-b\\t", 1),
    ] {
        let out = lib_call(
            dir.path(),
            "path_candidate \"$OCUI_T\"",
            "",
            &[("OCUI_T", s), ("PATHS_BREW", brew)],
        );
        assert_eq!(out.status.code(), Some(code), "{s} with {brew}");
    }
}

/// N5 (task 034.02 AC3, §8b 1-4, §13): install-prefix strings (whole, with a trailing `/`,
/// embedded, after `file:`, case-folded) in `liba`'s cstrings and in a `__DATA,__data` array each
/// fail the bundle step, naming every one; nothing is written.
#[test]
fn bundle_openconnect_install_prefix_strings_refused() {
    let strings = [
        "/usr/local/etc/gnutls/config",
        "/opt/homebrew/lib/ossl-modules",
        "/usr/local/Cellar/x/1/share",
        "/usr/local/etc/gnutls/config/",
        "/opt/homebrew/lib/ossl-modules/",
        "/usr/local/Cellar/x/1/share/",
        "file:/usr/local/etc/x",
        "%s:/opt/homebrew/lib",
        "x=/USR/LOCAL/etc/x",
    ];
    let mut cstrings = String::new();
    for (i, s) in strings.iter().enumerate() {
        use std::fmt::Write as _;
        writeln!(cstrings, "const char *p{i} = \"{s}\";").unwrap();
    }
    let data = runs_array("ocui_d", "__DATA,__data", false, &strings);
    for (name, src) in [("cstrings", cstrings), ("__DATA,__data", data)] {
        let o = Opts {
            a_extra: Box::leak(src.into_boxed_str()),
            ..Opts::default()
        };
        let fx = Fx::new(&o);
        let out = fx.run();
        exit(&out, 1, name);
        for s in strings {
            let w = format!("lib/liba.1.dylib: compiled-in path {s} is not in bundled-paths.txt");
            assert!(
                text(&out.stderr).contains(&w),
                "{name} {s}: {}",
                text(&out.stderr)
            );
        }
        assert!(!fx.out().exists(), "{name}");
    }
}

/// N6a/N6b (task 034.02 AC3, §8b 5, §13): an unlisted absolute path fails the bundle step; a
/// listed `keep` path of its own file passes.
#[test]
fn bundle_openconnect_unlisted_absolute_refused_listed_kept() {
    let fx = Fx::new(&Opts {
        a_extra: "const char *p = \"/var/foo/bar\";\n",
        ..Opts::default()
    });
    let out = fx.run();
    exit(&out, 1, "/var/foo/bar");
    assert!(
        text(&out.stderr).contains(
            "lib/liba.1.dylib: compiled-in path /var/foo/bar is not in bundled-paths.txt"
        ),
        "{}",
        text(&out.stderr)
    );
    let fx = Fx::new(&Opts {
        ocx_extra: "const char *p = \"/dev/null\";\n",
        ..Opts::default()
    });
    exit(&fx.run(), 0, "/dev/null keep row");
}

/// N6c (task 034.02 §8b 6): `/var/foo/bar` in a test-defined section is refused; the control in
/// `__TEXT,__text` (a listed code section) is not read.
#[test]
fn check_paths_refuses_candidate_in_unlisted_section() {
    let dir = tempfile::tempdir().unwrap();
    let c = "__attribute__((used, section(\"__DATA,__ocui_q2\"))) const char q2[] = \"/var/foo/bar\";\n";
    let out = lib_sh_c(dir.path(), c, "", "check_paths tree list.txt");
    exit(&out, 1, "__DATA,__ocui_q2");
    assert!(
        text(&out.stdout)
            .contains("lib/libx.dylib: compiled-in path /var/foo/bar is not in bundled-paths.txt"),
        "{}",
        text(&out.stdout)
    );
    let dir = tempfile::tempdir().unwrap();
    let c =
        "__attribute__((used, section(\"__TEXT,__text\"))) const char q2[] = \"/var/foo/bar\";\n";
    exit(
        &lib_sh_c(dir.path(), c, "", "check_paths tree list.txt"),
        0,
        "__TEXT,__text",
    );
}

/// N7 (task 034.02 AC5, §13, guard default): runs under test-defined roots are reported (kind
/// `none`), never dropped; `/S` is `plain`.
#[test]
fn check_paths_reports_unclassified_candidate() {
    let a = "/ocui-test-defined-03402/x";
    let b = "ocui-test-defined-03402 /ocui-q/z";
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(dir.path(), &[a, b], "", "check_paths tree list.txt");
    exit(&out, 1, "unclassified");
    for s in [a, b] {
        assert!(
            text(&out.stdout).contains(&format!(
                "lib/libx.dylib: compiled-in path {s} is not in bundled-paths.txt"
            )),
            "{s}: {}",
            text(&out.stdout)
        );
    }
    assert_eq!(
        kinds_of(&format!("1\t{a}\n2\t{b}\n3\t/S\n"), &[]),
        ["none", "none", "plain"]
    );
}

/// N8 (task 034.02, rows before `plain`): a `patch` row still patches and a left `patch` string
/// is still `not neutralised`; a `keep` row of a plain run passes.
#[test]
fn plain_does_not_skip_patch_rows() {
    let list =
        "libx.dylib\tpatch\t/ocui-test/plain-dir/long-name\twhy\nlibx.dylib\tkeep\t/S\twhy\n";
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(
        dir.path(),
        &["/ocui-test/plain-dir/long-name", "/S"],
        list,
        "patch_paths tree/lib/libx.dylib lib/libx.dylib list.txt && check_paths tree list.txt",
    );
    exit(&out, 0, "patched");
    let after = fs::read(dir.path().join("tree/lib/libx.dylib")).unwrap();
    assert_eq!(count(&after, b"/ocui-test/plain-dir/long-name"), 0);
    assert_eq!(count(&after, b"/System/ocui-none\0"), 1);
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(
        dir.path(),
        &["/ocui-test/plain-dir/long-name"],
        list,
        "check_paths tree list.txt",
    );
    exit(&out, 1, "left in place");
    assert!(
        text(&out.stdout).contains(
            "lib/libx.dylib: compiled-in path /ocui-test/plain-dir/long-name is not neutralised"
        ),
        "{}",
        text(&out.stdout)
    );
}

/// N9 (task 034.02 Known limit K4): every entry of this host's `/` and every top-level name of
/// `/usr/share/firmlinks` is on `lib.sh ROOT_ENTRIES` (letter case ignored). A host with an extra
/// root entry (synthetic.conf: /nix, /sw) fails here until the name is added to `ROOT_ENTRIES`.
#[test]
fn root_entries_cover_this_hosts_root() {
    let dir = tempfile::tempdir().unwrap();
    let out = lib_call(dir.path(), "printf %s \"$ROOT_ENTRIES\"", "", &[]);
    exit(&out, 0, "ROOT_ENTRIES");
    let roots: Vec<String> = text(&out.stdout)
        .split(' ')
        .map(str::to_lowercase)
        .collect();
    let mut names: Vec<String> = fs::read_dir("/")
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    if let Ok(firm) = fs::read_to_string("/usr/share/firmlinks") {
        for l in firm.lines() {
            if let Some(top) = l.split('\t').next().and_then(|p| p.split('/').nth(1)) {
                names.push(top.to_owned());
            }
        }
    }
    for n in names {
        assert!(
            roots.contains(&n.to_lowercase()),
            "/{n} is not on lib.sh ROOT_ENTRIES: add it"
        );
    }
}

/// Writes an executable `#!/bin/sh` stub `name` with `body` into `dir/bin`; returns a `PATH`
/// that puts it first.
fn stub_tool(dir: &Path, name: &str, body: &str) -> String {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join(name), format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display())
}

/// Runs `check_paths tree list.txt` in `dir` (built by [`lib_sh`]) with `pre` before it and
/// `PATH` = `path` when given.
fn check_with(dir: &Path, pre: &str, path: Option<&str>) -> Output {
    let mut env = vec![];
    if let Some(p) = path {
        env.push(("PATH", p));
    }
    lib_call(dir, &format!("{pre}\ncheck_paths tree list.txt"), "", &env)
}

/// N11 (task 034.02 F2, guard default on a tool error): when `path_classify` (test-defined
/// replacements) exits non-zero, prints nothing or prints fewer lines than runs, `check_paths`
/// fails with `path check failed`; control: the real function passes plain runs.
#[test]
fn check_paths_fails_closed_on_classify_errors() {
    let line = "lib/libx.dylib: path check failed";
    for f in [
        "path_classify() { cat >/dev/null; return 2; }",
        "path_classify() { cat >/dev/null; }",
        "path_classify() { head -n 1 | awk -F'\\t' '{print $1 \"\\tsealed\\t\" $2}'; }",
    ] {
        let dir = tempfile::tempdir().unwrap();
        exit(
            &lib_sh(dir.path(), &["/S", "2/", "/AA"], "", ":"),
            0,
            "build",
        );
        let out = check_with(dir.path(), f, None);
        exit(&out, 1, f);
        assert!(
            text(&out.stdout).contains(line),
            "{f}: {}",
            text(&out.stdout)
        );
    }
    let dir = tempfile::tempdir().unwrap();
    exit(
        &lib_sh(dir.path(), &["/S", "2/", "/AA"], "", ":"),
        0,
        "build",
    );
    exit(&check_with(dir.path(), ":", None), 0, "control");
}

/// N11b (task 034.02 F2, patch side): the same failures make `patch_paths` refuse with nothing
/// written.
#[test]
fn patch_paths_fails_closed_on_classify_errors() {
    let list = "libx.dylib\tpatch\t/ocui-test/plain-dir/long-name\twhy\n";
    for f in [
        "path_classify() { cat >/dev/null; return 2; }",
        "path_classify() { cat >/dev/null; }",
        "path_classify() { head -n 1 | awk -F'\\t' '{print $1 \"\\tpatch\\t\" $2}'; }",
    ] {
        let dir = tempfile::tempdir().unwrap();
        exit(
            &lib_sh(
                dir.path(),
                &["/ocui-test/plain-dir/long-name", "/S"],
                list,
                ":",
            ),
            0,
            "build",
        );
        let lib = dir.path().join("tree/lib/libx.dylib");
        let before = fs::read(&lib).unwrap();
        let out = lib_call(
            dir.path(),
            &format!("{f}\npatch_paths tree/lib/libx.dylib lib/libx.dylib list.txt"),
            "",
            &[],
        );
        exit(&out, 1, f);
        assert!(
            text(&out.stdout).contains("lib/libx.dylib: path check failed"),
            "{f}: {}",
            text(&out.stdout)
        );
        assert_eq!(fs::read(&lib).unwrap(), before, "{f}");
    }
}

/// N11c (task 034.02 F2): with `ROOT_ENTRIES` empty `path_classify` exits 2 before printing, and
/// `check_paths` fails.
#[test]
fn empty_root_entries_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("list.txt"), "").unwrap();
    let out = lib_call(
        dir.path(),
        "ROOT_ENTRIES=; path_classify list.txt libx.dylib",
        "1\t/S\n",
        &[],
    );
    exit(&out, 2, "path_classify");
    assert_eq!(text(&out.stdout), "");
    let dir = tempfile::tempdir().unwrap();
    exit(&lib_sh(dir.path(), &["/S"], "", ":"), 0, "build");
    let out = check_with(dir.path(), "ROOT_ENTRIES=", None);
    exit(&out, 1, "check_paths");
    assert!(text(&out.stdout).contains("lib/libx.dylib: path check failed"));
}

/// N11d/N11h (task 034.02 F2, R12): a line whose offset is `-` is kind `none`, before the row
/// lookup (a `keep` row of its text admits nothing); an unthinnable slice (test-defined `lipo`)
/// fails `check_paths`.
#[test]
fn unreadable_lines_are_never_admitted() {
    for s in [
        "<unreadable slice x86_64>",
        "<unreadable section 4096>",
        "<unreadable file>",
    ] {
        assert_eq!(kinds_of(&format!("-\t{s}\n"), &[]), ["none"], "{s}");
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("list.txt"),
            format!("libx.dylib\tkeep\t{s}\twhy\n"),
        )
        .unwrap();
        let out = lib_call(
            dir.path(),
            "path_classify list.txt libx.dylib",
            &format!("-\t{s}\n"),
            &[],
        );
        exit(&out, 0, s);
        assert_eq!(
            text(&out.stdout),
            format!("-\tnone\t{s}\n"),
            "{s} with a keep row"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    macho_shape(dir.path(), "const char *s = \"/S\";\n", "fat2");
    let path = stub_tool(
        dir.path(),
        "lipo",
        "case \"$1\" in -archs) echo 'x86_64 arm64' ;; *) exit 1 ;; esac",
    );
    let out = check_with(dir.path(), ":", Some(&path));
    exit(&out, 1, "unthinnable");
    assert!(
        text(&out.stdout).contains(
            "lib/libx.dylib: compiled-in path <unreadable slice x86_64> is not in bundled-paths.txt"
        ),
        "{}",
        text(&out.stdout)
    );
}

/// N11e (task 034.02 F2): a section whose read pipeline fails (test-defined `tr` exiting 1)
/// prints an `<unreadable section …>` line, which fails `check_paths`.
#[test]
fn failing_section_pipeline_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    exit(&lib_sh(dir.path(), &["/S"], "", ":"), 0, "build");
    let path = stub_tool(dir.path(), "tr", "exit 1");
    let out = check_with(dir.path(), ":", Some(&path));
    exit(&out, 1, "tr");
    assert!(
        text(&out.stdout).contains("lib/libx.dylib: compiled-in path <unreadable section "),
        "{}",
        text(&out.stdout)
    );
}

/// N11f (task 034.02 G1): an `otool` that fails or lists no section makes the whole file read,
/// so a test-defined path in it is reported.
#[test]
fn failing_section_list_reads_whole_file() {
    for body in ["exit 1", "echo 'x:'"] {
        let dir = tempfile::tempdir().unwrap();
        exit(
            &lib_sh(dir.path(), &["/ocui-test-defined/g1"], "", ":"),
            0,
            "build",
        );
        let path = stub_tool(dir.path(), "otool", body);
        let out = check_with(dir.path(), ":", Some(&path));
        exit(&out, 1, body);
        assert!(
            text(&out.stdout).contains(
                "lib/libx.dylib: compiled-in path /ocui-test-defined/g1 is not in bundled-paths.txt"
            ),
            "{body}: {}",
            text(&out.stdout)
        );
    }
    let out = stub_macho_sections("x:\n", 0);
    exit(&out, 0, "no section");
    assert_eq!(text(&out.stdout), format!("0 {STUB_FILE_SIZE}\n"));
}

/// N11g (task 034.02 G1): a `lipo` whose `-archs` fails on a universal file makes `check_paths`
/// fail on an `<unreadable file>` line.
#[test]
fn failing_archs_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    macho_shape(dir.path(), "const char *s = \"/S\";\n", "fat2");
    let path = stub_tool(dir.path(), "lipo", "exit 1");
    let out = check_with(dir.path(), ":", Some(&path));
    exit(&out, 1, "lipo -archs");
    assert!(
        text(&out.stdout).contains(
            "lib/libx.dylib: compiled-in path <unreadable file> is not in bundled-paths.txt"
        ),
        "{}",
        text(&out.stdout)
    );
}

// ---- Task 034.02 round 2: T at the word's end; every slice of a universal file ----

/// N12 (task 034.02 round 2, review F1): a word holding a `/` that ends with a root-entry name
/// (`abc/tmp`: its suffix `tmp` / `/tmp` names `/tmp` from cwd `/`) fails `check_paths`, as a
/// cstring and in a `__DATA,__data` array; control: `abc/tmpx` passes.
#[test]
fn check_paths_reports_root_entry_at_word_end() {
    let shapes = ["abc/tmp", "x/Users", "x/../tmp", "lib/private", "a/xtmp"];
    for (how, body) in [
        (
            "cstring",
            shapes
                .iter()
                .enumerate()
                .fold(String::new(), |mut acc, (i, s)| {
                    use std::fmt::Write as _;
                    writeln!(acc, "const char *s{i} = \"{s}\";").unwrap();
                    acc
                }),
        ),
        (
            "__DATA,__data",
            runs_array("ocui_d", "__DATA,__data", false, &shapes),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let out = lib_sh_c(dir.path(), &body, "", "check_paths tree list.txt");
        exit(&out, 1, how);
        for s in shapes {
            assert!(
                text(&out.stdout).contains(&format!(
                    "lib/libx.dylib: compiled-in path {s} is not in bundled-paths.txt"
                )),
                "{how} {s}: {}",
                text(&out.stdout)
            );
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let out = lib_sh(dir.path(), &["abc/tmpx"], "", "check_paths tree list.txt");
    exit(&out, 0, "control abc/tmpx");
}

/// The C source of the round-2 security probe: one path in `__DATA,__data`, one cstring.
const SLICE_SRC: &str = "__attribute__((used)) static char d1[] = \"\\x90/ocui-rev/zz-data-one\\x90\";\n\
__attribute__((used)) static const char c1[] = \"/ocui-rev/zz-const-two\";\n\
int f(void) { return 1; }\n";

/// Builds `dir/tree/lib/libx.dylib` from `src` in the Mach-O shape `shape` (closed list: `thin`
/// `x86_64`; `fat2` / `fat64-2` two slices, fat32 / fat64 header; `fat1-x86_64`, `fat1-arm64`
/// (`lipo -remove` of the other slice); `fat1-create` (`lipo -create` of one input); `fat64-1`)
/// and an empty `dir/list.txt`; asserts the file's magic and slice count are the shape's.
fn macho_shape(dir: &Path, src: &str, shape: &str) {
    fs::write(dir.join("x.c"), src).unwrap();
    let p = |n: &str| dir.join(n).to_str().unwrap().to_owned();
    for (arch, out) in [("x86_64", "x86.dylib"), ("arm64", "arm.dylib")] {
        sh(
            "cc",
            &["-dynamiclib", "-arch", arch, &p("x.c"), "-o", &p(out)],
        );
    }
    sh(
        "lipo",
        &[
            "-create",
            &p("x86.dylib"),
            &p("arm.dylib"),
            "-output",
            &p("fat2"),
        ],
    );
    let lib = dir.join("tree/lib");
    fs::create_dir_all(&lib).unwrap();
    let dst = lib.join("libx.dylib");
    let dst_s = dst.to_str().unwrap();
    let (magic, slices): ([u8; 4], Option<u32>) = match shape {
        "thin" => {
            fs::copy(dir.join("x86.dylib"), &dst).unwrap();
            ([0xcf, 0xfa, 0xed, 0xfe], None)
        }
        "fat2" => {
            fs::copy(dir.join("fat2"), &dst).unwrap();
            ([0xca, 0xfe, 0xba, 0xbe], Some(2))
        }
        "fat64-2" => {
            sh(
                "lipo",
                &[
                    "-create",
                    "-fat64",
                    &p("x86.dylib"),
                    &p("arm.dylib"),
                    "-output",
                    dst_s,
                ],
            );
            ([0xca, 0xfe, 0xba, 0xbf], Some(2))
        }
        "fat1-x86_64" => {
            sh("lipo", &[&p("fat2"), "-remove", "arm64", "-output", dst_s]);
            ([0xca, 0xfe, 0xba, 0xbe], Some(1))
        }
        "fat1-arm64" => {
            sh("lipo", &[&p("fat2"), "-remove", "x86_64", "-output", dst_s]);
            ([0xca, 0xfe, 0xba, 0xbe], Some(1))
        }
        "fat1-create" => {
            sh("lipo", &["-create", &p("x86.dylib"), "-output", dst_s]);
            ([0xca, 0xfe, 0xba, 0xbe], Some(1))
        }
        "fat64-1" => {
            sh(
                "lipo",
                &["-create", "-fat64", &p("x86.dylib"), "-output", dst_s],
            );
            ([0xca, 0xfe, 0xba, 0xbf], Some(1))
        }
        other => panic!("unknown shape {other}"),
    };
    let bytes = fs::read(&dst).unwrap();
    assert_eq!(bytes[..4], magic, "{shape}: magic");
    if let Some(n) = slices {
        assert_eq!(
            u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            n,
            "{shape}: nfat_arch"
        );
    }
    fs::write(dir.join("list.txt"), "").unwrap();
}

/// N13 (task 034.02 round 2, security F1): every Mach-O shape, one-slice universal files (fat32
/// and fat64, made by `lipo -remove` or by `lipo -create` of one input) included, is read at
/// the bytes otool describes: both test-defined paths are reported.
#[test]
fn check_paths_reads_every_slice_of_universal_files() {
    for shape in [
        "thin",
        "fat2",
        "fat64-2",
        "fat1-x86_64",
        "fat1-arm64",
        "fat1-create",
        "fat64-1",
    ] {
        let dir = tempfile::tempdir().unwrap();
        macho_shape(dir.path(), SLICE_SRC, shape);
        let out = check_with(dir.path(), ":", None);
        exit(&out, 1, shape);
        for s in ["/ocui-rev/zz-data-one", "/ocui-rev/zz-const-two"] {
            assert!(
                text(&out.stdout).contains(&format!(
                    "lib/libx.dylib: compiled-in path {s} is not in bundled-paths.txt"
                )),
                "{shape} {s}: {}",
                text(&out.stdout)
            );
        }
    }
}

/// N13b (task 034.02 round 2, security F1 patch row): a `patch` row's string in a one-slice
/// universal file is not patched (`cannot patch a universal file`, file unchanged) and stays
/// reported as `not neutralised`.
#[test]
fn patch_row_in_one_slice_universal_file_refused() {
    for shape in ["fat1-create", "fat64-1"] {
        let dir = tempfile::tempdir().unwrap();
        macho_shape(dir.path(), SLICE_SRC, shape);
        fs::write(
            dir.path().join("list.txt"),
            "libx.dylib\tpatch\t/ocui-rev/zz-data-one\twhy\n\
             libx.dylib\tkeep\t/ocui-rev/zz-const-two\twhy\n",
        )
        .unwrap();
        let lib = dir.path().join("tree/lib/libx.dylib");
        let before = fs::read(&lib).unwrap();
        let out = lib_call(
            dir.path(),
            "patch_paths tree/lib/libx.dylib lib/libx.dylib list.txt",
            "",
            &[],
        );
        exit(&out, 1, shape);
        assert_eq!(
            text(&out.stdout),
            "lib/libx.dylib: cannot patch a universal file\n",
            "{shape}"
        );
        assert_eq!(fs::read(&lib).unwrap(), before, "{shape}: unchanged");
        let out = check_with(dir.path(), ":", None);
        exit(&out, 1, shape);
        assert_eq!(
            text(&out.stdout),
            "lib/libx.dylib: compiled-in path /ocui-rev/zz-data-one is not neutralised\n",
            "{shape}"
        );
    }
}

/// N13c (task 034.02 round 2, security F1 class: lipo describing other slices than the header
/// holds): test-defined `lipo` stubs on a two-slice universal file. `-archs` naming fewer, more or
/// repeated archs than `nfat_arch`, or nothing, → `<unreadable file>`; a `-thin` whose output is
/// not a thin Mach-O (a copy of the universal file) → `<not a thin Mach-O>`. Control: the stub
/// passing every call to the real lipo reports both paths.
#[test]
fn universal_slice_list_mismatch_fails_closed() {
    let real = "exec /usr/bin/lipo \"$@\"";
    let cases = [
        ("echo x86_64", "<unreadable file>"),
        ("echo 'x86_64 x86_64'", "<unreadable file>"),
        ("echo 'x86_64 arm64 i386'", "<unreadable file>"),
        ("echo", "<unreadable file>"),
        ("echo 'cputype (7) cpusubtype (3)'", "<unreadable file>"),
    ];
    for (archs, line) in cases {
        let dir = tempfile::tempdir().unwrap();
        macho_shape(dir.path(), SLICE_SRC, "fat2");
        let path = stub_tool(
            dir.path(),
            "lipo",
            &format!("case \"$1\" in -archs) {archs} ;; *) {real} ;; esac"),
        );
        let out = check_with(dir.path(), ":", Some(&path));
        exit(&out, 1, archs);
        assert!(
            text(&out.stdout).contains(&format!(
                "lib/libx.dylib: compiled-in path {line} is not in bundled-paths.txt"
            )),
            "{archs}: {}",
            text(&out.stdout)
        );
        assert!(
            !text(&out.stdout).contains("/ocui-rev/"),
            "{archs}: read anyway"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    macho_shape(dir.path(), SLICE_SRC, "fat1-create");
    let path = stub_tool(
        dir.path(),
        "lipo",
        &format!("case \"$1\" in -thin) cp \"$5\" \"$4\" ;; *) {real} ;; esac"),
    );
    let out = check_with(dir.path(), ":", Some(&path));
    exit(&out, 1, "-thin copies the fat file");
    assert_eq!(
        text(&out.stdout),
        "lib/libx.dylib: compiled-in path <not a thin Mach-O> is not in bundled-paths.txt\n"
    );
    let dir = tempfile::tempdir().unwrap();
    macho_shape(dir.path(), SLICE_SRC, "fat2");
    let path = stub_tool(dir.path(), "lipo", real);
    let out = check_with(dir.path(), ":", Some(&path));
    exit(&out, 1, "control");
    assert!(text(&out.stdout).contains("/ocui-rev/zz-data-one"));
    assert!(text(&out.stdout).contains("/ocui-rev/zz-const-two"));
}

/// N13d (task 034.02 round 2, `macho_kind` default): a bundled file whose first four bytes are
/// not one of the six listed magics is not read and fails with `<unreadable file>`: a text file, a
/// static archive (`ar`), a three-byte file, an empty file, the byte-swapped fat magic and a
/// test-defined magic one byte off the fat magic. `path_strings` on a universal file prints only
/// `<not a thin Mach-O>`. `macho_kind` on each listed magic names its kind.
#[test]
fn macho_kind_default_refuses() {
    let tail = b"\0\0\0\x01/ocui-test-defined/kind\0".as_slice();
    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        ("text", b"/ocui-test-defined/kind\n".to_vec()),
        ("three bytes", b"/a/".to_vec()),
        ("empty", vec![]),
        ("fat cigam", [&[0xbe, 0xba, 0xfe, 0xca][..], tail].concat()),
        (
            "test-defined magic",
            [&[0xca, 0xfe, 0xba, 0xbd][..], tail].concat(),
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.c"),
        "const char *s = \"/ocui-test-defined/kind\";\n",
    )
    .unwrap();
    let p = |n: &str| dir.path().join(n).to_str().unwrap().to_owned();
    sh("cc", &["-c", &p("a.c"), "-o", &p("a.o")]);
    sh("ar", &["rcs", &p("liba.a"), &p("a.o")]);
    cases.push(("ar archive", fs::read(dir.path().join("liba.a")).unwrap()));
    for (name, bytes) in cases {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("tree/lib")).unwrap();
        fs::write(dir.path().join("tree/lib/libx.dylib"), &bytes).unwrap();
        fs::write(dir.path().join("list.txt"), "").unwrap();
        let out = check_with(dir.path(), ":", None);
        exit(&out, 1, name);
        assert_eq!(
            text(&out.stdout),
            "lib/libx.dylib: compiled-in path <unreadable file> is not in bundled-paths.txt\n",
            "{name}"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    macho_shape(dir.path(), SLICE_SRC, "fat1-create");
    let out = lib_call(dir.path(), "path_strings tree/lib/libx.dylib", "", &[]);
    exit(&out, 0, "path_strings fat");
    assert_eq!(text(&out.stdout), "-\t<not a thin Mach-O>\n");
    for (bytes, kind) in [
        ([0xfe, 0xed, 0xfa, 0xce], "thin"),
        ([0xfe, 0xed, 0xfa, 0xcf], "thin"),
        ([0xce, 0xfa, 0xed, 0xfe], "thin"),
        ([0xcf, 0xfa, 0xed, 0xfe], "thin"),
        ([0xca, 0xfe, 0xba, 0xbe], "fat"),
        ([0xca, 0xfe, 0xba, 0xbf], "fat"),
        ([0xca, 0xfe, 0xba, 0xbd], "other"),
        ([0xcf, 0xfa, 0xed, 0xff], "other"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("f"), [&bytes[..], &[0u8; 28][..]].concat()).unwrap();
        let out = lib_call(dir.path(), "macho_kind f", "", &[]);
        assert_eq!(text(&out.stdout), format!("{kind}\n"), "{bytes:02x?}");
    }
}

/// N13e (task 034.02 round 2, security F1 class: a section otool describes as holding bytes is
/// read): a section of size above 0 at offset 0 that is not a zerofill type makes the whole file
/// read; a zerofill section (types 1, 12, 18) at offset 0 is skipped (control).
#[test]
fn macho_sections_offset_zero_reads_whole_file() {
    let whole = format!("0 {STUB_FILE_SIZE}\n");
    for flags in ["0x00000000", "0x00000002", "0x00000400"] {
        let out = stub_macho_sections(&stub_listing(&[("__DATA", "__data", 0, flags)]), 0);
        exit(&out, 0, flags);
        assert_eq!(text(&out.stdout), whole, "{flags}");
    }
    for flags in ["0x00000001", "0x0000000c", "0x00000012"] {
        let out = stub_macho_sections(&stub_listing(&[("__DATA", "__bss", 0, flags)]), 0);
        exit(&out, 0, flags);
        assert_eq!(text(&out.stdout), "", "{flags}");
    }
}

// ---- Task 034.03: the release build's formula snapshot (OCUI_BREW_SNAPSHOT in RUNNER_TEMP). ----

/// The snapshot's file name release.yml sets.
const SNAP: &str = "brew-snapshot.json";

/// The fixture with liba as formula p11-kit 0.26.5 (the v0.1.2 Intel failure's formula).
fn p11_fx() -> Fx {
    Fx::new(&Opts {
        a_formula: "p11-kit",
        a_version: "0.26.5",
        ..Opts::default()
    })
}

/// The fixture's four formulae, p11-kit at stable `p11`.
fn p11_info(p11: &'static str) -> [(&'static str, &'static str, &'static str); 4] {
    [
        ("openconnect", licence_of("openconnect"), "9.21"),
        ("p11-kit", licence_of("p11-kit"), p11),
        ("nettle", licence_of("nettle"), "4.0"),
        ("gmp", licence_of("gmp"), "6.3.0"),
    ]
}

/// `<tmp>/runner-temp`, created: the job's temp dir.
fn runner_temp(fx: &Fx) -> PathBuf {
    let rt = fx.tmp.path().join("runner-temp");
    fs::create_dir_all(&rt).unwrap();
    rt
}

/// The homebrew-core commit of the fixture lock (task 034.05).
const CORE: &str = "cccccccccccccccccccccccccccccccccccccccc";

/// The fixture's four formulae with their pinned (lock) versions and a source checksum each.
const PINNED: [(&str, &str); 4] = [
    ("gmp", "6.3.0"),
    ("nettle", "4.0"),
    ("openconnect", "9.21"),
    ("p11-kit", "0.26.5"),
];

/// The 64-hex source checksum of a fixture formula.
fn checksum(f: &str) -> String {
    let c = char::from(b'a' + u8::try_from(f.len() % 6).unwrap());
    std::iter::repeat_n(c, 64).collect()
}

/// `brew info --json=v2` of the fixture formulae with p11-kit at `p11` (no bottles: source rows).
fn pinned_info(p11: &str) -> serde_json::Value {
    let list: Vec<serde_json::Value> = PINNED
        .iter()
        .map(|(n, v)| {
            let v = if *n == "p11-kit" { p11 } else { v };
            serde_json::json!({
                "name": n,
                "license": licence_of(n),
                "versions": { "stable": v },
                "revision": 0,
                "keg_only": false,
                "bottle": { "stable": { "files": {} } },
                "urls": { "stable": {
                    "url": format!("https://example.invalid/pinned/{n}-{v}.tar.gz"),
                    "checksum": checksum(n),
                } }
            })
        })
        .collect();
    serde_json::json!({ "formulae": list })
}

/// Stubs for `brew-install.mjs install` in `<dir>/bin`: `brew` (calls counted in `<dir>/calls`;
/// `info` answers `<dir>/info-api.json` without `HOMEBREW_NO_INSTALL_FROM_API`, else
/// `<dir>/info.json`), `git` (rev-parse → CORE) and `sw_vers` (15.6). Every fixture keg gets a
/// receipt of the pinned checkout `<dir>/brew-repo/Library/Taps/homebrew/homebrew-core`.
fn lock_stubs(fx: &Fx, dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    let brew_repo = dir.join("brew-repo");
    let tap = brew_repo.join("Library/Taps/homebrew/homebrew-core");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&tap).unwrap();
    fs::write(dir.join("info.json"), pinned_info("0.26.5").to_string()).unwrap();
    fs::write(dir.join("info-api.json"), pinned_info("0.26.6").to_string()).unwrap();
    let d = dir.display();
    let brew = fx.brew();
    let b = brew.display();
    let r = brew_repo.display();
    let stubs = [
        (
            "brew",
            format!(
                "#!/bin/sh\nd='{d}'\necho \"$*\" >>\"$d/calls\"\ncase $1 in\n--repository) echo '{r}' ;;\n--prefix) echo '{b}' ;;\n--cellar) echo '{b}/Cellar' ;;\ndeps) case $3 in --installed) ;; *) printf 'p11-kit\\nnettle\\ngmp\\n' ;; esac ;;\ninfo) if [ -n \"$HOMEBREW_NO_INSTALL_FROM_API\" ]; then cat \"$d/info.json\"; else cat \"$d/info-api.json\"; fi ;;\n*) exit 3 ;;\nesac\n"
            ),
        ),
        (
            "git",
            format!("#!/bin/sh\ncase $3 in rev-parse) echo {CORE} ;; *) exit 3 ;; esac\n"),
        ),
        ("sw_vers", "#!/bin/sh\necho 15.6\n".to_owned()),
    ];
    for (name, body) in stubs {
        fs::write(bin.join(name), body).unwrap();
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    for (n, v) in PINNED {
        let receipt = serde_json::json!({
            "poured_from_bottle": false,
            "loaded_from_api": false,
            "source": { "path": format!("{}/Formula/{}/{n}.rb", tap.display(), &n[..1]), "tap_git_head": null }
        });
        fs::write(
            fx.cellar(n, v).join("INSTALL_RECEIPT.json"),
            receipt.to_string(),
        )
        .unwrap();
    }
    bin
}

/// `node scripts/release/brew-install.mjs install openconnect` (task 034.05) with `<bin>` first on
/// PATH and the snapshot variables set, from a copy of `scripts/` in `<tmp>/bc` whose
/// `packaging/brew-lock.txt` locks the fixture and whose `packaging/bundle-openconnect.sh` runs the
/// real one with `--prefix <fx.p()>` (the closure's bundle walk is the real walk of the fixture).
fn brew_install(fx: &Fx, bin: &Path, rt: &Path) -> Output {
    let bc = fx.tmp.path().join("bc");
    for d in ["scripts/release", "scripts/lib", "packaging"] {
        fs::create_dir_all(bc.join(d)).unwrap();
    }
    for f in [
        "release/brew-install.mjs",
        "release/brew-closure.mjs",
        "lib/brew-lock.mjs",
    ] {
        fs::copy(repo().join("scripts").join(f), bc.join("scripts").join(f)).unwrap();
    }
    let rows: Vec<String> = PINNED
        .iter()
        .flat_map(|(n, v)| {
            ["arm64", "x86_64"].map(|arch| format!("{n}\t{v}\t{arch}\tsource\t{}\n", checksum(n)))
        })
        .collect();
    let lock = format!("core\t{CORE}\n{}", rows.concat());
    fs::write(bc.join("packaging/brew-lock.txt"), lock).unwrap();
    fs::write(
        bc.join("packaging/bundle-openconnect.sh"),
        format!(
            "exec /bin/bash '{}' \"$@\" --prefix '{}'\n",
            repo().join("packaging/bundle-openconnect.sh").display(),
            fx.p().display()
        ),
    )
    .unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    Command::new("node")
        .arg(bc.join("scripts/release/brew-install.mjs"))
        .args(["install", "openconnect"])
        .env("PATH", path)
        .env("CI", "true")
        .env("GITHUB_ACTIONS", "true")
        .env("RELEASE_ARCH", arch)
        .env("RUNNER_TEMP", rt)
        .env("OCUI_BREW_SNAPSHOT", SNAP)
        .output()
        .expect("node (a host tool) runs brew-install.mjs")
}

/// Runs the bundle step in snapshot mode with `RUNNER_TEMP` = `rt`.
fn run_snap(fx: &Fx, rt: &Path) -> Output {
    fx.run_env(
        &fx.p(),
        &[
            ("RUNNER_TEMP", Some(rt.to_str().unwrap())),
            ("OCUI_BREW_SNAPSHOT", Some(SNAP)),
        ],
    )
}

/// Task 034.05 AC3, §13 line 9 (and 034.03 AC1): the lock pins p11-kit 0.26.5 while Homebrew's API
/// says 0.26.6; brew-install writes the snapshot from the lock, and the real bundle step's notices
/// name the locked version and the pinned formula's source URL for every Homebrew file, without
/// running `brew`. Control: local mode (no snapshot) reads `brew info` (the API answer) and fails.
#[test]
fn release_lock_feeds_notices() {
    let fx = p11_fx();
    let rt = runner_temp(&fx);
    let stub = fx.tmp.path().join("stub");
    let bin = lock_stubs(&fx, &stub);
    fs::copy(bin.join("brew"), fx.brew().join("bin/brew")).unwrap();
    let bi = brew_install(&fx, &bin, &rt);
    exit(&bi, 0, "brew-install");
    assert_eq!(
        text(&bi.stdout),
        "brew-install: 4 formulae at the lock (core cccccccccccc, 0 installed)\n"
    );
    let calls = fs::read_to_string(stub.join("calls")).unwrap();
    let out = run_snap(&fx, &rt);
    exit(&out, 0, "bundle with the snapshot");
    assert_eq!(
        fs::read_to_string(stub.join("calls")).unwrap(),
        calls,
        "the bundle step ran brew"
    );
    let notes = fs::read_to_string(fx.notices()).unwrap();
    for row in [
        "| bin/openconnect | openconnect | 9.21 | LGPL-2.1-only | https://example.invalid/pinned/openconnect-9.21.tar.gz |",
        "| lib/libopenconnect.5.dylib | openconnect | 9.21 | LGPL-2.1-only | https://example.invalid/pinned/openconnect-9.21.tar.gz |",
        "| lib/liba.1.dylib | p11-kit | 0.26.5 | BSD-3-Clause | https://example.invalid/pinned/p11-kit-0.26.5.tar.gz |",
        "| lib/libb.1.dylib | nettle | 4.0 | GPL-2.0-or-later OR LGPL-3.0-or-later | https://example.invalid/pinned/nettle-4.0.tar.gz |",
        "| lib/libc.1.dylib | gmp | 6.3.0 | LGPL-3.0-or-later OR GPL-2.0-or-later | https://example.invalid/pinned/gmp-6.3.0.tar.gz |",
    ] {
        assert!(notes.contains(row), "{row}: {notes}");
    }
    assert!(!notes.contains("0.26.6"), "{notes}");
    // Control: local mode asks brew info (here the API answer, 0.26.6) and refuses 0.26.5.
    let out = fx.run();
    exit(&out, 1, "local mode");
    assert!(
        text(&out.stderr).contains(
            "bundle-openconnect: formula p11-kit: installed 0.26.5 is not the stable 0.26.6"
        ),
        "{}",
        text(&out.stderr)
    );
}

/// Task 034.03 AC2, §13 line 2, §8b: snapshot stable 0.26.6, installed 0.26.5 → refused.
#[test]
fn snapshot_stable_differs_refused() {
    let fx = p11_fx();
    let rt = runner_temp(&fx);
    fs::write(
        rt.join(SNAP),
        info_json(&p11_info("0.26.6"), "").to_string(),
    )
    .unwrap();
    let out = run_snap(&fx, &rt);
    exit(&out, 1, "differs");
    assert!(
        text(&out.stderr).contains("formula p11-kit: installed 0.26.5 is not the stable 0.26.6"),
        "{}",
        text(&out.stderr)
    );
    assert!(!fx.notices().exists() && !fx.out().exists());
}

/// Task 034.03 AC3, §13 line 5: every Homebrew row of the notices carries the snapshot's version,
/// licence and source URL, none the URL `brew info` would give.
#[test]
fn snapshot_feeds_notices() {
    let fx = p11_fx();
    let rt = runner_temp(&fx);
    fs::write(
        rt.join(SNAP),
        info_json(&p11_info("0.26.5"), "snap/").to_string(),
    )
    .unwrap();
    let out = run_snap(&fx, &rt);
    exit(&out, 0, "notices");
    let notes = fs::read_to_string(fx.notices()).unwrap();
    for row in [
        "| bin/openconnect | openconnect | 9.21 | LGPL-2.1-only | https://example.invalid/snap/openconnect-9.21.tar.gz |",
        "| lib/libopenconnect.5.dylib | openconnect | 9.21 | LGPL-2.1-only | https://example.invalid/snap/openconnect-9.21.tar.gz |",
        "| lib/liba.1.dylib | p11-kit | 0.26.5 | BSD-3-Clause | https://example.invalid/snap/p11-kit-0.26.5.tar.gz |",
        "| lib/libb.1.dylib | nettle | 4.0 | GPL-2.0-or-later OR LGPL-3.0-or-later | https://example.invalid/snap/nettle-4.0.tar.gz |",
        "| lib/libc.1.dylib | gmp | 6.3.0 | LGPL-3.0-or-later OR GPL-2.0-or-later | https://example.invalid/snap/gmp-6.3.0.tar.gz |",
    ] {
        assert!(notes.contains(row), "{row}: {notes}");
    }
    for f in [
        "openconnect-9.21",
        "p11-kit-0.26.5",
        "nettle-4.0",
        "gmp-6.3.0",
    ] {
        assert!(
            !notes.contains(&format!("https://example.invalid/{f}.tar.gz")),
            "{f}: {notes}"
        );
    }
}

/// How a refusal row sets up `RUNNER_TEMP` and the snapshot.
enum Shape {
    /// The snapshot file holds these bytes.
    Bytes(String),
    /// No snapshot file (brew-install failed or was skipped).
    Missing,
    /// A symlink at the snapshot path to a valid snapshot outside `RUNNER_TEMP`.
    Symlink,
    /// A directory at the snapshot path.
    Dir,
    /// `OCUI_BREW_SNAPSHOT` set to this value; a valid snapshot sits at `RUNNER_TEMP/brew-snapshot.json`
    /// and at its parent.
    Name(&'static str),
    /// `RUNNER_TEMP` set to this value (`None`: unset; `Some("<absent>")`: an absent absolute dir).
    RunnerTemp(Option<&'static str>),
}

/// The p11-kit snapshot (stable 0.26.5) with one change to p11-kit's entry.
fn snap_without(pointer: &str) -> String {
    let mut v = info_json(&p11_info("0.26.5"), "");
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    v.pointer_mut(&format!("/formulae/1{parent}"))
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove(key)
        .unwrap();
    v.to_string()
}

/// Task 034.03 AC2, §13 lines 3-4, §8b, Guards 4 / G4a / G4b: every refused snapshot shape exits
/// 1 naming it, removes stale outputs and never runs `brew`.
#[test]
fn snapshot_shapes_refused() {
    let fx = p11_fx();
    let rt = runner_temp(&fx);
    let called = fx.p().join("brew-called");
    fs::write(
        fx.brew().join("bin/brew"),
        format!("#!/bin/sh\n: >'{}'\nexit 1\n", called.display()),
    )
    .unwrap();
    let valid = info_json(&p11_info("0.26.5"), "").to_string();
    let snap = rt.join(SNAP);
    let path = snap.display().to_string();
    let missing = format!("brew snapshot {path} is missing, a symlink or not a regular file");
    let malformed = format!("brew snapshot {path} is malformed or empty");
    let name_msg =
        |v: &str| format!("OCUI_BREW_SNAPSHOT '{v}' is not a file name in the job's temp dir");
    let mut agpl = info_json(&p11_info("0.26.5"), "");
    agpl["formulae"][1]["license"] = serde_json::json!("AGPL-3.0-only");
    let rows: Vec<(&str, Shape, String)> = vec![
        (
            "gmp missing",
            Shape::Bytes(info_json(&p11_info("0.26.5")[..3], "").to_string()),
            "the brew snapshot has no formula gmp".into(),
        ),
        ("not JSON", Shape::Bytes("nope".into()), malformed.clone()),
        ("empty file", Shape::Bytes(String::new()), malformed.clone()),
        (
            "formulae an object",
            Shape::Bytes(r#"{"formulae":{}}"#.into()),
            malformed.clone(),
        ),
        (
            "formulae empty",
            Shape::Bytes(r#"{"formulae":[]}"#.into()),
            malformed.clone(),
        ),
        (
            "top-level list",
            Shape::Bytes("[]".into()),
            malformed.clone(),
        ),
        (
            "no licence",
            Shape::Bytes(snap_without("/license")),
            "formula p11-kit has no licence in the brew snapshot".into(),
        ),
        (
            "no stable",
            Shape::Bytes(snap_without("/versions/stable")),
            "formula p11-kit has no stable version in the brew snapshot".into(),
        ),
        (
            "no URL",
            Shape::Bytes(snap_without("/urls/stable/url")),
            "formula p11-kit has no source URL in the brew snapshot".into(),
        ),
        (
            "licence AGPL",
            Shape::Bytes(agpl.to_string()),
            "formula p11-kit: licence 'AGPL-3.0-only' differs from packaging/bundled-licences.txt"
                .into(),
        ),
        ("no file", Shape::Missing, missing.clone()),
        ("symlink", Shape::Symlink, missing.clone()),
        ("directory", Shape::Dir, missing.clone()),
        (
            "parent dir",
            Shape::Name("../brew-snapshot.json"),
            name_msg("../brew-snapshot.json"),
        ),
        (
            "absolute",
            Shape::Name("/tmp/ocui-q9.json"),
            name_msg("/tmp/ocui-q9.json"),
        ),
        ("subdir", Shape::Name("a/b.json"), name_msg("a/b.json")),
        (
            "not .json",
            Shape::Name("ocui-q9.txt"),
            name_msg("ocui-q9.txt"),
        ),
        (
            "upper case",
            Shape::Name("Ocui.json"),
            name_msg("Ocui.json"),
        ),
        ("bare .json", Shape::Name(".json"), name_msg(".json")),
        ("empty", Shape::Name(""), name_msg("")),
        (
            "leading dash",
            Shape::Name("-q9.json"),
            name_msg("-q9.json"),
        ),
        (
            "non-ASCII",
            Shape::Name("brew-snäpshot.json"),
            name_msg("brew-snäpshot.json"),
        ),
        (
            "trailing newline",
            Shape::Name("brew-snapshot.json\n"),
            name_msg("brew-snapshot.json\n"),
        ),
        (
            "RUNNER_TEMP unset",
            Shape::RunnerTemp(None),
            "RUNNER_TEMP '' is not an absolute directory".into(),
        ),
        (
            "RUNNER_TEMP relative",
            Shape::RunnerTemp(Some("ocui-rel")),
            "RUNNER_TEMP 'ocui-rel' is not an absolute directory".into(),
        ),
        (
            "RUNNER_TEMP absent",
            Shape::RunnerTemp(Some("<absent>")),
            "is not an absolute directory".into(),
        ),
    ];
    let outside = fx.tmp.path().join("outside.json");
    fs::write(&outside, &valid).unwrap();
    let absent = fx.tmp.path().join("absent").display().to_string();
    for (name, shape, want) in rows {
        let _ = fs::remove_file(&snap);
        let _ = fs::remove_dir_all(&snap);
        let _ = fs::remove_file(&called);
        fs::create_dir_all(fx.out().join("lib")).unwrap();
        fs::write(fx.notices(), "stale").unwrap();
        let rts = rt.to_str().unwrap();
        let mut var = Some(SNAP);
        let mut temp = Some(rts);
        match &shape {
            Shape::Bytes(b) => fs::write(&snap, b).unwrap(),
            Shape::Missing => {}
            Shape::Symlink => symlink(&outside, &snap).unwrap(),
            Shape::Dir => fs::create_dir(&snap).unwrap(),
            Shape::Name(v) => {
                fs::write(&snap, &valid).unwrap();
                fs::write(fx.tmp.path().join(SNAP), &valid).unwrap();
                var = Some(v);
            }
            Shape::RunnerTemp(v) => {
                fs::write(&snap, &valid).unwrap();
                temp = match v {
                    Some("<absent>") => Some(absent.as_str()),
                    other => *other,
                };
            }
        }
        let out = fx.run_env(
            &fx.p(),
            &[("RUNNER_TEMP", temp), ("OCUI_BREW_SNAPSHOT", var)],
        );
        exit(&out, 1, name);
        assert!(
            text(&out.stderr).contains(&want),
            "{name}: {}",
            text(&out.stderr)
        );
        assert!(
            !fx.notices().exists() && !fx.out().exists(),
            "{name}: stale outputs left"
        );
        assert!(!called.exists(), "{name}: brew ran");
    }
}

// ---- Task 034.04 (§8b Guard B, §13 line 3): a keg restored from the release build's cache runs
// every guard an uncached build runs. ----

/// What a restore row changes from the default fixture.
struct Restored {
    name: &'static str,
    opts: Opts,
    /// gnutls' stable version in the snapshot.
    stable: &'static str,
    exit: i32,
    /// A stderr fragment (failing rows).
    err: &'static str,
}

/// Moves liba's keg (formula `af` at `v`) into `<tmp>/ws/.ocui-brew-cache/<af>/<v>` (with an
/// `INSTALL_RECEIPT.json`, as Homebrew writes), removes its opt link, then runs
/// `node scripts/release/brew-cache.mjs restore` (a cache hit) with a stub `brew` that reports it
/// unlinked: the keg is copied back by the restore step and linked again.
fn restore_from_cache(fx: &Fx, rt: &Path, af: &str, v: &str) {
    let ws = fx.tmp.path().join("ws");
    let staged = ws.join(".ocui-brew-cache").join(af).join(v);
    fs::create_dir_all(staged.parent().unwrap()).unwrap();
    fs::rename(fx.cellar(af, v), &staged).unwrap();
    fs::remove_dir(fx.brew().join("Cellar").join(af)).unwrap();
    fs::write(staged.join("INSTALL_RECEIPT.json"), "{}\n").unwrap();
    fs::remove_file(fx.brew().join("opt").join(af)).unwrap();
    let plan = serde_json::json!({
        "cellar": fx.brew().join("Cellar"),
        "prefix": fx.brew(),
        "formulae": [{ "name": af, "pkg_version": v, "keg_only": false }],
    });
    fs::write(rt.join("ocui-brew-plan.json"), plan.to_string()).unwrap();
    let bin = fx.tmp.path().join("cache-stub");
    fs::create_dir_all(&bin).unwrap();
    let info = format!("{{\"formulae\":[{{\"name\":\"{af}\",\"linked_keg\":null}}]}}");
    fs::write(
        bin.join("brew"),
        format!(
            "#!/bin/sh\ncase $1 in\ninfo) echo '{info}' ;;\nlink | postinstall) exit 0 ;;\n*) exit 3 ;;\nesac\n"
        ),
    )
    .unwrap();
    fs::set_permissions(bin.join("brew"), fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new("node")
        .arg(repo().join("scripts/release/brew-cache.mjs"))
        .arg("restore")
        .current_dir(&ws)
        .env(
            "PATH",
            format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
        )
        .env("CI", "true")
        .env("GITHUB_ACTIONS", "true")
        .env("RUNNER_TEMP", rt)
        .env("CACHE_HIT", "true")
        .output()
        .expect("node (a host tool) runs brew-cache.mjs");
    exit(&out, 0, "brew-cache restore");
    assert_eq!(
        text(&out.stdout),
        "brew-cache: hit (1 kegs restored, 1 linked)\n"
    );
    assert!(fx.cellar(af, v).join("lib/liba.1.dylib").is_file());
    assert_eq!(
        fs::read_link(fx.brew().join("opt").join(af)).unwrap(),
        PathBuf::from(format!("../Cellar/{af}/{v}"))
    );
}

#[test]
fn restored_keg_runs_every_guard() {
    let rows = [
        Restored {
            name: "ok",
            opts: Opts::default(),
            stable: "3.8.14",
            exit: 0,
            err: "",
        },
        Restored {
            name: "Guard 4: restored keg 3.8.14, snapshot stable 3.8.15",
            opts: Opts::default(),
            stable: "3.8.15",
            exit: 1,
            err: "bundle-openconnect: formula gnutls: installed 3.8.14 is not the stable 3.8.15",
        },
        Restored {
            name: "path scan: a restored dylib naming /usr/local/etc/x",
            opts: Opts {
                a_extra: "const char *p = \"/usr/local/etc/x\";\n",
                ..Opts::default()
            },
            stable: "3.8.14",
            exit: 1,
            err: "lib/liba.1.dylib: compiled-in path /usr/local/etc/x is not in bundled-paths.txt",
        },
        Restored {
            name: "notices: a restored keg of a formula without a licence row",
            opts: Opts {
                a_formula: "ocui-test-formula",
                ..Opts::default()
            },
            stable: "3.8.14",
            exit: 1,
            err: "formula ocui-test-formula (MIT) has no row in packaging/bundled-licences.txt",
        },
    ];
    for row in rows {
        let af = row.opts.a_formula;
        let snapshot = info_json(
            &[
                ("openconnect", licence_of("openconnect"), "9.21"),
                (af, licence_of(af), row.stable),
                ("nettle", licence_of("nettle"), "4.0"),
                ("gmp", licence_of("gmp"), "6.3.0"),
            ],
            "",
        );
        let mut seen = Vec::new();
        for restored in [false, true] {
            let fx = Fx::new(&row.opts);
            let rt = runner_temp(&fx);
            fs::write(rt.join(SNAP), snapshot.to_string()).unwrap();
            if restored {
                restore_from_cache(&fx, &rt, af, row.opts.a_version);
            }
            let out = run_snap(&fx, &rt);
            let label = format!(
                "{} ({})",
                row.name,
                if restored { "restored" } else { "fresh" }
            );
            exit(&out, row.exit, &label);
            let err = text(&out.stderr).replace(fx.tmp.path().to_str().unwrap(), "<tmp>");
            assert!(err.contains(row.err), "{label}: {err}");
            if row.exit != 0 {
                assert!(!fx.out().exists() && !fx.notices().exists(), "{label}");
            }
            seen.push((out.status.code(), err));
        }
        assert_eq!(seen[0], seen[1], "{}: fresh and restored differ", row.name);
    }
}

/// Runs `bundle-openconnect.sh --formulae` (task 034.04, Guard 4 closure ruling) with `args`
/// after it and `OCUI_BREW_SNAPSHOT` set to each `snapshot` value (`None` removes it).
fn run_formulae(args: &[&str], snapshot: Option<&str>) -> Output {
    let mut c = Command::new("bash");
    c.arg(repo().join("packaging/bundle-openconnect.sh"))
        .arg("--formulae")
        .args(args);
    match snapshot {
        Some(v) => c.env("OCUI_BREW_SNAPSHOT", v),
        None => c.env_remove("OCUI_BREW_SNAPSHOT"),
    };
    c.output().unwrap()
}

/// Guard 4 closure ruling: `--formulae` prints the formula of every file the bundle walk reaches
/// (p11-kit when a loaded dylib is p11-kit's), writes nothing, and fails closed (exit 1, nothing on
/// stdout) on every walk refusal, i.e. a loaded dylib whose formula cannot be determined.
#[test]
fn bundle_openconnect_formulae_mode() {
    for (af, want) in [
        ("gnutls", "gmp\ngnutls\nnettle\nopenconnect\n"),
        ("p11-kit", "gmp\nnettle\nopenconnect\np11-kit\n"),
    ] {
        let fx = Fx::new(&Opts {
            a_formula: af,
            ..Opts::default()
        });
        let p = fx.p();
        let ps = p.to_str().unwrap();
        // A snapshot name off its grammar is not read in this mode (it would refuse the bundle).
        for snap in [None, Some("../ocui-q9 bad")] {
            let out = run_formulae(&["--prefix", ps], snap);
            exit(&out, 0, af);
            assert_eq!(text(&out.stdout), want, "{af} {snap:?}");
            assert!(
                !fx.out().exists() && !fx.notices().exists(),
                "{af}: wrote output"
            );
        }
    }

    // Each walk refusal: exit 1, nothing on stdout, the refusal named on stderr.
    type Plant = fn(&Fx) -> String;
    let rows: Vec<(&str, Plant)> = vec![
        ("dylib under /tmp (no formula)", |fx| {
            let evil = fx.tmp.path().join("evil/libevil.dylib");
            fs::create_dir_all(evil.parent().unwrap()).unwrap();
            fs::copy(fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib"), &evil).unwrap();
            let ocx = fx
                .cellar("openconnect", "9.21")
                .join("lib/libopenconnect.5.dylib");
            change(fx, &ocx, evil.to_str().unwrap())
        }),
        ("a brew path outside the Cellar", |fx| {
            let other = fx.brew().join("lib/libloose.dylib");
            fs::create_dir_all(other.parent().unwrap()).unwrap();
            fs::copy(fx.cellar("gmp", "6.3.0").join("lib/libc.1.dylib"), &other).unwrap();
            let ocx = fx
                .cellar("openconnect", "9.21")
                .join("lib/libopenconnect.5.dylib");
            change(fx, &ocx, other.to_str().unwrap());
            format!("{} does not resolve into", other.display())
        }),
        ("missing rpath target", |fx| {
            fs::remove_file(fx.cellar("nettle", "4.0").join("lib/libb.1.dylib")).unwrap();
            "missing rpath target for @rpath/libb.1.dylib".to_owned()
        }),
    ];
    for (name, plant) in rows {
        let fx = Fx::new(&Opts::default());
        let want = plant(&fx);
        let out = run_formulae(&["--prefix", fx.p().to_str().unwrap()], None);
        exit(&out, 1, name);
        assert_eq!(text(&out.stdout), "", "{name}");
        assert!(
            text(&out.stderr).contains(&want),
            "{name}: {}",
            text(&out.stderr)
        );
    }

    // No Homebrew openconnect under the prefix: nothing to walk, exit 0, empty stdout.
    let empty = tempfile::tempdir().unwrap();
    let out = run_formulae(&["--prefix", empty.path().to_str().unwrap()], None);
    exit(&out, 0, "no openconnect");
    assert_eq!(text(&out.stdout), "");

    // The mode is exclusive with the bundle's outputs.
    for extra in [
        &["--out", "x"][..],
        &["--notices", "x"][..],
        &["ocui-test-arg"][..],
    ] {
        exit(&run_formulae(extra, None), 2, &format!("{extra:?}"));
    }
}
