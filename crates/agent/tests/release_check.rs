//! Task 028: the release scripts against fake bundles built in a temp dir — `packaging/sign.sh`
//! (the code-file walk), `dmg.sh`, `notarize.sh`, `check-release.sh`, `release.sh`,
//! `app-meta.sh` and the `make release` / `release-adhoc` / `dmg` targets. Ad-hoc runs use the
//! real `codesign` and `hdiutil`; release runs (no Developer ID on this Mac, Known limit 1) use the
//! stub `codesign` / `xcrun` / `spctl` of `support/packaging.rs`.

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

#[path = "support/packaging.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fixtures")]
mod packaging;

use packaging::{
    ID, Macho, RELEASE_CODE_FILES, Stubs, VERSION, add_release_extras, bundle, display, hdiutil,
    macho, mount, parallel, put, repo, set_min_macos, sh, spaced_dir, verifies,
};

/// make's own state variables: a child make started with them inherits the parent's flags.
const MAKE_ENV_VARS: [&str; 3] = ["MAKEFLAGS", "MFLAGS", "MAKELEVEL"];
const UUID: &str = "2efe2717-52ef-43a5-96dc-0797e4ca1041";
/// Bytes no detector knows: an executable file that is neither a Mach-O nor a `#!` script.
const UNKNOWN_KIND: &[u8] = b"\x00OCUI-TEST-KIND\n";

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn adhoc_dmg_name() -> String {
    format!("OpenConnect-UI-{VERSION}-adhoc.dmg")
}

fn release_dmg_name() -> String {
    format!("OpenConnect-UI-{VERSION}.dmg")
}

/// An unsigned fixture app with the release extras.
fn fixture(dir: &Path) -> PathBuf {
    bundle(dir, add_release_extras, false)
}

/// An unsigned fixture app with only the agent and the Helper (and a data file): the chain tests
/// check call order and stops, which need no more nested code, and each nested file costs a
/// dozen stubbed `codesign` runs.
fn minimal_fixture(dir: &Path) -> PathBuf {
    bundle(dir, |_| {}, false)
}

