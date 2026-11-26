//! `packaging/check-bundle.sh` against fake bundles built in a temp dir, and `sign.sh` /
//! `notarize.sh` without their credentials. The bundles' Mach-O files are tiny programs compiled
//! here with `cc` (Xcode command-line tools) for the archs and minimum macOS each case needs.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

const ID: &str = "dev.ofsazib.openconnect-ui";
const VERSION: &str = "0.1.0";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sh(cmd: &str, args: &[&str]) {
    let out = Command::new(cmd).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{cmd} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A Mach-O kind the fixtures compile (closed list).
#[derive(Clone, Copy)]
enum Macho {
    /// `x86_64` + `arm64`, minos 13.0: what `make bundle` makes.
    Universal13,
    /// `x86_64` + `arm64`, minos 14.0.
    Universal14,
    /// `x86_64` + `arm64`, minos 12.0.
    Universal12,
    /// `arm64` only, minos 13.0.
    Arm64Only,
    /// `x86_64` only, minos 13.0.
    X86Only,
    /// `x86_64` minos 13.0 + `arm64` minos 14.0.
    Mixed13And14,
    /// `x86_64` built for 10.13 (`LC_VERSION_MIN_MACOSX`, no `LC_BUILD_VERSION`) + `arm64` 13.0.
    X86VersionMin,
    /// `x86_64` + `arm64` + `arm64e`, minos 13.0.
    ThreeSlices,
}

fn fixture_dir() -> &'static Path {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().unwrap()).path()
}

/// Compiles `int main` for `archs` with `-mmacosx-version-min=<min>` into the fixture dir.
fn compile(name: &str, archs: &[&str], min: &str) -> PathBuf {
    let dir = fixture_dir();
    let out = dir.join(name);
    if out.exists() {
        return out;
    }
    let src = dir.join("main.c");
    if !src.exists() {
        fs::write(&src, "int main(void) { return 0; }\n").unwrap();
    }
    let mut cmd = Command::new("cc");
    for arch in archs {
        cmd.args(["-arch", arch]);
    }
    let tmp = dir.join(format!("{name}.tmp"));
    let res = cmd
        .arg(format!("-mmacosx-version-min={min}"))
        .arg(&src)
        .arg("-o")
        .arg(&tmp)
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        res.status.success(),
        "cc {archs:?} {min}: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    fs::rename(&tmp, &out).unwrap();
    out
}

fn macho(kind: Macho) -> PathBuf {
    match kind {
        Macho::Universal13 => compile("u13", &["x86_64", "arm64"], "13.0"),
        Macho::Universal14 => compile("u14", &["x86_64", "arm64"], "14.0"),
        Macho::Universal12 => compile("u12", &["x86_64", "arm64"], "12.0"),
        Macho::Arm64Only => compile("arm64", &["arm64"], "13.0"),
        Macho::X86Only => compile("x86", &["x86_64"], "13.0"),
        Macho::ThreeSlices => compile("three", &["x86_64", "arm64", "arm64e"], "13.0"),
        Macho::Mixed13And14 => lipo(
            "mixed",
            &[("x86", "x86_64", "13.0"), ("arm14", "arm64", "14.0")],
        ),
        Macho::X86VersionMin => lipo(
            "vmin",
            &[("x86-1013", "x86_64", "10.13"), ("arm13", "arm64", "13.0")],
        ),
    }
}

/// Joins thin builds (`name`, arch, minos) into one fat file.
fn lipo(name: &str, slices: &[(&str, &str, &str)]) -> PathBuf {
    let out = fixture_dir().join(name);
    if out.exists() {
        return out;
    }
    let thin: Vec<PathBuf> = slices
        .iter()
        .map(|(n, arch, min)| compile(n, &[arch], min))
        .collect();
    let tmp = fixture_dir().join(format!("{name}.tmp"));
    let mut args = vec!["-create", "-output", tmp.to_str().unwrap()];
    args.extend(thin.iter().map(|p| p.to_str().unwrap()));
    sh("lipo", &args);
    fs::rename(&tmp, &out).unwrap();
    out
}

