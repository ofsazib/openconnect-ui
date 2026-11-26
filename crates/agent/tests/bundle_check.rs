//! `packaging/check-bundle.sh` against fake bundles built in a temp dir, and `sign.sh` /
//! `notarize.sh` without their credentials.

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
use std::process::{Command, Output};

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

/// Builds a complete bundle in `dir`; `edit` changes it before the ad-hoc signature (when `sign`).
fn bundle(dir: &Path, edit: impl FnOnce(&Path), sign: bool) -> PathBuf {
    let app = dir.join("Test.app");
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    for bin in ["agent", "helper"] {
        fs::copy("/usr/bin/true", macos.join(bin)).unwrap();
    }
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
    for (name, edit, sign, message) in cases {
        let dir = tempfile::tempdir().unwrap();
        let out = check(&bundle(dir.path(), edit, sign));
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{name}: {err}");
        assert!(err.contains(message), "{name}: {err}");
    }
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