/// Runs `script args` under /bin/bash with the real tools (no stubs).
fn script(script: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("/bin/bash");
    cmd.arg(repo().join(script)).args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn ok(out: &Output, what: &str) {
    assert_eq!(
        out.status.code(),
        Some(0),
        "{what}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
}

/// `sign.sh --adhoc <app>` with the real codesign.
fn sign_adhoc(app: &Path) {
    ok(
        &script(
            "packaging/sign.sh",
            &["--adhoc", app.to_str().unwrap()],
            &[],
        ),
        "sign.sh --adhoc",
    );
}

/// An ad-hoc signed fixture: `before` edits the unsigned app, `sign.sh --adhoc` signs it.
fn signed_fixture(dir: &Path, before: impl FnOnce(&Path)) -> PathBuf {
    let app = fixture(dir);
    before(&app);
    sign_adhoc(&app);
    app
}

/// A command for `script` under /bin/bash: through `stubs` when given, else with the real tools.
fn script_cmd(script: &str, stubs: Option<&Stubs>) -> Command {
    if let Some(s) = stubs {
        s.script(script)
    } else {
        let mut c = Command::new("/bin/bash");
        c.arg(repo().join(script));
        c
    }
}

/// `dmg.sh <app>` (real tools unless `stubs`); returns the DMG path it printed.
fn make_dmg(app: &Path, stubs: Option<&Stubs>, env: &[(&str, &str)]) -> PathBuf {
    let mut cmd = script_cmd("packaging/dmg.sh", stubs);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.arg(app).output().unwrap();
    ok(&out, "dmg.sh");
    let stdout = text(&out.stdout);
    let line = stdout.lines().last().unwrap();
    PathBuf::from(line.strip_prefix("dmg: ").unwrap())
}

fn codesign_adhoc(path: &Path, runtime: bool) {
    let mut args = vec!["--force", "--sign", "-", "--timestamp=none"];
    if runtime {
        args.extend(["--options", "runtime"]);
    }
    args.push(path.to_str().unwrap());
    sh("/usr/bin/codesign", &args);
}

fn check_release(args: &[&str], stubs: Option<&Stubs>, env: &[(&str, &str)]) -> Output {
    let mut cmd = script_cmd("packaging/check-release.sh", stubs);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.args(args).output().unwrap()
}

fn refused(out: &Output, name: &str, message: &str) {
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{name}: {err}");
    assert!(err.contains(message), "{name}: want {message:?} in: {err}");
}

/// The entries of a dir, sorted.
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn dmgs_in(dir: &Path) -> Vec<String> {
    entries(dir)
        .into_iter()
        .filter(|n| Path::new(n).extension().is_some_and(|e| e == "dmg"))
        .collect()
}

// --- app-meta.sh -------------------------------------------------------------------------------

/// RC-A1 (D9): one source for the bundle id and version.
#[test]
fn app_meta_prints_the_bundle_id_and_version() {
    let out = script("packaging/app-meta.sh", &[], &[]);
    ok(&out, "app-meta.sh");
    assert_eq!(text(&out.stdout), format!("{ID} {VERSION}\n"));
}

// --- sign.sh -----------------------------------------------------------------------------------

/// RC-S1 (AC2, §13.2): a Mach-O or script the signing pass left unsigned is named, exit 1, and
/// the app itself is never signed. The stub `codesign` skips the planted file (`OCUI_SKIP`).
#[test]
fn sign_refuses_a_left_unsigned_file_naming_it() {
    let cases = vec![
        ("tool", "Contents/Helpers/tool"),
        ("wrap.sh", "Contents/Helpers/wrap.sh"),
        ("helper", "Contents/MacOS/helper"),
        ("my tool", "Contents/Helpers/my tool"),
    ];
    parallel(cases, |(skip, rel)| {
        for planted in [true, false] {
            let dir = spaced_dir();
            let app = fixture(dir.path());
            put("Contents/Helpers/my tool", Macho::Universal13)(&app);
            let stubs = Stubs::new();
            stubs.codesign();
            let mut cmd = stubs.script("packaging/sign.sh");
            cmd.args(["--adhoc", app.to_str().unwrap()]);
            if planted {
                cmd.env("OCUI_SKIP", skip);
            }
            let out = cmd.output().unwrap();
            if planted {
                refused(
                    &out,
                    skip,
                    &format!("sign: {rel} is not signed (left unsigned)"),
                );
                let app_signed = stubs
                    .calls()
                    .iter()
                    .any(|l| l.contains("--sign") && l.ends_with("Test.app"));
                assert!(!app_signed, "{skip}: the app was signed");
            } else {
                ok(&out, skip);
            }
        }
    });
}

/// RC-S2 (AC2 positive): the walk signs every nested Mach-O and script with the runtime, the
/// Helper before the app; a data file is sealed by the app only.
#[test]
fn sign_signs_every_nested_code_file_with_the_runtime() {
    let dir = spaced_dir();
    let app = fixture(dir.path());
    let stubs = Stubs::new();
    stubs.codesign();
    let out = stubs
        .script("packaging/sign.sh")
        .args(["--adhoc", app.to_str().unwrap()])
        .output()
        .unwrap();
    ok(&out, "sign.sh --adhoc");
    for rel in RELEASE_CODE_FILES {
        let file = app.join(rel);
        assert!(verifies(&file, false), "{rel} does not verify");
        let (code, info) = display(&file);
        assert_eq!(code, Some(0), "{rel}: {info}");
        assert!(info.contains("(adhoc,runtime)"), "{rel}: {info}");
    }
    let (code, _) = display(&app.join("Contents/Resources/notes.txt"));
    assert_eq!(code, Some(1), "notes.txt is signed alone");
    assert!(verifies(&app, true));
    let calls = stubs.calls();
    let signs = |end: &str| {
        calls
            .iter()
            .position(|l| l.contains("--sign") && l.ends_with(end))
            .unwrap_or_else(|| panic!("no sign call for {end}: {calls:?}"))
    };
    assert!(signs("Contents/MacOS/helper") < signs("Test.app"));
    let helper_line = &calls[signs("Contents/MacOS/helper")];
    assert!(
        helper_line.contains("packaging/helper.entitlements"),
        "{helper_line}"
    );
    assert!(
        calls[signs("Test.app")].contains("packaging/agent.entitlements"),
        "{calls:?}"
    );
}

/// RC-S3 (G1 default branch): every entry kind outside the closed list is refused, named, before
/// anything is signed.
#[test]
fn sign_refuses_unknown_kinds_before_signing_anything() {
    type Plant = fn(&Path);
    let cases: Vec<(&str, Plant, &str)> = vec![
        (
            "executable of test bytes",
            |app| {
                let f = app.join("Contents/Resources/odd");
                fs::write(&f, UNKNOWN_KIND).unwrap();
                fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
            },
            "sign: Contents/Resources/odd: executable of unknown kind (not a Mach-O or a #! script)",
        ),
        (
            "unknown dotted dir",
            |app| fs::create_dir_all(app.join("Contents/Resources/Plug.weird")).unwrap(),
            "sign: Contents/Resources/Plug.weird: nested bundle or unknown directory kind",
        ),
        (
            "nested framework",
            |app| fs::create_dir_all(app.join("Contents/PlugIns/X.framework")).unwrap(),
            "sign: Contents/PlugIns/X.framework: nested bundle or unknown directory kind",
        ),
        (
            "fifo",
            |app| {
                sh(
                    "mkfifo",
                    &[app.join("Contents/Resources/pipe").to_str().unwrap()],
                );
            },
            "sign: Contents/Resources/pipe: not a regular file, directory or symlink",
        ),
        (
            "entry outside Contents",
            |app| fs::write(app.join("stray"), "x").unwrap(),
            "sign: stray: outside Contents",
        ),
    ];
    parallel(cases, |(name, plant, message)| {
        let dir = spaced_dir();
        let app = fixture(dir.path());
        plant(&app);
        let stubs = Stubs::new();
        stubs.codesign();
        let out = stubs
            .script("packaging/sign.sh")
            .args(["--adhoc", app.to_str().unwrap()])
            .output()
            .unwrap();
        refused(&out, name, message);
        assert!(
            !stubs.calls().iter().any(|l| l.contains("--sign")),
            "{name}: something was signed: {:?}",
            stubs.calls()
        );
    });

    // Green side: a `.lproj` dir and a `0644` text file pass.
    let dir = spaced_dir();
    let app = fixture(dir.path());
    fs::create_dir_all(app.join("Contents/Resources/en.lproj")).unwrap();
    fs::write(
        app.join("Contents/Resources/en.lproj/Localizable.strings"),
        "x",
    )
    .unwrap();
    ok(
        &script(
            "packaging/sign.sh",
            &["--adhoc", app.to_str().unwrap()],
            &[],
        ),
        "lproj",
    );
}

/// RC-S4 (G1 link): symlinks are left to the app's seal; one leaving the bundle fails the final
/// strict verify.
#[test]
fn sign_leaves_symlinks_to_the_seal() {
    let dir = spaced_dir();
    let app = fixture(dir.path());
    std::os::unix::fs::symlink("notes.txt", app.join("Contents/Resources/link")).unwrap();
    ok(
        &script(
            "packaging/sign.sh",
            &["--adhoc", app.to_str().unwrap()],
            &[],
        ),
        "inside link",
    );

    let dir = spaced_dir();
    let app = fixture(dir.path());
    std::os::unix::fs::symlink("/etc/hosts", app.join("Contents/Resources/out")).unwrap();
    let out = script(
        "packaging/sign.sh",
        &["--adhoc", app.to_str().unwrap()],
        &[],
    );
    refused(
        &out,
        "outside link",
        "invalid destination for symbolic link",
    );
}

/// RC-S5 (G2b): release mode refuses the ad-hoc identity; an unknown option is a usage error.
#[test]
fn sign_refuses_the_adhoc_identity_in_release_mode() {
    let dir = spaced_dir();
    let app = fixture(dir.path());
    let stubs = Stubs::new();
    stubs.record_only("codesign");
    let out = stubs
        .script("packaging/sign.sh")
        .arg(&app)
        .env("SIGN_IDENTITY", "-")
        .output()
        .unwrap();
    refused(&out, "identity -", "make release-adhoc");
    assert!(stubs.calls().is_empty(), "{:?}", stubs.calls());

    let out = stubs
        .script("packaging/sign.sh")
        .args(["--bogus", app.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    let out = stubs
        .script("packaging/sign.sh")
        .args(["--adhoc", "a.app", "b.app"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(stubs.calls().is_empty(), "{:?}", stubs.calls());
}

// --- dmg.sh ------------------------------------------------------------------------------------

/// RC-D1 (§8): a previous file with the DMG's name is replaced; no staging dir is left.
#[test]
fn dmg_replaces_a_previous_image() {
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |_| {});
    let previous = dir.path().join(adhoc_dmg_name());
    fs::write(&previous, "junk, not an image\n").unwrap();
    let dmg = make_dmg(&app, None, &[]);
    assert_eq!(dmg, previous);
    sh("/usr/bin/hdiutil", &["imageinfo", dmg.to_str().unwrap()]);
    assert!(!dir.path().join("dmg-staging").exists());
}

/// RC-D2 (G6): the `-adhoc` label follows the app's signature; an unsigned app is refused.
#[test]
fn dmg_label_follows_the_signature() {
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |_| {});
    let dmg = make_dmg(&app, None, &[]);
    assert_eq!(dmg.file_name().unwrap().to_str().unwrap(), adhoc_dmg_name());

    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |_| {});
    let stubs = Stubs::new();
    stubs.codesign();
    let dmg = make_dmg(&app, Some(&stubs), &[("OCUI_STUB_RELEASE", "1")]);
    assert_eq!(
        dmg.file_name().unwrap().to_str().unwrap(),
        release_dmg_name()
    );

    let dir = spaced_dir();
    let app = fixture(dir.path());
    let out = script("packaging/dmg.sh", &[app.to_str().unwrap()], &[]);
    refused(&out, "unsigned", "is not signed");
    assert_eq!(dmgs_in(dir.path()), Vec::<String>::new());
}

/// RC-D3 (G5): a version that is not plain never becomes part of a path.
#[test]
fn dmg_refuses_a_version_that_is_not_plain() {
    let cases = vec!["1.0/../x", ".hidden", "", "1.2.3-rc.1"];
    parallel(cases, |version| {
        let dir = spaced_dir();
        let app = signed_fixture(dir.path(), |app| {
            let plist = app.join("Contents/Info.plist");
            sh(
                "plutil",
                &[
                    "-replace",
                    "CFBundleShortVersionString",
                    "-string",
                    version,
                    plist.to_str().unwrap(),
                ],
            );
        });
        let out = script("packaging/dmg.sh", &[app.to_str().unwrap()], &[]);
        if version == "1.2.3-rc.1" {
            ok(&out, version);
            assert_eq!(dmgs_in(dir.path()), ["OpenConnect-UI-1.2.3-rc.1-adhoc.dmg"]);
        } else {
            refused(&out, version, "is not a plain version");
            assert!(dmgs_in(dir.path()).is_empty(), "{version}");
            assert!(!dir.path().join("OpenConnect-UI-1.0").exists());
        }
    });
}

// --- notarize.sh -------------------------------------------------------------------------------

fn notarize(stubs: &Stubs, path: &Path, env: &[(&str, &str)]) -> Output {
    let mut cmd = stubs.script("packaging/notarize.sh");
    cmd.arg(path).env("NOTARY_PROFILE", "ocui-test");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

/// RC-N2 (§8 rejected, G3, G3b): only an `Accepted` answer with exit 0 is stapled; anything else
/// stops with the command that shows why; every submit carries the fixed deadline.
#[test]
fn notarize_stops_unless_accepted() {
    let accepted = format!(r#"{{"id":"{UUID}","status":"Accepted"}}"#);
    let invalid = format!(r#"{{"id":"{UUID}","status":"Invalid"}}"#);
    let rejected = format!(r#"{{"id":"{UUID}","status":"Rejected"}}"#);
    let unknown = format!(r#"{{"id":"{UUID}","status":"OCUI-Test-Unknown"}}"#);
    let progress = format!(r#"{{"id":"{UUID}","status":"In Progress"}}"#);
    let log = format!("xcrun notarytool log {UUID} --keychain-profile ocui-test");
    // (name, json, exit, staple exit, want exit, want message)
    let cases: Vec<(&str, String, &str, &str, i32, String)> = vec![
        ("accepted", accepted.clone(), "0", "0", 0, String::new()),
        ("invalid", invalid, "0", "0", 1, log.clone()),
        ("rejected", rejected, "0", "0", 1, log.clone()),
        ("unknown status", unknown, "0", "0", 1, log.clone()),
        ("timeout", progress, "1", "0", 1, log.clone()),
        ("accepted but exit 1", accepted.clone(), "1", "0", 1, log),
        (
            "not json",
            "not json".into(),
            "0",
            "0",
            1,
            "xcrun notarytool history --keychain-profile ocui-test".into(),
        ),
        (
            "no output",
            String::new(),
            "1",
            "0",
            1,
            "xcrun notarytool history --keychain-profile ocui-test".into(),
        ),
        (
            "crafted id",
            r#"{"id":"x; rm -rf ~","status":"Invalid"}"#.into(),
            "0",
            "0",
            1,
            "xcrun notarytool history --keychain-profile ocui-test".into(),
        ),
        (
            "staple fails",
            accepted,
            "0",
            "1",
            1,
            "stapling x.dmg failed".into(),
        ),
    ];
    for (name, json, exit, staple, want, message) in cases {
        let dir = spaced_dir();
        let dmg = dir.path().join("x.dmg");
        fs::write(&dmg, "image").unwrap();
        let stubs = Stubs::new();
        stubs.xcrun();
        let out = notarize(
            &stubs,
            &dmg,
            &[
                ("OCUI_NOTARY_JSON", &json),
                ("OCUI_NOTARY_EXIT", exit),
                ("OCUI_STAPLE_EXIT", staple),
            ],
        );
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(want), "{name}: {err}");
        assert!(err.contains(&message), "{name}: {err}");
        assert!(!err.contains("rm -rf"), "{name}: {err}");
        let calls = stubs.calls();
        let submit = calls
            .iter()
            .find(|l| l.starts_with("xcrun notarytool submit"))
            .unwrap();
        assert!(
            submit.contains("--wait --timeout 2h --output-format json"),
            "{submit}"
        );
        assert!(submit.contains("--keychain-profile ocui-test"), "{submit}");
        let stapled = calls.iter().any(|l| l.starts_with("xcrun stapler staple"));
        let want_staple = name == "accepted" || name == "staple fails";
        assert_eq!(stapled, want_staple, "{name}: {calls:?}");
        if name == "accepted" {
            assert!(
                calls.contains(&format!("xcrun stapler staple {}", dmg.display())),
                "{calls:?}"
            );
        }
    }
}

/// RC-N3 (G4): an `.app` dir is zipped (zip removed after), a `.dmg` file submitted as is,
/// anything else refused before `xcrun`.
#[test]
fn notarize_takes_an_app_or_a_dmg() {
    let dir = spaced_dir();
    let app = dir.path().join("Foo.app");
    fs::create_dir_all(app.join("Contents")).unwrap();
    fs::write(app.join("Contents/Info.plist"), "x").unwrap();
    let stubs = Stubs::new();
    stubs.xcrun().passthrough("ditto");
    ok(&notarize(&stubs, &app, &[]), "app");
    let calls = stubs.calls();
    let zip = dir.path().join("Foo.zip");
    assert!(
        calls[0].starts_with("ditto -c -k --keepParent"),
        "{calls:?}"
    );
    assert!(
        calls[1].starts_with(&format!("xcrun notarytool submit {}", zip.display())),
        "{calls:?}"
    );
    assert!(!zip.exists(), "the zip is left behind");

    let dmg = dir.path().join("x.dmg");
    fs::write(&dmg, "image").unwrap();
    let stubs = Stubs::new();
    stubs.xcrun().passthrough("ditto");
    ok(&notarize(&stubs, &dmg, &[]), "dmg");
    assert!(!stubs.calls().iter().any(|l| l.starts_with("ditto")));

    let notes = dir.path().join("notes.txt");
    fs::write(&notes, "x").unwrap();
    let dmg_dir = dir.path().join("y.dmg");
    fs::create_dir_all(&dmg_dir).unwrap();
    for bad in [notes, dmg_dir, dir.path().join("missing.app")] {
        let stubs = Stubs::new();
        stubs.xcrun().passthrough("ditto");
        let out = notarize(&stubs, &bad, &[]);
        refused(
            &out,
            &bad.display().to_string(),
            "is not an .app directory or a .dmg file",
        );
        assert!(stubs.calls().is_empty(), "{:?}", stubs.calls());
    }
}

// --- check-release.sh --------------------------------------------------------------------------

/// Builds a DMG of `app` by hand, named for an ad-hoc release, with `stage` editing the staging
/// dir (holding `OpenConnect UI.app` and the `Applications` link), then signs it ad-hoc.
fn custom_dmg(app: &Path, dir: &Path, stage: fn(&Path)) -> PathBuf {
    let staging = dir.join("custom-staging");
    fs::create_dir_all(&staging).unwrap();
    sh(
        "ditto",
        &[
            app.to_str().unwrap(),
            staging.join("OpenConnect UI.app").to_str().unwrap(),
        ],
    );
    std::os::unix::fs::symlink("/Applications", staging.join("Applications")).unwrap();
    stage(&staging);
    let dmg = dir.join(adhoc_dmg_name());
    hdiutil(&[
        "create",
        "-quiet",
        "-volname",
        "OpenConnect UI",
        "-srcfolder",
        staging.to_str().unwrap(),
        "-fs",
        "HFS+",
        "-format",
        "UDZO",
        "-ov",
        "-o",
        dmg.to_str().unwrap(),
    ]);
    codesign_adhoc(&dmg, false);
    dmg
}

/// How an RC-C1 case changes the DMG.
#[derive(Clone, Copy)]
enum DmgEdit {
    None,
    Stage(fn(&Path)),
    Unsigned,
    RenamePlain,
    NotAnImage,
}

/// RC-C0 (AC4 green side): a good ad-hoc release passes.
#[test]
fn check_release_accepts_a_good_adhoc_release() {
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |_| {});
    let dmg = make_dmg(&app, None, &[]);
    codesign_adhoc(&dmg, false);
    let out = check_release(
        &["adhoc", dmg.to_str().unwrap(), ID, VERSION, "1"],
        None,
        &[],
    );
    ok(&out, "check-release");
    assert_eq!(text(&out.stdout), "check-release: ok\n");
}

/// RC-C1 (AC4, §13.4): each planted defect fails with its message.
#[test]
#[allow(clippy::too_many_lines, reason = "one table row per planted defect")]
fn check_release_fails_on_each_planted_adhoc_defect() {
    type Edit = fn(&Path);
    let none: Edit = |_| {};
    let cases: Vec<(&str, Edit, Edit, DmgEdit, &str)> = vec![
        (
            "unsigned Mach-O in Resources (sealed as a resource)",
            none,
            |app| {
                let extra = app.join("Contents/Resources/extra");
                fs::copy(macho(Macho::Universal13), &extra).unwrap();
                sh(
                    "/usr/bin/codesign",
                    &["--remove-signature", extra.to_str().unwrap()],
                );
                codesign_adhoc(app, true);
                assert!(verifies(app, true), "--deep should pass here");
            },
            DmgEdit::None,
            "Contents/Resources/extra: not signed",
        ),
        (
            "Mach-O added after signing (on the DMG only: dmg.sh refuses such an app)",
            none,
            none,
            DmgEdit::Stage(|s| {
                fs::copy(
                    macho(Macho::Universal13),
                    s.join("OpenConnect UI.app/Contents/MacOS/late"),
                )
                .unwrap();
            }),
            "Contents/MacOS/late: not signed",
        ),
        (
            "helper without the runtime",
            none,
            |app| {
                codesign_adhoc(&app.join("Contents/MacOS/helper"), false);
                codesign_adhoc(app, true);
            },
            DmgEdit::None,
            "Contents/MacOS/helper: no hardened runtime flag",
        ),
        (
            "app without the runtime",
            none,
            |app| codesign_adhoc(app, false),
            DmgEdit::None,
            "Contents/MacOS/agent: no hardened runtime flag",
        ),
        (
            "agent minos 14.0",
            |app| put("Contents/MacOS/agent", Macho::Universal14)(app),
            none,
            DmgEdit::None,
            "Contents/MacOS/agent (x86_64): minos is '14.0', not 13.0",
        ),
        (
            "build number 2",
            |app| {
                let plist = app.join("Contents/Info.plist");
                sh(
                    "plutil",
                    &[
                        "-replace",
                        "CFBundleVersion",
                        "-string",
                        "2",
                        plist.to_str().unwrap(),
                    ],
                );
            },
            none,
            DmgEdit::None,
            "CFBundleVersion is '2', not 1",
        ),
        (
            "short version 9.9.9",
            |app| {
                let plist = app.join("Contents/Info.plist");
                sh(
                    "plutil",
                    &[
                        "-replace",
                        "CFBundleShortVersionString",
                        "-string",
                        "9.9.9",
                        plist.to_str().unwrap(),
                    ],
                );
            },
            none,
            DmgEdit::None,
            "CFBundleShortVersionString is not",
        ),
        (
            "executable of unknown kind",
            none,
            |app| {
                let f = app.join("Contents/Resources/odd");
                fs::write(&f, UNKNOWN_KIND).unwrap();
                fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
                codesign_adhoc(app, true);
            },
            DmgEdit::None,
            "Contents/Resources/odd: executable of unknown kind",
        ),
        (
            "extra entry on the DMG",
            none,
            none,
            DmgEdit::Stage(|s| fs::write(s.join("README.txt"), "x").unwrap()),
            "DMG holds an extra entry: README.txt",
        ),
        (
            "Applications points elsewhere",
            none,
            none,
            DmgEdit::Stage(|s| {
                fs::remove_file(s.join("Applications")).unwrap();
                std::os::unix::fs::symlink("/tmp", s.join("Applications")).unwrap();
            }),
            "Applications is not a link to /Applications",
        ),
        (
            "no Applications link",
            none,
            none,
            DmgEdit::Stage(|s| fs::remove_file(s.join("Applications")).unwrap()),
            "Applications is missing",
        ),
        (
            "unsigned DMG",
            none,
            none,
            DmgEdit::Unsigned,
            "DMG: codesign --verify failed",
        ),
        (
            "DMG named without -adhoc",
            none,
            none,
            DmgEdit::RenamePlain,
            "DMG name is not OpenConnect-UI-",
        ),
        (
            "not a disk image",
            none,
            none,
            DmgEdit::NotAnImage,
            "DMG does not mount",
        ),
    ];
    parallel(cases, |(name, before, after, dmg_edit, message)| {
        let dir = spaced_dir();
        let app = signed_fixture(dir.path(), before);
        after(&app);
        let dmg = match dmg_edit {
            DmgEdit::None => {
                let d = make_dmg(&app, None, &[]);
                codesign_adhoc(&d, false);
                d
            }
            DmgEdit::Stage(edit) => custom_dmg(&app, dir.path(), edit),
            DmgEdit::Unsigned => make_dmg(&app, None, &[]),
            DmgEdit::RenamePlain => {
                let d = make_dmg(&app, None, &[]);
                codesign_adhoc(&d, false);
                let plain = dir.path().join(release_dmg_name());
                fs::rename(&d, &plain).unwrap();
                plain
            }
            DmgEdit::NotAnImage => {
                let d = dir.path().join(adhoc_dmg_name());
                fs::write(&d, "not an image\n").unwrap();
                d
            }
        };
        let out = check_release(
            &["adhoc", dmg.to_str().unwrap(), ID, VERSION, "1"],
            None,
            &[],
        );
        refused(&out, name, message);
    });
}

/// The release-mode fixture: signed by `sign.sh` with `SIGN_IDENTITY=Test` through the stub,
/// packed by `dmg.sh` (plain name), the DMG signed through the stub.
fn release_fixture(dir: &Path, stubs: &Stubs) -> PathBuf {
    let app = fixture(dir);
    let out = stubs
        .script("packaging/sign.sh")
        .arg(&app)
        .env("SIGN_IDENTITY", "Test")
        .output()
        .unwrap();
    ok(&out, "sign.sh (stub release)");
    let dmg = make_dmg(&app, Some(stubs), &[("OCUI_STUB_RELEASE", "1")]);
    // What the stub makes of `--sign Test --timestamp`: an ad-hoc signature.
    codesign_adhoc(&dmg, false);
    dmg
}

/// RC-C2 (AC4 release mode, F3): every release-only branch of check-release has a red row.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one table row per release-only branch"
)]
fn check_release_release_mode() {
    type Run<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>, Vec<&'a str>);
    let dir = spaced_dir();
    let stubs = Stubs::new();
    stubs.codesign().xcrun().spctl().passthrough("hdiutil");
    let dmg = release_fixture(dir.path(), &stubs);
    let app = "OpenConnect UI.app";
    let dmg_name = release_dmg_name();
    let adhoc_name = adhoc_dmg_name();
    let name_message = format!("DMG name is not {dmg_name}");
    // Every release-only failure message; each run below must print exactly its own subset.
    let all: Vec<&str> = vec![
        "app: no stapled ticket",
        "DMG: no stapled ticket",
        "spctl rejected the app",
        "spctl rejected the DMG",
        "Contents/MacOS/helper: ad-hoc signature in a release",
        "Contents/Helpers/tool: not signed with a Developer ID and a timestamp",
        "Contents/Helpers/wrap.sh: not signed with a Developer ID and a timestamp",
        "DMG: not signed with a Developer ID",
        &name_message,
    ];
    // (name, DMG file name, stub env, expected messages). Each run plants defects on distinct
    // targets (the app, the DMG, three different nested files), so every release-only branch has
    // a red row; the green run shows none of the messages appears unplanted.
    let runs: Vec<Run> = vec![
        ("green", &dmg_name, vec![], vec![]),
        (
            "app unstapled, DMG rejected by spctl, DMG by Apple Development, three nested signers",
            &dmg_name,
            vec![
                ("OCUI_UNSTAPLED", app),
                ("OCUI_SPCTL_REJECT", &dmg_name),
                ("OCUI_STUB_AUTHORITY", "Apple Development: T (X)"),
                ("OCUI_STUB_ADHOC", "helper"),
                ("OCUI_STUB_NO_TIMESTAMP", "tool"),
                ("OCUI_STUB_NO_AUTHORITY", "wrap.sh"),
            ],
            vec![
                "app: no stapled ticket",
                "spctl rejected the DMG",
                "DMG: not signed with a Developer ID",
                "Contents/MacOS/helper: ad-hoc signature in a release",
                "Contents/Helpers/tool: not signed with a Developer ID and a timestamp",
                "Contents/Helpers/wrap.sh: not signed with a Developer ID and a timestamp",
            ],
        ),
        (
            "DMG unstapled, ad-hoc and named -adhoc, app rejected by spctl",
            &adhoc_name,
            vec![
                ("OCUI_UNSTAPLED", &adhoc_name),
                ("OCUI_SPCTL_REJECT", app),
                ("OCUI_STUB_ADHOC", &adhoc_name),
            ],
            vec![
                "DMG: no stapled ticket",
                "spctl rejected the app",
                "DMG: not signed with a Developer ID",
                &name_message,
            ],
        ),
    ];
    // Each run checks its own copy of the DMG (no two mounts of one image) with its own stubs.
    parallel(runs, |(name, file, env, want)| {
        let row = tempfile::tempdir().unwrap();
        let copy = row.path().join(file);
        fs::copy(&dmg, &copy).unwrap();
        let stubs = Stubs::new();
        stubs.codesign().xcrun().spctl().passthrough("hdiutil");
        let mut vars: Vec<(&str, &str)> = vec![("OCUI_STUB_RELEASE", "1")];
        vars.extend(env.iter().copied());
        let out = check_release(
            &["release", copy.to_str().unwrap(), ID, VERSION, "1"],
            Some(&stubs),
            &vars,
        );
        let err = text(&out.stderr);
        let want_exit = i32::from(!want.is_empty());
        assert_eq!(out.status.code(), Some(want_exit), "{name}: {err}");
        for message in &all {
            assert_eq!(
                err.contains(message),
                want.contains(message),
                "{name}: {message:?} in: {err}"
            );
        }
        if !want.is_empty() {
            return;
        }
        assert_eq!(text(&out.stdout), "check-release: ok\n");
        let calls = stubs.calls();
        for want in [
            format!(
                "spctl --assess --type open --context context:primary-signature {}",
                copy.display()
            ),
            format!("xcrun stapler validate {}", copy.display()),
        ] {
            assert!(calls.contains(&want), "{want}: {calls:?}");
        }
        for prefix in ["spctl --assess --type execute ", "xcrun stapler validate "] {
            assert!(
                calls
                    .iter()
                    .any(|l| l.starts_with(prefix) && l.ends_with(app)),
                "{prefix}<app>: {calls:?}"
            );
        }
    });
}

/// RC-C3: usage errors exit 2.
#[test]
fn check_release_usage() {
    for args in [
        vec!["adhoc", "x.dmg", ID, VERSION],
        vec!["beta", "x.dmg", ID, VERSION, "1"],
        vec!["adhoc", "x.dmg", ID, VERSION, ""],
        vec!["adhoc", "--app", "x.app", ID, VERSION],
        vec!["adhoc", "--bogus", "x.app", ID, VERSION, "1"],
    ] {
        let out = check_release(&args, None, &[]);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert!(text(&out.stderr).contains("usage:"), "{args:?}");
    }
}

/// RC-C4 (F1): the app form checks the signed app with no mount and no network.
#[test]
fn check_release_app_form_checks_the_app_without_a_dmg() {
    type Edit = fn(&Path);
    let cases: Vec<(&str, Edit, Edit, &str)> = vec![
        ("good", |_| {}, |_| {}, ""),
        (
            "agent minos 14.0",
            |app| put("Contents/MacOS/agent", Macho::Universal14)(app),
            |_| {},
            "minos is '14.0', not 13.0",
        ),
        (
            "build number 2",
            |app| {
                let plist = app.join("Contents/Info.plist");
                sh(
                    "plutil",
                    &[
                        "-replace",
                        "CFBundleVersion",
                        "-string",
                        "2",
                        plist.to_str().unwrap(),
                    ],
                );
            },
            |_| {},
            "CFBundleVersion is '2', not 1",
        ),
        (
            "helper without the runtime",
            |_| {},
            |app| {
                codesign_adhoc(&app.join("Contents/MacOS/helper"), false);
                codesign_adhoc(app, true);
            },
            "Contents/MacOS/helper: no hardened runtime flag",
        ),
        (
            "unsigned Mach-O in Resources",
            |_| {},
            |app| {
                let extra = app.join("Contents/Resources/extra");
                fs::copy(macho(Macho::Universal13), &extra).unwrap();
                sh(
                    "/usr/bin/codesign",
                    &["--remove-signature", extra.to_str().unwrap()],
                );
                codesign_adhoc(app, true);
            },
            "Contents/Resources/extra: not signed",
        ),
    ];
    parallel(cases, |(name, before, after, message)| {
        let dir = spaced_dir();
        let app = signed_fixture(dir.path(), before);
        after(&app);
        let stubs = Stubs::new();
        stubs
            .record_only("hdiutil")
            .record_only("spctl")
            .record_only("xcrun");
        let out = check_release(
            &["adhoc", "--app", app.to_str().unwrap(), ID, VERSION, "1"],
            Some(&stubs),
            &[],
        );
        if message.is_empty() {
            ok(&out, name);
            assert_eq!(text(&out.stdout), "check-release: ok\n");
        } else {
            refused(&out, name, message);
        }
        assert!(stubs.calls().is_empty(), "{name}: {:?}", stubs.calls());
    });
}

// --- release.sh and make -----------------------------------------------------------------------

/// RC-R1 (AC1, §13.1): the ad-hoc chain makes a labelled DMG holding the app and the
/// Applications link; every code file is signed with the runtime.
#[test]
fn release_adhoc_makes_a_labelled_dmg_with_the_app_and_applications_link() {
    let dir = spaced_dir();
    let app = fixture(dir.path());
    let out = script(
        "packaging/release.sh",
        &["adhoc", app.to_str().unwrap()],
        &[],
    );
    ok(&out, "release.sh adhoc");
    let dmg = dir.path().join(adhoc_dmg_name());
    assert!(
        text(&out.stdout).ends_with(&format!("release: {}\n", dmg.display())),
        "{}",
        text(&out.stdout)
    );
    assert!(text(&out.stdout).contains("check-release: ok"));
    assert!(verifies(&dmg, false), "the DMG is not signed");
    let mounted = mount(&dmg);
    let mnt = mounted.dir.path();
    assert_eq!(entries(mnt), ["Applications", "OpenConnect UI.app"]);
    assert_eq!(
        fs::read_link(mnt.join("Applications")).unwrap(),
        Path::new("/Applications")
    );
    let shipped = mnt.join("OpenConnect UI.app");
    assert!(verifies(&shipped, true));
    for rel in RELEASE_CODE_FILES {
        let file = shipped.join(rel);
        assert!(verifies(&file, false), "{rel}");
        let (_, info) = display(&file);
        assert!(info.contains("Signature=adhoc"), "{rel}: {info}");
        assert!(info.contains("(adhoc,runtime)"), "{rel}: {info}");
    }
    let (code, _) = display(&shipped.join("Contents/Resources/notes.txt"));
    assert_eq!(code, Some(1));
}

/// The stubs of a release chain run: codesign (release rewrite), xcrun, spctl; hdiutil and ditto
/// recorded and run.
fn chain_stubs() -> Stubs {
    let stubs = Stubs::new();
    stubs
        .codesign()
        .xcrun()
        .spctl()
        .passthrough("hdiutil")
        .passthrough("ditto");
    stubs
}

fn release_chain(stubs: &Stubs, mode: &str, app: &Path, env: &[(&str, &str)]) -> Output {
    let mut cmd = stubs.script("packaging/release.sh");
    cmd.args([mode, app.to_str().unwrap()])
        .env("SIGN_IDENTITY", "Test")
        .env("NOTARY_PROFILE", "ocui-test")
        .env("OCUI_STUB_RELEASE", "1")
        .env("OCUI_SECRET_PROBE", "s3cr3t-probe-value")
        .env_remove("BUILD_NUMBER");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

type Plant = fn(&Path);
/// (name, mode, plant, env, message, forbidden call prefix)
type StopCase = (
    &'static str,
    &'static str,
    Plant,
    Vec<(&'static str, &'static str)>,
    &'static str,
    &'static str,
);

/// RC-M3 (outbound order): the release chain's call order; no env value reaches an argv.
/// RC-M3 is split into four tests (this one and the three `release_chain_stops_*` below) so each
/// stays well inside nextest's 120 s budget.
#[test]
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the matches are on recorded argv lines, not file names"
)]
fn release_chain_runs_in_order() {
    let dir = spaced_dir();
    let app = minimal_fixture(dir.path());
    let stubs = chain_stubs();
    let out = release_chain(&stubs, "release", &app, &[]);
    ok(&out, "release chain");
    let calls = stubs.calls();
    let at = |pred: &dyn Fn(&str) -> bool, what: &str| {
        calls
            .iter()
            .position(|l| pred(l))
            .unwrap_or_else(|| panic!("no {what}: {calls:?}"))
    };
    let order = [
        at(
            &|l| l.contains("--sign") && l.ends_with("Contents/MacOS/helper"),
            "helper sign",
        ),
        at(
            &|l| l.contains("--sign") && l.ends_with("Test.app"),
            "app sign",
        ),
        at(
            &|l| l.starts_with("xcrun notarytool submit") && l.contains("Test.zip"),
            "app submit",
        ),
        at(
            &|l| l.starts_with("xcrun stapler staple") && l.ends_with("Test.app"),
            "app staple",
        ),
        at(&|l| l.starts_with("hdiutil create"), "hdiutil create"),
        at(
            &|l| l.contains("--sign Test --timestamp") && l.ends_with(".dmg"),
            "DMG sign",
        ),
        at(
            &|l| l.starts_with("xcrun notarytool submit") && l.contains(&release_dmg_name()),
            "DMG submit",
        ),
        at(
            &|l| l.starts_with("xcrun stapler staple") && l.ends_with(".dmg"),
            "DMG staple",
        ),
    ];
    assert!(
        order.windows(2).all(|w| w[0] < w[1]),
        "{order:?}: {calls:?}"
    );
    let staple_dmg = order[order.len() - 1];
    assert!(at(&|l| l.starts_with("xcrun stapler validate"), "validate") > staple_dmg);
    assert!(at(&|l| l.starts_with("spctl --assess"), "spctl") > staple_dmg);
    assert!(
        !calls.iter().any(|l| l.contains("s3cr3t-probe-value")),
        "an env value reached an argv"
    );
}

const NO_PLANT: Plant = |_| {};

/// RC-M3 (§8 rejected): a rejected notarization stops the chain at its step.
#[test]
fn release_chain_stops_at_a_rejected_notarization() {
    let none = NO_PLANT;
    stop_cases(vec![
        (
            "app rejected",
            "release",
            none,
            vec![("OCUI_REJECT_SUFFIX", ".zip")],
            "release: step notarize-app failed",
            "hdiutil create",
        ),
        (
            "DMG rejected",
            "release",
            none,
            vec![("OCUI_REJECT_SUFFIX", ".dmg")],
            "release: step notarize-dmg failed",
            "xcrun stapler staple /",
        ),
    ]);
}

/// RC-M3: a failing sign stops the chain before any `xcrun` call.
#[test]
fn release_chain_stops_when_signing_fails() {
    let none = NO_PLANT;
    stop_cases(vec![(
        "sign fails",
        "release",
        none,
        vec![("OCUI_STUB_FAIL_SIGN", "Test.app")],
        "release: step sign failed",
        "xcrun",
    )]);
}

/// RC-M3 (F1 precheck, outbound order): the local checks stop the chain before any upload (and,
/// ad-hoc, before the DMG).
#[test]
fn release_chain_stops_at_the_precheck_before_any_upload() {
    let none = NO_PLANT;
    stop_cases(vec![
        (
            "precheck: minos",
            "release",
            |app| put("Contents/MacOS/agent", Macho::Universal14)(app),
            vec![],
            "minos is '14.0', not 13.0",
            "xcrun",
        ),
        (
            "precheck: build number",
            "release",
            none,
            vec![("BUILD_NUMBER", "2")],
            "CFBundleVersion is '1', not 2",
            "xcrun",
        ),
        (
            "precheck: helper without the runtime",
            "release",
            none,
            vec![("OCUI_STUB_NORUNTIME", "helper")],
            "Contents/MacOS/helper: no hardened runtime flag",
            "xcrun",
        ),
        (
            "precheck: ad-hoc chain, minos",
            "adhoc",
            |app| put("Contents/MacOS/agent", Macho::Universal14)(app),
            vec![],
            "minos is '14.0', not 13.0",
            "hdiutil create",
        ),
    ]);
}

/// Runs each stop case's chain on its own fixture (in parallel) and asserts its message, and that
/// no recorded call starts with its forbidden prefix.
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the matches are on recorded argv lines, not file names"
)]
fn stop_cases(cases: Vec<StopCase>) {
    parallel(cases, |(name, mode, plant, env, message, forbidden)| {
        let dir = spaced_dir();
        let app = minimal_fixture(dir.path());
        plant(&app);
        let stubs = chain_stubs();
        let out = release_chain(&stubs, mode, &app, &env);
        refused(&out, name, message);
        let err = text(&out.stderr);
        if name.starts_with("precheck") {
            assert!(
                err.contains("release: step precheck failed"),
                "{name}: {err}"
            );
            assert!(dmgs_in(dir.path()).is_empty(), "{name}");
        }
        if name == "app rejected" {
            assert!(
                err.contains(&format!(
                    "xcrun notarytool log {UUID} --keychain-profile ocui-test"
                )),
                "{err}"
            );
            assert_eq!(dmgs_in(dir.path()), Vec::<String>::new());
        }
        let calls = stubs.calls();
        let hit = calls
            .iter()
            .find(|l| l.starts_with(forbidden) && (name != "DMG rejected" || l.ends_with(".dmg")));
        assert!(hit.is_none(), "{name}: {hit:?} in {calls:?}");
    });
}

/// `make` in the repo with `args`, without the parent's make variables.
fn make(args: &[&str], env: &[(&str, &str)], remove: &[&str]) -> Output {
    let mut cmd = Command::new("make");
    cmd.current_dir(repo()).args(args);
    for var in MAKE_ENV_VARS.iter().chain(remove) {
        cmd.env_remove(var);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

/// RC-M1 (AC3, §13.3): `make release` without both credentials stops with `Error 1` (make exits
/// 2), naming what is missing, before any tool runs.
#[test]
fn make_release_without_credentials_calls_no_tool() {
    type Case = (
        &'static str,
        Vec<(&'static str, &'static str)>,
        Vec<&'static str>,
        Vec<&'static str>,
    );
    let cases: Vec<Case> = vec![
        (
            "neither",
            vec![],
            vec!["SIGN_IDENTITY", "NOTARY_PROFILE"],
            vec![],
        ),
        (
            "only SIGN_IDENTITY",
            vec![("SIGN_IDENTITY", "Developer ID Application: T (X)")],
            vec!["NOTARY_PROFILE"],
            vec!["SIGN_IDENTITY"],
        ),
        (
            "only NOTARY_PROFILE",
            vec![("NOTARY_PROFILE", "p")],
            vec!["SIGN_IDENTITY"],
            vec!["NOTARY_PROFILE"],
        ),
        (
            "both empty",
            vec![("SIGN_IDENTITY", ""), ("NOTARY_PROFILE", "")],
            vec!["SIGN_IDENTITY", "NOTARY_PROFILE"],
            vec![],
        ),
        (
            "ad-hoc identity",
            vec![("SIGN_IDENTITY", "-"), ("NOTARY_PROFILE", "p")],
            vec!["make release-adhoc"],
            vec!["NOTARY_PROFILE"],
        ),
    ];
    for (name, set, want, not) in cases {
        let stubs = Stubs::new();
        for tool in [
            "codesign", "xcrun", "hdiutil", "ditto", "spctl", "cargo", "lipo", "node",
        ] {
            stubs.record_only(tool);
        }
        let home = tempfile::tempdir().unwrap();
        let path = format!("{}:/usr/bin:/bin", stubs.dir.path().display());
        let mut env = vec![
            ("PATH", path.as_str()),
            ("HOME", home.path().to_str().unwrap()),
            ("OCUI_CALLS", stubs.calls.to_str().unwrap()),
        ];
        env.extend(set.iter().copied());
        let removed: Vec<&str> = ["SIGN_IDENTITY", "NOTARY_PROFILE"]
            .into_iter()
            .filter(|v| !set.iter().any(|(k, _)| k == v))
            .collect();
        let out = make(&["-s", "release"], &env, &removed);
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{name}: {err}");
        assert!(err.contains("[release] Error 1"), "{name}: {err}");
        for w in want {
            assert!(err.contains(w), "{name}: want {w}: {err}");
        }
        for n in not {
            assert!(!err.contains(n), "{name}: {n} named: {err}");
        }
        assert!(stubs.calls().is_empty(), "{name}: {:?}", stubs.calls());
    }
}

/// RC-M2 (AC3 script layer): `release.sh release` checks the credentials before its first step.
#[test]
fn release_script_checks_credentials_first() {
    let dir = spaced_dir();
    let app = fixture(dir.path());
    let stubs = Stubs::new();
    for tool in [
        "codesign", "xcrun", "hdiutil", "ditto", "spctl", "cargo", "lipo",
    ] {
        stubs.record_only(tool);
    }
    let out = stubs
        .script("packaging/release.sh")
        .args(["release", app.to_str().unwrap()])
        .env_remove("SIGN_IDENTITY")
        .env_remove("NOTARY_PROFILE")
        .output()
        .unwrap();
    refused(&out, "release.sh", "SIGN_IDENTITY");
    assert!(text(&out.stderr).contains("NOTARY_PROFILE"));
    assert!(stubs.calls().is_empty(), "{:?}", stubs.calls());

    let out = stubs
        .script("packaging/release.sh")
        .arg("check-credentials")
        .env_remove("SIGN_IDENTITY")
        .env("NOTARY_PROFILE", "p")
        .output()
        .unwrap();
    refused(&out, "check-credentials", "SIGN_IDENTITY");

    let out = stubs
        .script("packaging/release.sh")
        .arg("publish")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}

/// RC-M4: `make help` lists the new targets; `check` runs none of them.
#[test]
fn make_help_lists_the_release_targets_and_check_runs_none() {
    let help = make(&["help"], &[], &[]);
    assert_eq!(help.status.code(), Some(0));
    let names: Vec<String> = text(&help.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
        .collect();
    for target in ["dmg", "release", "release-adhoc"] {
        assert!(names.iter().any(|n| n == target), "{target}: {names:?}");
    }
    let check = make(&["-n", "check"], &[], &[]);
    let stdout = text(&check.stdout);
    assert!(!stdout.contains("release"), "{stdout}");
    assert!(!stdout.contains("dmg"), "{stdout}");
}

// --- task 030: signing identifiers (item 13) and the Helper's team id (item 14) ---------------

/// The `Identifier=` value of `codesign -d` output.
fn identifier(file: &Path) -> String {
    let (_, info) = display(file);
    info.lines()
        .find_map(|l| l.strip_prefix("Identifier="))
        .unwrap_or_default()
        .to_owned()
}

/// `check-release.sh <mode> --app <app>` (no DMG): runs items 1, 6–9, 13 and 14.
fn check_app_form(mode: &str, app: &Path, stubs: Option<&Stubs>, env: &[(&str, &str)]) -> Output {
    check_release(
        &[mode, "--app", app.to_str().unwrap(), ID, VERSION, "1"],
        stubs,
        env,
    )
}

/// T23–T25 (AC5, §13.5, G4 item 14 and its default branch), release mode through the stubs: a
/// Helper built without a team id, with another team, or printing any other `--version` shape
/// (each defined here) is refused; the matching team passes.
#[test]
fn check_release_refuses_a_release_helper_without_a_matching_team_id() {
    type Row<'a> = (String, Vec<(&'a str, String)>, Option<String>);
    let dir = spaced_dir();
    let stubs = Stubs::new();
    stubs.codesign().xcrun().spctl();
    let app = fixture(dir.path());
    let out = stubs
        .script("packaging/sign.sh")
        .arg(&app)
        .env("SIGN_IDENTITY", "Test")
        .output()
        .unwrap();
    ok(&out, "sign.sh (stub release)");
    let line_msg =
        format!("Helper: --version line is not 'helper {VERSION} (team-id <team id or none>)'");
    let good = format!("helper {VERSION} (team-id TESTTEAM01)\n");
    let rows: Vec<Row> = vec![
        ("green".into(), vec![], None),
        (
            "no team id".into(),
            vec![("OCUI_FIXTURE_TEAM", "none".into())],
            Some("Helper: built without a team id (a dev build) in a release".into()),
        ),
        (
            "another team".into(),
            vec![("OCUI_FIXTURE_TEAM", "TESTTEAM02".into())],
            Some("Helper: team id TESTTEAM02 is not the app's TESTTEAM01".into()),
        ),
        (
            "app of another team".into(),
            vec![("OCUI_STUB_TEAM", "OTHERTEAM1".into())],
            Some("Helper: team id TESTTEAM01 is not the app's OTHERTEAM1".into()),
        ),
        (
            "exits 1".into(),
            vec![("OCUI_FIXTURE_HELPER_EXIT", "1".into())],
            Some(line_msg.clone()),
        ),
    ]
    .into_iter()
    .chain(
        [
            String::new(),
            format!("helper {VERSION}\n"),
            format!("helper {VERSION} (team-id abc)\n"),
            format!("helper {VERSION} (team-id testteam01)\n"),
            format!("helper {VERSION} (team-id TESTTEAM0)\n"),
            format!("helper {VERSION} (team-id TESTTEAM011)\n"),
            format!("helper {VERSION} (team-id TEST\"EAM01)\n"),
            format!("helper {VERSION} (team-id TESTTEAM01) \n"),
            format!(" helper {VERSION} (team-id TESTTEAM01)\n"),
            format!("{good}extra\n"),
            "helper 9.9.9 (team-id TESTTEAM01)\n".to_owned(),
            format!("helper {VERSION} (team-id TESTTEAM01)\r\n"),
            format!("helper {VERSION} (team-id NONE)\n"),
        ]
        .into_iter()
        .map(|line| {
            (
                format!("line {line:?}"),
                vec![("OCUI_FIXTURE_HELPER_OUT", line)],
                Some(line_msg.clone()),
            )
        }),
    )
    .collect();
    for (name, env, want) in rows {
        let mut vars: Vec<(&str, &str)> = vec![("OCUI_STUB_RELEASE", "1")];
        vars.extend(env.iter().map(|(k, v)| (*k, v.as_str())));
        let out = check_app_form("release", &app, Some(&stubs), &vars);
        match want {
            None => {
                ok(&out, &name);
                assert_eq!(text(&out.stdout), "check-release: ok\n", "{name}");
            }
            Some(message) => {
                refused(&out, &name, &format!("check-release: {message}"));
                assert_eq!(
                    text(&out.stderr)
                        .lines()
                        .filter(|l| l.starts_with("check-release: Helper"))
                        .count(),
                    1,
                    "{name}: {}",
                    text(&out.stderr)
                );
            }
        }
    }
}

/// T26 (G4 item 14, adhoc): an ad-hoc release's Helper must be a dev build.
#[test]
fn check_release_adhoc_needs_a_dev_build_helper() {
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |_| {});
    ok(
        &check_app_form("adhoc", &app, None, &[]),
        "adhoc, team-id none",
    );
    refused(
        &check_app_form("adhoc", &app, None, &[("OCUI_FIXTURE_TEAM", "TESTTEAM01")]),
        "adhoc, team id",
        "check-release: Helper: an ad-hoc release's Helper must be a dev build (team-id none)",
    );
}

fn adhoc_with_identifier(path: &Path, identifier: &str) {
    sh(
        "/usr/bin/codesign",
        &[
            "--force",
            "--sign",
            "-",
            "--timestamp=none",
            "--options",
            "runtime",
            "--identifier",
            identifier,
            path.to_str().unwrap(),
        ],
    );
}

/// T27 (G4 item 13): the app must be `<id>`, `ocui` must be `<id>.cli`, and no other code file
/// may carry either allowed identifier.
#[test]
fn check_release_checks_signing_identifiers() {
    type Plant = Box<dyn Fn(&Path)>;
    let cli = format!("{ID}.cli");
    let ocui_wrong = format!("{ID}.ocui");
    let rows: Vec<(&str, Plant, Option<String>)> = vec![
        ("ocui signed by sign.sh", Box::new(|_| {}), None),
        (
            "app with another identifier",
            Box::new(|app: &Path| adhoc_with_identifier(app, "dev.example.other")),
            Some(format!(
                "app: signing identifier is 'dev.example.other', not {ID}"
            )),
        ),
        (
            "ocui with another identifier",
            Box::new({
                let id = ocui_wrong.clone();
                move |app: &Path| {
                    adhoc_with_identifier(&app.join("Contents/MacOS/ocui"), &id);
                    codesign_adhoc(app, true);
                }
            }),
            Some(format!(
                "Contents/MacOS/ocui: signing identifier is '{ocui_wrong}', not {cli}"
            )),
        ),
        (
            "a nested tool carrying the Agent's identifier",
            Box::new(|app: &Path| {
                adhoc_with_identifier(&app.join("Contents/Helpers/tool"), ID);
                codesign_adhoc(app, true);
            }),
            Some(format!(
                "Contents/Helpers/tool: carries an allowed peer identifier ({ID})"
            )),
        ),
        (
            "a nested tool carrying the CLI's identifier",
            Box::new({
                let id = cli.clone();
                move |app: &Path| {
                    adhoc_with_identifier(&app.join("Contents/Helpers/tool"), &id);
                    codesign_adhoc(app, true);
                }
            }),
            Some(format!(
                "Contents/Helpers/tool: carries an allowed peer identifier ({cli})"
            )),
        ),
    ];
    for (name, plant, want) in rows {
        let dir = spaced_dir();
        let app = signed_fixture(dir.path(), put("Contents/MacOS/ocui", Macho::Universal13));
        plant(&app);
        let out = check_app_form("adhoc", &app, None, &[]);
        match want {
            None => ok(&out, name),
            Some(message) => refused(&out, name, &format!("check-release: {message}")),
        }
    }
}

/// T28 (D8): `sign.sh` signs the Helper as `<id>.helper` and `ocui` as `<id>.cli`; other code
/// keeps codesign's default identifier.
#[test]
fn sign_signs_helper_and_cli_with_their_identifiers() {
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), put("Contents/MacOS/ocui", Macho::Universal13));
    assert_eq!(identifier(&app), ID);
    assert_eq!(
        identifier(&app.join("Contents/MacOS/helper")),
        format!("{ID}.helper")
    );
    assert_eq!(
        identifier(&app.join("Contents/MacOS/ocui")),
        format!("{ID}.cli")
    );
    // codesign's default for a linker-signed file: its own `<name>-<hash>` identifier.
    let tool = identifier(&app.join("Contents/Helpers/tool"));
    assert!(tool.starts_with("tool-"), "{tool}");
}