/// An edit that puts a `kind` Mach-O at `rel` (inside the bundle), executable.
fn put(rel: &'static str, kind: Macho) -> impl FnOnce(&Path) {
    move |app: &Path| {
        let dest = app.join(rel);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(macho(kind), &dest).unwrap();
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// Builds a complete bundle in `dir`; `edit` changes it before the ad-hoc signature (when `sign`).
fn bundle(dir: &Path, edit: impl FnOnce(&Path), sign: bool) -> PathBuf {
    let app = dir.join("Test.app");
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    for bin in ["agent", "helper"] {
        fs::copy(macho(Macho::Universal13), macos.join(bin)).unwrap();
    }
    // A file in the bundle that is not a Mach-O: lipo can't read it, so it is skipped.
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(app.join("Contents/Resources/notes.txt"), "not code\n").unwrap();
    let plist = app.join("Contents/Info.plist");
    let p = plist.to_str().unwrap();
    sh("plutil", &["-create", "xml1", p]);
    for (key, kind, value) in [
        ("CFBundleIdentifier", "-string", ID),
        ("CFBundleExecutable", "-string", "agent"),
        ("CFBundlePackageType", "-string", "APPL"),
        ("CFBundleShortVersionString", "-string", VERSION),
        ("CFBundleVersion", "-string", "1"),
        ("LSUIElement", "-bool", "true"),
        ("LSMinimumSystemVersion", "-string", "13.0"),
    ] {
        sh("plutil", &["-insert", key, kind, value, p]);
    }
    edit(&app);
    if sign {
        sh(
            "codesign",
            &[
                "--force",
                "--sign",
                "-",
                "--timestamp=none",
                macos.join("helper").to_str().unwrap(),
            ],
        );
        sh(
            "codesign",
            &[
                "--force",
                "--sign",
                "-",
                "--timestamp=none",
                app.to_str().unwrap(),
            ],
        );
    }
    app
}

fn check(app: &Path) -> Output {
    Command::new("bash")
        .arg(repo().join("packaging/check-bundle.sh"))
        .args([app.to_str().unwrap(), ID, VERSION])
        .output()
        .unwrap()
}

fn plist_edit(args: &'static [&'static str]) -> impl FnOnce(&Path) {
    move |app: &Path| {
        let plist = app.join("Contents/Info.plist");
        let mut full: Vec<&str> = args.to_vec();
        full.push(plist.to_str().unwrap());
        sh("plutil", &full);
    }
}

#[test]
fn check_bundle_accepts_a_complete_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let out = check(&bundle(dir.path(), |_| {}, true));
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "check-bundle: ok\n");
}

/// Name, the edit that breaks the bundle, whether to sign after it, the expected message.
type Case = (&'static str, Box<dyn FnOnce(&Path)>, bool, &'static str);

#[test]
fn check_bundle_refuses_each_missing_item() {
    let cases: Vec<Case> = vec![
        (
            "no CFBundleIdentifier",
            Box::new(plist_edit(&["-remove", "CFBundleIdentifier"])),
            true,
            "CFBundleIdentifier is not",
        ),
        (
            "wrong id",
            Box::new(plist_edit(&[
                "-replace",
                "CFBundleIdentifier",
                "-string",
                "dev.example.other",
            ])),
            true,
            "CFBundleIdentifier is not",
        ),
        (
            "no short version",
            Box::new(plist_edit(&["-remove", "CFBundleShortVersionString"])),
            true,
            "CFBundleShortVersionString is not",
        ),
        (
            "no build number",
            Box::new(plist_edit(&["-remove", "CFBundleVersion"])),
            true,
            "CFBundleVersion is missing",
        ),
        (
            "LSUIElement false",
            Box::new(plist_edit(&["-replace", "LSUIElement", "-bool", "false"])),
            true,
            "LSUIElement is not the boolean true",
        ),
        (
            "LSUIElement a string",
            Box::new(plist_edit(&["-replace", "LSUIElement", "-string", "true"])),
            true,
            "LSUIElement is not the boolean true",
        ),
        (
            "LSUIElement absent",
            Box::new(plist_edit(&["-remove", "LSUIElement"])),
            true,
            "LSUIElement is not the boolean true",
        ),
        (
            "no executable",
            Box::new(|app: &Path| fs::remove_file(app.join("Contents/MacOS/agent")).unwrap()),
            false,
            "CFBundleExecutable is not an executable",
        ),
        (
            "no helper",
            Box::new(|app: &Path| fs::remove_file(app.join("Contents/MacOS/helper")).unwrap()),
            false,
            "Contents/MacOS/helper is not an executable",
        ),
        (
            "helper not executable",
            Box::new(|app: &Path| {
                fs::set_permissions(
                    app.join("Contents/MacOS/helper"),
                    fs::Permissions::from_mode(0o644),
                )
                .unwrap();
            }),
            false,
            "Contents/MacOS/helper is not an executable",
        ),
        (
            "unsigned",
            Box::new(|_: &Path| {}),
            false,
            "codesign --verify failed",
        ),
        (
            "no Info.plist",
            Box::new(|app: &Path| fs::remove_file(app.join("Contents/Info.plist")).unwrap()),
            false,
            "Info.plist is missing",
        ),
    ];
    refuse_each(cases);
}

/// Each case's bundle fails `check-bundle.sh` with exit 1 and its message.
fn refuse_each(cases: Vec<Case>) {
    for (name, edit, sign, message) in cases {
        let dir = tempfile::tempdir().unwrap();
        let out = check(&bundle(dir.path(), edit, sign));
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{name}: {err}");
        assert!(err.contains(message), "{name}: {err}");
    }
}

