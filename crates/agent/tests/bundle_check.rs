//! `packaging/check-bundle.sh` against fake bundles built in a temp dir, and `sign.sh` /
//! `notarize.sh` without their credentials. The bundles' Mach-O files are tiny programs compiled
//! here with `cc` (Xcode command-line tools) for the archs and minimum macOS each case needs; the
//! fixture code is in `support/packaging.rs` (shared with `release_check.rs`, task 028).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

#[path = "support/packaging.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fixtures")]
mod packaging;

use packaging::{ID, Macho, VERSION, bundle, put, repo, set_min_macos, sh, thin_all};

fn check(app: &Path) -> Output {
    check_env(app, &[])
}

/// `check-bundle.sh <app>` with `env` set and `RELEASE_ARCH` removed unless `env` sets it.
fn check_env(app: &Path, env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("bash");
    cmd.arg(repo().join("packaging/check-bundle.sh"))
        .args([app.to_str().unwrap(), ID, VERSION])
        .env_remove("RELEASE_ARCH");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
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
#[allow(clippy::too_many_lines, reason = "one case per checked item")]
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
        // Task 036 T-B1: the command-line tool is required.
        (
            "no ocui",
            Box::new(|app: &Path| fs::remove_file(app.join("Contents/MacOS/ocui")).unwrap()),
            false,
            "Contents/MacOS/ocui is not an executable",
        ),
        (
            "ocui not executable",
            Box::new(|app: &Path| {
                fs::set_permissions(
                    app.join("Contents/MacOS/ocui"),
                    fs::Permissions::from_mode(0o644),
                )
                .unwrap();
            }),
            false,
            "Contents/MacOS/ocui is not an executable",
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

/// Task 029 BC-scripts-bundled: each bundled Helper script missing, a symlink, mode 0644 or
/// changed → its message (a signed bundle, so only that item fails).
#[test]
fn check_bundle_refuses_each_bad_helper_script() {
    let mut cases: Vec<Case> = Vec::new();
    for (name, _) in packaging::HELPER_SCRIPTS {
        let rel = format!("Contents/Resources/helper/{name}");
        let missing: &'static str =
            Box::leak(format!("{rel} is missing or not a regular file").into_boxed_str());
        let mode: &'static str = Box::leak(format!("{rel} is not mode 0755").into_boxed_str());
        let differs: &'static str = Box::leak(format!("{rel} differs from").into_boxed_str());
        let (r1, r2, r3, r4) = (rel.clone(), rel.clone(), rel.clone(), rel.clone());
        cases.push((
            "script missing",
            Box::new(move |app: &Path| fs::remove_file(app.join(&r1)).unwrap()),
            true,
            missing,
        ));
        cases.push((
            "script is a symlink",
            Box::new(move |app: &Path| {
                let f = app.join(&r2);
                fs::remove_file(&f).unwrap();
                std::os::unix::fs::symlink("/bin/sh", &f).unwrap();
            }),
            true,
            missing,
        ));
        cases.push((
            "script mode 0644",
            Box::new(move |app: &Path| {
                fs::set_permissions(app.join(&r3), fs::Permissions::from_mode(0o644)).unwrap();
            }),
            true,
            mode,
        ));
        cases.push((
            "script changed",
            Box::new(move |app: &Path| {
                let f = app.join(&r4);
                let mut body = fs::read(&f).unwrap();
                body.extend_from_slice(b"\necho changed\n");
                fs::write(&f, body).unwrap();
            }),
            true,
            differs,
        ));
    }
    refuse_each(cases);
}

/// Task 023 T26 (AC7): each Location key absent, with another text, or of another type is
/// refused and named.
#[test]
fn check_bundle_refuses_wrong_location_keys() {
    let cases: Vec<Case> = vec![
        (
            "NSLocationUsageDescription absent",
            Box::new(plist_edit(&["-remove", "NSLocationUsageDescription"])),
            true,
            "NSLocationUsageDescription is not the Location text",
        ),
        (
            "NSLocationUsageDescription other text",
            Box::new(plist_edit(&[
                "-replace",
                "NSLocationUsageDescription",
                "-string",
                "Needs your location.",
            ])),
            true,
            "NSLocationUsageDescription is not the Location text",
        ),
        (
            "NSLocationUsageDescription a bool",
            Box::new(plist_edit(&[
                "-replace",
                "NSLocationUsageDescription",
                "-bool",
                "true",
            ])),
            true,
            "NSLocationUsageDescription is not the Location text",
        ),
        (
            "NSLocationWhenInUseUsageDescription absent",
            Box::new(plist_edit(&[
                "-remove",
                "NSLocationWhenInUseUsageDescription",
            ])),
            true,
            "NSLocationWhenInUseUsageDescription is not the Location text",
        ),
        (
            "NSLocationWhenInUseUsageDescription other text",
            Box::new(plist_edit(&[
                "-replace",
                "NSLocationWhenInUseUsageDescription",
                "-string",
                "Needs your location.",
            ])),
            true,
            "NSLocationWhenInUseUsageDescription is not the Location text",
        ),
        (
            "NSLocationWhenInUseUsageDescription a bool",
            Box::new(plist_edit(&[
                "-replace",
                "NSLocationWhenInUseUsageDescription",
                "-bool",
                "true",
            ])),
            true,
            "NSLocationWhenInUseUsageDescription is not the Location text",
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

/// Task 017 AC2, task 034 AC 8: `LSMinimumSystemVersion` is the string `13.0` for a bundled
/// openconnect built for 13.0.
#[test]
fn check_bundle_refuses_a_wrong_minimum_system_version() {
    let cases: Vec<Case> = vec![
        (
            "LSMinimumSystemVersion absent",
            Box::new(plist_edit(&["-remove", "LSMinimumSystemVersion"])),
            true,
            "LSMinimumSystemVersion is not the string 13.0 (the highest of 13.0 and the bundled openconnect's minos)",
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
            "LSMinimumSystemVersion is not the string 13.0 (the highest of 13.0 and the bundled openconnect's minos)",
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
            "LSMinimumSystemVersion is not the string 13.0 (the highest of 13.0 and the bundled openconnect's minos)",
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

/// Task 023 T27 (D10): the agent's entitlements grant Location under the hardened runtime.
#[test]
fn agent_entitlements_location() {
    let out = Command::new("plutil")
        .args([
            "-extract",
            // plutil's key path splits on `.`; each dot of the key is escaped.
            r"com\.apple\.security\.personal-information\.location",
            "raw",
            "-o",
            "-",
        ])
        .arg(repo().join("packaging/agent.entitlements"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), "true");
}

/// Task 023 T26 (AC7): `bundle.sh` writes both Location keys with the text `check-bundle.sh`
/// checks (read from the scripts' own variable, not by a text search of the plist).
#[test]
fn bundle_script_location_text_matches_check() {
    let text = packaging::LOCATION_TEXT;
    for script in ["packaging/bundle.sh", "packaging/check-bundle.sh"] {
        let out = Command::new("bash")
            .arg("-c")
            .arg(format!(
                "eval \"$(grep -m1 '^[[:space:]]*LOCATION_TEXT=' {script})\"; printf %s \"$LOCATION_TEXT\""
            ))
            .current_dir(repo())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), text, "{script}");
    }
}

/// T81 (task 031, §9b 017, G8): the universal / minos 13.0 rule skips exactly the subtree
/// `Contents/Helpers/openconnect/`: an arm64-only minos 14 Mach-O there passes; the same file in
/// another directory, or in a sibling whose name only starts the same, fails.
#[test]
fn check_bundle_exempts_openconnect_subtree_only() {
    let dir = tempfile::tempdir().unwrap();
    let ok = check(&bundle(
        dir.path(),
        |app| {
            let f = app.join("Contents/Helpers/openconnect/lib/x.dylib");
            fs::copy(packaging::macho(Macho::Arm64Only), &f).unwrap();
            put(
                "Contents/Helpers/openconnect/bin/openconnect",
                Macho::Mixed13And14,
            )(app);
            // Task 034: the plist follows the bundled minos.
            set_min_macos("14.0")(app);
        },
        true,
    ));
    assert_eq!(
        ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    for rel in ["Contents/Helpers/tool", "Contents/Helpers/openconnectX/x"] {
        let dir = tempfile::tempdir().unwrap();
        let out = check(&bundle(dir.path(), put(rel, Macho::Arm64Only), true));
        assert_eq!(out.status.code(), Some(1), "{rel}");
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(err.contains(&format!("{rel}: archs are")), "{rel}: {err}");
    }
}

/// Task 034 AC 8 (both sides of the equality): `LSMinimumSystemVersion` must be exactly the
/// highest of 13.0 and every minos under `Contents/Helpers/openconnect/`.
#[test]
fn min_macos_follows_the_bundled_openconnect() {
    type Edit = fn(&Path);
    let rows: Vec<(&str, Edit, Option<&str>)> = vec![
        ("13.0 tree, plist 13.0", |_| {}, None),
        (
            "a 12.0 file in a 13.0 tree, plist 13.0 (never below 13.0)",
            |app| {
                put(
                    "Contents/Helpers/openconnect/lib/old.dylib",
                    Macho::Universal12,
                )(app);
                // codesign accepts only signed files under Contents/Helpers.
                let f = app.join("Contents/Helpers/openconnect/lib/old.dylib");
                sh(
                    "codesign",
                    &[
                        "--force",
                        "--sign",
                        "-",
                        "--timestamp=none",
                        f.to_str().unwrap(),
                    ],
                );
            },
            None,
        ),
        (
            "14.0 openconnect, plist 14.0",
            |app| {
                put(
                    "Contents/Helpers/openconnect/bin/openconnect",
                    Macho::Universal14,
                )(app);
                set_min_macos("14.0")(app);
            },
            None,
        ),
        (
            "one 14.0 slice (mixed), plist 14.0",
            |app| {
                put(
                    "Contents/Helpers/openconnect/bin/openconnect",
                    Macho::Mixed13And14,
                )(app);
                set_min_macos("14.0")(app);
            },
            None,
        ),
        (
            "14.0 openconnect, plist 13.0 (too low)",
            |app| {
                put(
                    "Contents/Helpers/openconnect/bin/openconnect",
                    Macho::Universal14,
                )(app);
            },
            Some("LSMinimumSystemVersion is not the string 14.0"),
        ),
        (
            "14.0 openconnect, plist 15.0 (too high)",
            |app| {
                put(
                    "Contents/Helpers/openconnect/bin/openconnect",
                    Macho::Universal14,
                )(app);
                set_min_macos("15.0")(app);
            },
            Some("LSMinimumSystemVersion is not the string 14.0"),
        ),
        (
            "13.0 tree, plist 14.0 (too high)",
            |app| set_min_macos("14.0")(app),
            Some("LSMinimumSystemVersion is not the string 13.0"),
        ),
    ];
    for (name, edit, want) in rows {
        let dir = tempfile::tempdir().unwrap();
        let out = check(&bundle(dir.path(), edit, true));
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        match want {
            None => assert_eq!(out.status.code(), Some(0), "{name}: {err}"),
            Some(m) => {
                assert_eq!(out.status.code(), Some(1), "{name}: {err}");
                assert!(err.contains(m), "{name}: {err}");
            }
        }
    }
}

/// Task 034 AC 1, G4: with `RELEASE_ARCH` set every Mach-O, the bundled openconnect included,
/// has exactly that arch; unset keeps the universal rule; a value outside the list exits 2.
#[test]
fn release_arch_rules() {
    type Edit = Box<dyn FnOnce(&Path)>;
    /// Name, `RELEASE_ARCH` (None: unset), the edit, the exit, a stderr fragment.
    type Row = (
        &'static str,
        Option<&'static str>,
        Edit,
        Option<i32>,
        &'static str,
    );
    let rows: Vec<Row> = vec![
        (
            "arm64 app, RELEASE_ARCH=arm64",
            Some("arm64"),
            Box::new(thin_all("arm64")),
            Some(0),
            "",
        ),
        (
            "x86_64 app, RELEASE_ARCH=x86_64",
            Some("x86_64"),
            Box::new(thin_all("x86_64")),
            Some(0),
            "",
        ),
        (
            "universal agent in an arm64 app",
            Some("arm64"),
            Box::new(|app: &Path| {
                thin_all("arm64")(app);
                put("Contents/MacOS/agent", Macho::Universal13)(app);
            }),
            Some(1),
            "Contents/MacOS/agent: archs are 'x86_64 arm64', not arm64",
        ),
        (
            "x86_64 openconnect in an arm64 app",
            Some("arm64"),
            Box::new(|app: &Path| {
                thin_all("arm64")(app);
                put(
                    "Contents/Helpers/openconnect/bin/openconnect",
                    Macho::X86Only,
                )(app);
            }),
            Some(1),
            "Contents/Helpers/openconnect/bin/openconnect: archs are 'x86_64', not arm64",
        ),
        (
            "arm64 app, RELEASE_ARCH=x86_64",
            Some("x86_64"),
            Box::new(thin_all("arm64")),
            Some(1),
            "Contents/MacOS/helper: archs are 'arm64', not x86_64",
        ),
        (
            "arm64 app, RELEASE_ARCH unset (universal rule)",
            None,
            Box::new(thin_all("arm64")),
            Some(1),
            "Contents/MacOS/agent: archs are 'arm64', not x86_64 arm64",
        ),
        (
            "universal app, RELEASE_ARCH empty (universal rule)",
            Some(""),
            Box::new(|_: &Path| {}),
            Some(0),
            "",
        ),
    ];
    for (name, arch, edit, code, message) in rows {
        let dir = tempfile::tempdir().unwrap();
        let app = bundle(dir.path(), edit, true);
        let env: Vec<(&str, &str)> = arch.map_or_else(Vec::new, |a| vec![("RELEASE_ARCH", a)]);
        let out = check_env(&app, &env);
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), code, "{name}: {err}");
        assert!(err.contains(message), "{name}: {err}");
    }
    // Values outside the closed list; `ocui-test-arch` is a construct defined here.
    let dir = tempfile::tempdir().unwrap();
    let app = bundle(dir.path(), thin_all("arm64"), true);
    for bad in [
        "aarch64",
        "ARM64",
        "x86-64",
        "arm64 ",
        "universal",
        "ocui-test-arch",
    ] {
        let out = check_env(&app, &[("RELEASE_ARCH", bad)]);
        assert_eq!(out.status.code(), Some(2), "{bad}");
        assert_eq!(
            String::from_utf8_lossy(&out.stderr),
            format!("release_archs: RELEASE_ARCH={bad} is not arm64 or x86_64\n"),
        );
        assert!(out.stdout.is_empty(), "{bad}");
    }
}