/// The entitlements `file` is signed with, as compact JSON (`{}` for none).
fn entitlements(file: &Path) -> String {
    let out = Command::new("/usr/bin/codesign")
        .args(["-d", "--entitlements", "-", "--xml"])
        .arg(file)
        .output()
        .unwrap();
    if out.stdout.is_empty() {
        return "{}".into();
    }
    let mut child = Command::new("plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), &out.stdout).unwrap();
    text(&child.wait_with_output().unwrap().stdout)
}

const DLV: &str = r#"{"com.apple.security.cs.disable-library-validation":true}"#;

/// T80 (task 031, AC2, D6): `sign.sh --adhoc` signs the bundled openconnect tree with the
/// runtime, `bin/openconnect` alone with `packaging/openconnect.entitlements` (exactly
/// disable-library-validation), the rest of the tree with none; the app verifies deep.
#[test]
fn sign_adhoc_bundled_openconnect() {
    let dir = spaced_dir();
    let app = fixture(dir.path());
    let stubs = Stubs::new();
    stubs.codesign();
    ok(
        &stubs
            .script("packaging/sign.sh")
            .args(["--adhoc", app.to_str().unwrap()])
            .output()
            .unwrap(),
        "sign.sh --adhoc",
    );
    assert!(verifies(&app, true));
    let tree = app.join("Contents/Helpers/openconnect");
    assert_eq!(entitlements(&tree.join("bin/openconnect")), DLV);
    for rel in ["etc/vpnc-script", "etc/vpnc-wrapper"] {
        assert_eq!(entitlements(&tree.join(rel)), "{}", "{rel}");
        let (_, info) = display(&tree.join(rel));
        assert!(info.contains("(adhoc,runtime)"), "{rel}: {info}");
    }
    let calls = stubs.calls();
    let line = calls
        .iter()
        .find(|l| l.contains("--sign") && l.ends_with("bin/openconnect"))
        .unwrap();
    assert!(
        line.contains("packaging/openconnect.entitlements"),
        "{line}"
    );
    assert!(line.contains("--options runtime"), "{line}");
}

/// Re-signs `file` ad-hoc with the runtime and `entitlements` (none when `None`), then the app
/// (so its seal stays valid): a signed app whose bundled file carries other entitlements.
fn resign_with(app: &Path, file: &Path, entitlements: Option<&Path>) {
    let mut args = vec![
        "--force",
        "--options",
        "runtime",
        "--sign",
        "-",
        "--timestamp=none",
    ];
    if let Some(e) = entitlements {
        args.extend(["--entitlements", e.to_str().unwrap()]);
    }
    args.push(file.to_str().unwrap());
    sh("/usr/bin/codesign", &args);
    let agent_ents = repo().join("packaging/agent.entitlements");
    sh(
        "/usr/bin/codesign",
        &[
            "--force",
            "--options",
            "runtime",
            "--entitlements",
            agent_ents.to_str().unwrap(),
            "--sign",
            "-",
            "--timestamp=none",
            app.to_str().unwrap(),
        ],
    );
}

/// Compiles `src` into `Contents/Helpers/openconnect/lib/<name>` (install name
/// `@loader_path/<name>`, so the load graph passes) and adds its THIRD-PARTY.md row.
fn add_lib(app: &Path, name: &str, src: &str) {
    let c = app.parent().unwrap().join(format!("{name}.c"));
    fs::write(&c, src).unwrap();
    let out = app.join("Contents/Helpers/openconnect/lib").join(name);
    sh(
        "cc",
        &[
            "-dynamiclib",
            "-install_name",
            &format!("@loader_path/{name}"),
            c.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
    );
    let p = app.join("Contents/Resources/THIRD-PARTY.md");
    let t = fs::read_to_string(&p).unwrap() + &format!("| lib/{name} | x | 1 | MIT | s |\n");
    fs::write(&p, t).unwrap();
}

/// T82 (task 031, §9b, D12): check-release item 15, one row per shape; the arch warning leaves
/// the exit at 0. Task 034 AC 8: a bundled minos above `LSMinimumSystemVersion` fails.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per shape")]
fn check_release_item_15() {
    type Edit = fn(&Path);
    let fails: Vec<(&str, Edit, Edit, &str)> = vec![
        (
            "bin/openconnect missing",
            |app| {
                fs::remove_file(app.join("Contents/Helpers/openconnect/bin/openconnect")).unwrap();
            },
            |_| {},
            "check-release: 15 bundled openconnect: bin/openconnect is missing",
        ),
        (
            "etc/vpnc-wrapper missing",
            |app| {
                fs::remove_file(app.join("Contents/Helpers/openconnect/etc/vpnc-wrapper")).unwrap();
            },
            |_| {},
            "check-release: 15 bundled openconnect: etc/vpnc-wrapper is missing",
        ),
        (
            "etc/gnutls-config missing (T11, task 031.02)",
            |app| {
                fs::remove_file(app.join("Contents/Helpers/openconnect/etc/gnutls-config"))
                    .unwrap();
            },
            |_| {},
            "check-release: 15 bundled openconnect: etc/gnutls-config is missing",
        ),
        (
            "tree missing",
            |app| fs::remove_dir_all(app.join("Contents/Helpers/openconnect")).unwrap(),
            |_| {},
            "check-release: 15 bundled openconnect: Contents/Helpers/openconnect is missing",
        ),
        (
            "outside load path planted",
            |app| {
                let bin = app.join("Contents/Helpers/openconnect/bin/openconnect");
                sh(
                    "install_name_tool",
                    &[
                        "-change",
                        "/usr/lib/libSystem.B.dylib",
                        "/tmp/ocui-test-outside/libSystem.B.dylib",
                        bin.to_str().unwrap(),
                    ],
                );
            },
            |_| {},
            "loads /tmp/ocui-test-outside/libSystem.B.dylib (outside the bundle)",
        ),
        (
            "THIRD-PARTY.md row removed",
            |app| {
                let p = app.join("Contents/Resources/THIRD-PARTY.md");
                let t = fs::read_to_string(&p).unwrap();
                let mut t: String = t
                    .lines()
                    .filter(|l| !l.starts_with("| etc/vpnc-script "))
                    .collect::<Vec<_>>()
                    .join("\n");
                t.push('\n');
                fs::write(&p, t).unwrap();
            },
            |_| {},
            "check-release: 15 bundled openconnect: THIRD-PARTY.md has no row for etc/vpnc-script",
        ),
        (
            "THIRD-PARTY.md without the offer",
            |app| {
                let p = app.join("Contents/Resources/THIRD-PARTY.md");
                let t = fs::read_to_string(&p)
                    .unwrap()
                    .replace("## Written offer", "## Offer");
                fs::write(&p, t).unwrap();
            },
            |_| {},
            "THIRD-PARTY.md has no written offer",
        ),
        (
            "entitlement missing",
            |_| {},
            |app| {
                resign_with(
                    app,
                    &app.join("Contents/Helpers/openconnect/bin/openconnect"),
                    None,
                );
            },
            "bin/openconnect entitlements are {}",
        ),
        (
            "extra entitlement key",
            |_| {},
            |app| {
                let e = app.parent().unwrap().join("extra.entitlements");
                fs::write(
                    &e,
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>com.apple.security.cs.disable-library-validation</key><true/><key>com.apple.security.cs.allow-jit</key><true/></dict></plist>\n",
                )
                .unwrap();
                resign_with(
                    app,
                    &app.join("Contents/Helpers/openconnect/bin/openconnect"),
                    Some(&e),
                );
            },
            "bin/openconnect entitlements are",
        ),
        (
            // codesign keeps no entitlements on a dylib or a script (probed), so the shape is an
            // executable Mach-O under a dylib's name: a construct defined here.
            "entitlement on another bundled file",
            |app| {
                put(
                    "Contents/Helpers/openconnect/lib/libexe.dylib",
                    Macho::Universal13,
                )(app);
                let p = app.join("Contents/Resources/THIRD-PARTY.md");
                let t =
                    fs::read_to_string(&p).unwrap() + "| lib/libexe.dylib | x | 1 | MIT | s |\n";
                fs::write(&p, t).unwrap();
            },
            |app| {
                resign_with(
                    app,
                    &app.join("Contents/Helpers/openconnect/lib/libexe.dylib"),
                    Some(&repo().join("packaging/openconnect.entitlements")),
                );
            },
            "lib/libexe.dylib has entitlements",
        ),
        (
            "unlisted exec import (a test-defined dylib importing _execve)",
            |app| {
                add_lib(
                    app,
                    "libex.dylib",
                    "#include <unistd.h>\nint f(void) { char *a[] = {0}; return execve(\"/x\", a, a); }\n",
                );
            },
            |_| {},
            "lib/libex.dylib: imports _execve (not in bundled-imports.txt)",
        ),
        (
            "compiled-in path outside the closed list (round 2, G9)",
            |app| {
                add_lib(
                    app,
                    "libpath.dylib",
                    "const char *p = \"/ocui-test-outside/evil.module\";\n",
                );
            },
            |_| {},
            "lib/libpath.dylib: compiled-in path /ocui-test-outside/evil.module is not in bundled-paths.txt",
        ),
        (
            "p11-kit module dir not neutralised (round 2, G9)",
            |app| {
                add_lib(
                    app,
                    "libp11-kit.0.dylib",
                    "const char *p = \"/opt/homebrew/etc/pkcs11/modules\";\n",
                );
            },
            |_| {},
            "lib/libp11-kit.0.dylib: compiled-in path /opt/homebrew/etc/pkcs11/modules is not neutralised",
        ),
        (
            "Data-volume path /System/Volumes/Data/private/tmp/x (review round 2 F1)",
            |app| {
                add_lib(
                    app,
                    "libdata0.dylib",
                    "const char *p = \"/System/Volumes/Data/private/tmp/x\";\n",
                );
            },
            |_| {},
            "lib/libdata0.dylib: compiled-in path /System/Volumes/Data/private/tmp/x is not in bundled-paths.txt",
        ),
        (
            "Data-volume path /System/Volumes/Data/Users/Shared/evil.module (review round 2 F1)",
            |app| {
                add_lib(
                    app,
                    "libdata1.dylib",
                    "const char *p = \"/System/Volumes/Data/Users/Shared/evil.module\";\n",
                );
            },
            |_| {},
            "lib/libdata1.dylib: compiled-in path /System/Volumes/Data/Users/Shared/evil.module is not in bundled-paths.txt",
        ),
        (
            "Data-volume path /System/Volumes/Data/opt/homebrew/etc/pkcs11/modules (review round 2 F1)",
            |app| {
                add_lib(
                    app,
                    "libdata2.dylib",
                    "const char *p = \"/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules\";\n",
                );
            },
            |_| {},
            "lib/libdata2.dylib: compiled-in path /System/Volumes/Data/opt/homebrew/etc/pkcs11/modules is not in bundled-paths.txt",
        ),
        (
            "volfs path in a __TEXT,__const array (review round 3 F1)",
            |app| {
                add_lib(app, "libvol.dylib", "const char p[] = \"x=/.vol/1/2\";\n");
            },
            |_| {},
            "lib/libvol.dylib: compiled-in path x=/.vol/1/2 is not in bundled-paths.txt",
        ),
        (
            "compiled-in path in a universal file's slices (round 2, G9)",
            |app| {
                let c = app.parent().unwrap().join("libfat.c");
                fs::write(&c, "const char *p = \"/ocui-test-outside/fat/x\";\n").unwrap();
                let out = app.join("Contents/Helpers/openconnect/lib/libfat.dylib");
                sh(
                    "cc",
                    &[
                        "-arch",
                        "arm64",
                        "-arch",
                        "x86_64",
                        "-dynamiclib",
                        "-install_name",
                        "@loader_path/libfat.dylib",
                        c.to_str().unwrap(),
                        "-o",
                        out.to_str().unwrap(),
                    ],
                );
                let p = app.join("Contents/Resources/THIRD-PARTY.md");
                let t =
                    fs::read_to_string(&p).unwrap() + "| lib/libfat.dylib | x | 1 | MIT | s |\n";
                fs::write(&p, t).unwrap();
            },
            |_| {},
            "lib/libfat.dylib: compiled-in path /ocui-test-outside/fat/x is not in bundled-paths.txt",
        ),
    ];
    for (name, before, after, message) in fails {
        let dir = spaced_dir();
        let app = signed_fixture(dir.path(), before);
        after(&app);
        let out = check_app_form("adhoc", &app, None, &[]);
        assert_eq!(out.status.code(), Some(1), "{name}: {}", text(&out.stderr));
        assert!(
            text(&out.stderr).contains(message),
            "{name}: {}",
            text(&out.stderr)
        );
    }
    // Warning only: archs differ from the Agent's (a universal bundle).
    let warns: Vec<(&str, Edit, &str)> = vec![(
        "arm64-only openconnect",
        |app| {
            put(
                "Contents/Helpers/openconnect/bin/openconnect",
                Macho::Arm64Only,
            )(app);
        },
        "check-release: warning: bundled openconnect is arm64; the app is arm64 x86_64",
    )];
    for (name, before, warning) in warns {
        let dir = spaced_dir();
        let app = signed_fixture(dir.path(), before);
        let out = check_app_form("adhoc", &app, None, &[]);
        ok(&out, name);
        assert!(
            text(&out.stderr).contains(warning),
            "{name}: {}",
            text(&out.stderr)
        );
        assert_eq!(text(&out.stdout), "check-release: ok\n");
    }
}

/// Task 034 AC 8, both sides: a 14.0 openconnect in an app whose plist says 13.0 fails item 15
/// (it was a warning before task 034); with the plist at 14.0 the whole `--app` check passes.
#[test]
fn check_release_bundled_minos_against_the_plist() {
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |app| {
        put(
            "Contents/Helpers/openconnect/bin/openconnect",
            Macho::Universal14,
        )(app);
    });
    let out = check_app_form("adhoc", &app, None, &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains(
            "check-release: 15 bundled openconnect: bin/openconnect needs macOS 14.0; the app says 13.0"
        ),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(text(&out.stdout), "");
    let dir = spaced_dir();
    let app = signed_fixture(dir.path(), |app| {
        put(
            "Contents/Helpers/openconnect/bin/openconnect",
            Macho::Universal14,
        )(app);
        set_min_macos("14.0")(app);
    });
    let out = check_app_form("adhoc", &app, None, &[]);
    ok(&out, "14.0 / 14.0");
    assert!(
        !text(&out.stderr).contains("needs macOS"),
        "{}",
        text(&out.stderr)
    );
}

/// KF-021 (task 047): lib.sh `flags_of` reads its input to the end, so a writer that, like
/// `codesign -d`, writes its report line by line is never killed by SIGPIPE after the
/// `CodeDirectory` line; `dmg.sh` runs `codesign -d … | flags_of` under pipefail, where that kill
/// made a signed app read as "not signed". One row per writer shape: (name, writer, exit, stdout).
#[test]
fn flags_of_reads_the_whole_report() {
    const CD: &str = "CodeDirectory v=20500 size=260 flags=0x10002(adhoc,runtime) hashes=2+3";
    let rows: Vec<(&str, String, i32, &str)> = vec![
        (
            "one write",
            format!("printf '%s\\n' 'Executable=x' '{CD}' 'Signature=adhoc'"),
            0,
            "0x10002\n",
        ),
        (
            "lines after the CodeDirectory line written later (codesign's shape)",
            format!(
                "echo '{CD}'; sleep 0.3; echo 'Signature=adhoc'; echo 'TeamIdentifier=not set'"
            ),
            0,
            "0x10002\n",
        ),
        (
            "two CodeDirectory lines: the first one's flags",
            format!("echo '{CD}'; sleep 0.3; echo 'CodeDirectory v=1 flags=0x2(adhoc)'"),
            0,
            "0x10002\n",
        ),
        (
            "no CodeDirectory line",
            "echo 'Signature=adhoc'; sleep 0.3; echo 'TeamIdentifier=not set'".to_owned(),
            1,
            "",
        ),
        (
            "a CodeDirectory line without flags",
            "echo 'CodeDirectory v=20500 size=260'; sleep 0.3; echo 'Signature=adhoc'".to_owned(),
            1,
            "",
        ),
    ];
    for (name, writer, code, stdout) in rows {
        let out = Command::new("/bin/bash")
            .arg("-c")
            .arg(format!(
                r#"set -o pipefail; . "$1/packaging/lib.sh"; {{ {writer}; }} | flags_of"#
            ))
            .arg("bash")
            .arg(repo())
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{name}: {}",
            text(&out.stderr)
        );
        assert_eq!(text(&out.stdout), stdout, "{name}");
    }
}

/// `bash -c '. packaging/lib.sh; required_min_macos <app>'` with `PATH` = `path_prefix` + the
/// system's.
fn required_min_macos(app: &Path, path_prefix: Option<&Path>) -> Output {
    let path = match path_prefix {
        Some(p) => format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", p.display()),
        None => "/usr/bin:/bin:/usr/sbin:/sbin".to_owned(),
    };
    Command::new("/bin/bash")
        .arg("-c")
        .arg(r#". "$1/packaging/lib.sh"; required_min_macos "$2""#)
        .arg("bash")
        .arg(repo())
        .arg(app)
        .env("PATH", path)
        .output()
        .unwrap()
}

/// Task 034 AC 8: lib.sh `required_min_macos`, one row per tree shape.
#[test]
fn required_min_macos_rows() {
    type Edit = fn(&Path);
    let rows: Vec<(&str, Edit, &str)> = vec![
        ("a 13.0 tree", |_| {}, "13.0\n"),
        (
            "a 12.0 file (never below 13.0)",
            |app| {
                put(
                    "Contents/Helpers/openconnect/lib/old.dylib",
                    Macho::Universal12,
                )(app);
            },
            "13.0\n",
        ),
        (
            "one 14.0 file among 13.0 files",
            |app| {
                put(
                    "Contents/Helpers/openconnect/lib/new.dylib",
                    Macho::Universal14,
                )(app);
            },
            "14.0\n",
        ),
        (
            "one 14.0 slice",
            |app| {
                put(
                    "Contents/Helpers/openconnect/bin/openconnect",
                    Macho::Mixed13And14,
                )(app);
            },
            "14.0\n",
        ),
        (
            "no bundled openconnect",
            |app| fs::remove_dir_all(app.join("Contents/Helpers/openconnect")).unwrap(),
            "13.0\n",
        ),
    ];
    for (name, edit, want) in rows {
        let dir = spaced_dir();
        let app = bundle(dir.path(), edit, false);
        let out = required_min_macos(&app, None);
        ok(&out, name);
        assert_eq!(text(&out.stdout), want, "{name}");
    }
    // A minos vtool prints in another form (a stub vtool defined here): refused, exit 1.
    let dir = spaced_dir();
    let app = bundle(dir.path(), |_| {}, false);
    let stubs = tempfile::tempdir().unwrap();
    let vtool = stubs.path().join("vtool");
    fs::write(&vtool, "#!/bin/sh\necho '    minos 14'\n").unwrap();
    fs::set_permissions(&vtool, fs::Permissions::from_mode(0o755)).unwrap();
    let out = required_min_macos(&app, Some(stubs.path()));
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("required_min_macos: ")
            && text(&out.stderr).contains(" has minos '14'"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(text(&out.stdout), "");
}

/// A signed fixture app thinned to `arch` (task 034: one app per architecture), `edit`ed before
/// the signature, renamed to `OpenConnect UI.app` (the name the cask installs) inside `dir`.
fn arch_app(dir: &Path, arch: &'static str, edit: impl FnOnce(&Path)) -> PathBuf {
    let app = bundle(
        dir,
        |app| {
            packaging::thin_all(arch)(app);
            edit(app);
        },
        true,
    );
    let named = dir.join("OpenConnect UI.app");
    fs::rename(&app, &named).unwrap();
    named
}

fn release_zip(app: &Path, out: &Path, arch: Option<&str>) -> Output {
    let mut cmd = Command::new("/bin/bash");
    cmd.arg(repo().join("packaging/release-zip.sh"))
        .arg(app)
        .arg(out)
        .env_remove("RELEASE_ARCH");
    if let Some(a) = arch {
        cmd.env("RELEASE_ARCH", a);
    }
    cmd.output().unwrap()
}

fn check_zip(zip: &Path, arch: &str, version: &str) -> Output {
    Command::new("/bin/bash")
        .arg(repo().join("packaging/check-zip.sh"))
        .arg(zip)
        .args([arch, version])
        .output()
        .unwrap()
}

/// Zips `src` with `ditto -c -k` (`--keepParent` when `keep_parent`) to `zip`.
fn ditto_zip(src: &Path, zip: &Path, keep_parent: bool) {
    let mut args = vec!["-c", "-k"];
    if keep_parent {
        args.push("--keepParent");
    }
    args.extend([src.to_str().unwrap(), zip.to_str().unwrap()]);
    sh("ditto", &args);
}

/// Task 034 AC 1: `release-zip.sh` packs each architecture's app; its `.sha256` is the zip's
/// `shasum -a 256` line; `check-zip.sh` passes on it.
#[test]
fn check_zip_accepts_each_arch() {
    for arch in ["arm64", "x86_64"] {
        let dir = spaced_dir();
        let app = arch_app(dir.path(), arch, |_| {});
        let out_dir = dir.path().join("dist");
        let out = release_zip(&app, &out_dir, Some(arch));
        ok(&out, arch);
        let name = format!("OpenConnect-UI-{VERSION}-{arch}.zip");
        let zip = out_dir.join(&name);
        assert_eq!(
            text(&out.stdout),
            format!("release-zip: {}\n", zip.display()),
            "{arch}"
        );
        let sum = Command::new("shasum")
            .args(["-a", "256", &name])
            .current_dir(&out_dir)
            .output()
            .unwrap();
        assert_eq!(
            fs::read_to_string(out_dir.join(format!("{name}.sha256"))).unwrap(),
            text(&sum.stdout),
            "{arch}"
        );
        let out = check_zip(&zip, arch, VERSION);
        ok(&out, arch);
        assert_eq!(text(&out.stdout), "check-zip: ok\n");
        // A second run replaces both files.
        ok(&release_zip(&app, &out_dir, Some(arch)), arch);
        assert_eq!(entries(&out_dir).len(), 2, "{arch}");
    }
}

/// Task 034 AC 1, G4: `release-zip.sh` refuses each shape before writing anything.
#[test]
fn release_zip_refusals() {
    let dir = spaced_dir();
    let app = arch_app(dir.path(), "arm64", |_| {});
    let out_dir = dir.path().join("dist");
    let rows: Vec<(Option<&str>, i32, &str)> = vec![
        (None, 2, "release-zip: RELEASE_ARCH= is not arm64 or x86_64"),
        (
            Some(""),
            2,
            "release-zip: RELEASE_ARCH= is not arm64 or x86_64",
        ),
        (
            Some("aarch64"),
            2,
            "release-zip: RELEASE_ARCH=aarch64 is not arm64 or x86_64",
        ),
        // A construct defined here.
        (Some("ocui-test-arch"), 2, "is not arm64 or x86_64"),
        (
            Some("x86_64"),
            1,
            "release-zip: Contents/MacOS/agent is 'arm64', not x86_64",
        ),
    ];
    for (arch, code, message) in rows {
        let out = release_zip(&app, &out_dir, arch);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{arch:?}: {}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stderr).contains(message),
            "{arch:?}: {}",
            text(&out.stderr)
        );
        assert!(!out_dir.exists(), "{arch:?}: wrote {}", out_dir.display());
    }
    // Wrong app name.
    let other = dir.path().join("Other.app");
    fs::rename(&app, &other).unwrap();
    let out = release_zip(&other, &out_dir, Some("arm64"));
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("must be named 'OpenConnect UI.app'"));
    fs::rename(&other, &app).unwrap();
    // Changed after signing.
    fs::write(app.join("Contents/Resources/notes.txt"), "changed\n").unwrap();
    let out = release_zip(&app, &out_dir, Some("arm64"));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("is not signed or its signature is not valid"));
    assert!(!out_dir.exists());
}