/// Task 017 AC2: `LSMinimumSystemVersion` is the string `13.0`.
#[test]
fn check_bundle_refuses_a_wrong_minimum_system_version() {
    let cases: Vec<Case> = vec![
        (
            "LSMinimumSystemVersion absent",
            Box::new(plist_edit(&["-remove", "LSMinimumSystemVersion"])),
            true,
            "LSMinimumSystemVersion is not 13.0",
        ),
        (
            "LSMinimumSystemVersion 14.0",
            Box::new(plist_edit(&[
                "-replace",
                "LSMinimumSystemVersion",
                "-string",
                "14.0",
            ])),
            true,
            "LSMinimumSystemVersion is not 13.0",
        ),
        (
            "LSMinimumSystemVersion an integer",
            Box::new(plist_edit(&[
                "-replace",
                "LSMinimumSystemVersion",
                "-integer",
                "13",
            ])),
            true,
            "LSMinimumSystemVersion is not 13.0",
        ),
    ];
    refuse_each(cases);
}

/// Task 017 AC1: the arch set and each slice's `minos`, for the agent, the Helper and any other
/// Mach-O in the bundle.
#[test]
fn check_bundle_refuses_wrong_archs_and_minos() {
    let cases: Vec<Case> = vec![
        (
            "helper arm64 only",
            Box::new(put("Contents/MacOS/helper", Macho::Arm64Only)),
            true,
            "Contents/MacOS/helper: archs are 'arm64', not x86_64 arm64",
        ),
        (
            "agent x86_64 only",
            Box::new(put("Contents/MacOS/agent", Macho::X86Only)),
            true,
            "Contents/MacOS/agent: archs are 'x86_64', not x86_64 arm64",
        ),
        (
            "agent with a third slice (arm64e)",
            Box::new(put("Contents/MacOS/agent", Macho::ThreeSlices)),
            true,
            "Contents/MacOS/agent: archs are 'x86_64 arm64 arm64e', not x86_64 arm64",
        ),
        (
            "helper is the system's true (x86_64 arm64e)",
            Box::new(|app: &Path| {
                fs::copy("/usr/bin/true", app.join("Contents/MacOS/helper")).unwrap();
            }),
            true,
            "Contents/MacOS/helper: archs are 'x86_64 arm64e', not x86_64 arm64",
        ),
        (
            "agent minos 14.0",
            Box::new(put("Contents/MacOS/agent", Macho::Universal14)),
            true,
            "Contents/MacOS/agent (x86_64): minos is '14.0', not 13.0",
        ),
        (
            "helper minos 12.0",
            Box::new(put("Contents/MacOS/helper", Macho::Universal12)),
            true,
            "Contents/MacOS/helper (arm64): minos is '12.0', not 13.0",
        ),
        (
            "agent arm64 slice minos 14.0",
            Box::new(put("Contents/MacOS/agent", Macho::Mixed13And14)),
            true,
            "Contents/MacOS/agent (arm64): minos is '14.0', not 13.0",
        ),
        (
            "agent x86_64 slice without LC_BUILD_VERSION",
            Box::new(put("Contents/MacOS/agent", Macho::X86VersionMin)),
            true,
            "Contents/MacOS/agent (x86_64): no LC_BUILD_VERSION",
        ),
        (
            "agent is not a Mach-O",
            Box::new(|app: &Path| {
                let agent = app.join("Contents/MacOS/agent");
                fs::write(&agent, "#!/bin/sh\nexit 0\n").unwrap();
                fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
            }),
            true,
            "Contents/MacOS/agent is not a Mach-O",
        ),
        (
            "another Mach-O in Resources with minos 14.0",
            Box::new(|app: &Path| {
                put("Contents/Resources/extra", Macho::Universal14)(app);
                let extra = app.join("Contents/Resources/extra");
                sh(
                    "codesign",
                    &[
                        "--force",
                        "--sign",
                        "-",
                        "--timestamp=none",
                        extra.to_str().unwrap(),
                    ],
                );
            }),
            true,
            "Contents/Resources/extra (x86_64): minos is '14.0', not 13.0",
        ),
    ];
    refuse_each(cases);
}

/// `sign.sh` and `notarize.sh` without credentials print what they need and call nothing: stub
/// `codesign`, `xcrun` and `ditto` on PATH would leave a marker file if called.
#[test]
fn sign_and_notarize_name_what_they_need() {
    let stubs = tempfile::tempdir().unwrap();
    let marker = stubs.path().join("called");
    for tool in ["codesign", "xcrun", "ditto"] {
        let path = stubs.path().join(tool);
        fs::write(
            &path,
            format!("#!/bin/sh\necho {tool} >> '{}'\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:/usr/bin:/bin", stubs.path().display());
    for (script, needs) in [
        ("packaging/sign.sh", "SIGN_IDENTITY"),
        ("packaging/notarize.sh", "NOTARY_PROFILE"),
    ] {
        let out = Command::new("/bin/bash")
            .arg(repo().join(script))
            .env("PATH", &path)
            .env_remove("SIGN_IDENTITY")
            .env_remove("NOTARY_PROFILE")
            .output()
            .unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{script}: {err}");
        assert!(err.contains(needs), "{script}: {err}");
    }
    assert!(!marker.exists(), "a signing tool was called");
}