/// Task 034 AC 1: `check-zip.sh` fails on each planted shape, naming it.
#[test]
#[allow(clippy::too_many_lines, reason = "one row per shape")]
fn check_zip_refusals() {
    type Make = Box<dyn FnOnce(&Path) -> PathBuf>;
    let zip_name = format!("OpenConnect-UI-{VERSION}-arm64.zip");
    let rows: Vec<(&str, Make, String)> = vec![
        (
            "universal agent in an arm64 zip",
            Box::new(|dir: &Path| {
                let app = arch_app(dir, "arm64", |app| {
                    put("Contents/MacOS/agent", Macho::Universal13)(app);
                });
                let zip = dir.join(format!("OpenConnect-UI-{VERSION}-arm64.zip"));
                ditto_zip(&app, &zip, true);
                zip
            }),
            "check-zip: Contents/MacOS/agent: archs are 'x86_64 arm64', not arm64".to_owned(),
        ),
        (
            "x86_64 openconnect in an arm64 zip",
            Box::new(|dir: &Path| {
                let app = arch_app(dir, "arm64", |app| {
                    put("Contents/Helpers/openconnect/bin/openconnect", Macho::X86Only)(app);
                });
                let zip = dir.join(format!("OpenConnect-UI-{VERSION}-arm64.zip"));
                ditto_zip(&app, &zip, true);
                zip
            }),
            "check-zip: Contents/Helpers/openconnect/bin/openconnect: archs are 'x86_64', not arm64"
                .to_owned(),
        ),
        (
            "a file changed after signing",
            Box::new(|dir: &Path| {
                let app = arch_app(dir, "arm64", |_| {});
                fs::write(app.join("Contents/Resources/notes.txt"), "changed\n").unwrap();
                let zip = dir.join(format!("OpenConnect-UI-{VERSION}-arm64.zip"));
                ditto_zip(&app, &zip, true);
                zip
            }),
            "check-zip: codesign --verify --strict --deep failed on the app".to_owned(),
        ),
        (
            "two top-level entries",
            Box::new(|dir: &Path| {
                let stage = dir.join("stage");
                fs::create_dir(&stage).unwrap();
                let app = arch_app(&stage, "arm64", |_| {});
                assert!(app.exists());
                fs::write(stage.join("extra.txt"), "x\n").unwrap();
                let zip = dir.join(format!("OpenConnect-UI-{VERSION}-arm64.zip"));
                ditto_zip(&stage, &zip, false);
                zip
            }),
            "check-zip: the zip's top level is not exactly the directory 'OpenConnect UI.app'"
                .to_owned(),
        ),
        (
            "a zip that is not a zip",
            Box::new(|dir: &Path| {
                let zip = dir.join(format!("OpenConnect-UI-{VERSION}-arm64.zip"));
                fs::write(&zip, "not a zip\n").unwrap();
                zip
            }),
            "check-zip: the zip does not extract".to_owned(),
        ),
        (
            "wrong zip name",
            Box::new(|dir: &Path| {
                let app = arch_app(dir, "arm64", |_| {});
                let zip = dir.join(format!("OpenConnect-UI-{VERSION}-x86_64.zip"));
                ditto_zip(&app, &zip, true);
                zip
            }),
            format!("check-zip: the zip is not named {zip_name}"),
        ),
    ];
    for (name, make, message) in rows {
        let dir = spaced_dir();
        let zip = make(dir.path());
        let out = check_zip(&zip, "arm64", VERSION);
        assert_eq!(out.status.code(), Some(1), "{name}: {}", text(&out.stderr));
        assert!(
            text(&out.stderr).contains(&message),
            "{name}: {}",
            text(&out.stderr)
        );
        assert_eq!(text(&out.stdout), "", "{name}");
    }
    // Version mismatch: the zip named for 9.9.9 holds a VERSION app.
    let dir = spaced_dir();
    let app = arch_app(dir.path(), "arm64", |_| {});
    let zip = dir.path().join("OpenConnect-UI-9.9.9-arm64.zip");
    ditto_zip(&app, &zip, true);
    let out = check_zip(&zip, "arm64", "9.9.9");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains(&format!(
            "CFBundleShortVersionString is '{VERSION}', not 9.9.9"
        )),
        "{}",
        text(&out.stderr)
    );
    // Usage: an arch outside the list, a wrong argument count.
    for args in [vec!["aarch64", VERSION], vec!["arm64"]] {
        let out = Command::new("/bin/bash")
            .arg(repo().join("packaging/check-zip.sh"))
            .arg(&zip)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}
