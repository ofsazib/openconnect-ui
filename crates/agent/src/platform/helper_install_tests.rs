//! Task 029 PI-*: the macOS installer against fake app bundles in a temp dir and a stub
//! `osascript` (a script this test writes); one test runs the real `/usr/bin/osascript` without
//! the administrator clause.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use ocui_core::helper_setup::applescript::ADMIN_SUFFIX;
use ocui_core::helper_setup::{
    FailCode, HelperInstaller, HelperOp, InstallOutcome, Refusal, ScriptArgs, ScriptKind,
    admin_argv, run_op,
};
use tempfile::TempDir;

use super::*;

fn me() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn write_exec(p: &Path, body: &str) {
    fs::write(p, body).unwrap();
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

struct Fixture {
    tmp: TempDir,
    app: PathBuf,
    stub: PathBuf,
    log: PathBuf,
    env_log: PathBuf,
}

impl Fixture {
    /// `<tmp>/<name>/Contents/{MacOS/agent, Resources/helper/{install,uninstall}.sh}` and a stub
    /// osascript in `<tmp>/bin/` that records its argv (NUL-separated) and environment, writes
    /// `stderr_bytes` bytes of `x` then `tail` to stderr and exits `code`.
    fn new(name: &str, stderr_bytes: usize, tail: &str, code: i32) -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join(name);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(app.join("Contents/Resources/helper")).unwrap();
        write_exec(&app.join("Contents/MacOS/agent"), "#!/bin/sh\n");
        for s in ["install.sh", "uninstall.sh"] {
            write_exec(
                &app.join("Contents/Resources/helper").join(s),
                "#!/bin/bash\n",
            );
        }
        let bin = tmp.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let log = tmp.path().join("argv.log");
        let env_log = tmp.path().join("env.log");
        let stub = bin.join("osascript");
        write_exec(
            &stub,
            &format!(
                "#!/bin/bash\nprintf '%s\\0' \"$@\" > '{}'\n/usr/bin/env > '{}'\nhead -c {stderr_bytes} /dev/zero | tr '\\0' x >&2\nprintf '%s\\n' '{tail}' >&2\nexit {code}\n",
                log.display(),
                env_log.display()
            ),
        );
        Fixture {
            tmp,
            app,
            stub,
            log,
            env_log,
        }
    }

    fn installer(&self) -> MacHelperInstaller {
        MacHelperInstaller::with(self.app.clone(), self.stub.clone(), me())
    }

    fn recorded(&self) -> Option<Vec<String>> {
        let bytes = fs::read(&self.log).ok()?;
        Some(
            bytes
                .split(|b| *b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8(s.to_vec()).unwrap())
                .collect(),
        )
    }
}

fn expected_text(app_real: &Path, uid: u32) -> String {
    format!(
        "do shell script \"/bin/bash '{}/Contents/Resources/helper/install.sh' '{uid}'\" with prompt \"OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up.\" with administrator privileges",
        app_real.display()
    )
}

/// PI-argv (AC 2) and PI-uid-is-getuid (AC 3).
#[test]
fn install_runs_the_stub_with_exactly_the_fixed_argv() {
    let f = Fixture::new("My App.app", 0, "", 0);
    assert_eq!(
        run_op(&f.installer(), HelperOp::Install),
        InstallOutcome::Done
    );
    let real = fs::canonicalize(&f.app).unwrap();
    assert_eq!(
        f.recorded().unwrap(),
        ["-e".to_owned(), expected_text(&real, me())]
    );
    assert_eq!(f.installer().uid().unwrap().get(), me());
}

/// PI-env-cleared: `osascript` gets `PATH` only (the stub's own shell adds `PWD`, `SHLVL`, `_`).
#[test]
fn osascript_gets_path_only() {
    let f = Fixture::new("A.app", 0, "", 0);
    run_op(&f.installer(), HelperOp::Remove);
    let env = fs::read_to_string(&f.env_log).unwrap();
    let vars: Vec<&str> = env
        .lines()
        .filter(|l| {
            !["PWD=", "SHLVL=", "_=", "OLDPWD="]
                .iter()
                .any(|p| l.starts_with(p))
        })
        .collect();
    assert_eq!(vars, ["PATH=/usr/bin:/bin:/usr/sbin:/sbin"]);
    assert!(f.recorded().unwrap()[1].contains("uninstall.sh'\""));
}

/// PI-symlink-out (AC 7, §8b): a script or the helper directory symlinked out of the bundle is
/// refused and nothing runs.
#[test]
fn symlinks_out_of_the_bundle_are_refused() {
    let f = Fixture::new("A.app", 0, "", 0);
    let evil = f.tmp.path().join("evil.sh");
    write_exec(&evil, "#!/bin/bash\n");
    let script = f.app.join("Contents/Resources/helper/install.sh");
    fs::remove_file(&script).unwrap();
    symlink(&evil, &script).unwrap();
    assert_eq!(
        run_op(&f.installer(), HelperOp::Install),
        InstallOutcome::Refused(Refusal::OutsideBundle)
    );
    assert_eq!(f.recorded(), None);

    let g = Fixture::new("B.app", 0, "", 0);
    let outside = g.tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    write_exec(&outside.join("uninstall.sh"), "#!/bin/bash\n");
    let dir = g.app.join("Contents/Resources/helper");
    fs::remove_dir_all(&dir).unwrap();
    symlink(&outside, &dir).unwrap();
    assert_eq!(
        run_op(&g.installer(), HelperOp::Remove),
        InstallOutcome::Refused(Refusal::OutsideBundle)
    );
    assert_eq!(g.recorded(), None);

    // A missing script is refused too.
    let h = Fixture::new("C.app", 0, "", 0);
    fs::remove_file(h.app.join("Contents/Resources/helper/install.sh")).unwrap();
    assert_eq!(
        run_op(&h.installer(), HelperOp::Install),
        InstallOutcome::Refused(Refusal::OutsideBundle)
    );
}

/// A script that is a directory is `NotRegularFile`.
#[test]
fn a_directory_script_is_refused() {
    let f = Fixture::new("A.app", 0, "", 0);
    let script = f.app.join("Contents/Resources/helper/install.sh");
    fs::remove_file(&script).unwrap();
    fs::create_dir(&script).unwrap();
    assert_eq!(
        f.installer().locate(ScriptKind::Install),
        Err(Refusal::NotRegularFile)
    );
}

/// An app reached through a symlink passes: the argv names the real app's script.
#[test]
fn an_app_reached_through_a_symlink_uses_the_real_path() {
    let f = Fixture::new("Real.app", 0, "", 0);
    let link = f.tmp.path().join("Link.app");
    symlink(&f.app, &link).unwrap();
    let inst = MacHelperInstaller::with(link, f.stub.clone(), me());
    assert_eq!(run_op(&inst, HelperOp::Install), InstallOutcome::Done);
    let real = fs::canonicalize(&f.app).unwrap();
    assert_eq!(f.recorded().unwrap()[1], expected_text(&real, me()));
}

/// The test process's main bundle is not an app: refused unrun.
#[test]
fn the_test_binary_is_not_bundled() {
    let f = Fixture::new("A.app", 0, "", 0);
    let inst = MacHelperInstaller {
        bundle: None,
        program: f.stub.clone(),
        owner: me(),
    };
    assert_eq!(inst.locate(ScriptKind::Install), Err(Refusal::NotBundled));
}

/// PI-not-bundled.
#[test]
fn not_bundled_is_refused() {
    let f = Fixture::new("A.app", 0, "", 0);
    for exe in [
        f.tmp.path().join("target/debug"),
        f.tmp.path().join("X"),
        f.tmp.path().join(".app"),
        f.tmp.path().join("A.App"),
        PathBuf::from("A.app"),
        PathBuf::from("/"),
    ] {
        let inst = MacHelperInstaller::with(exe.clone(), f.stub.clone(), me());
        assert_eq!(
            run_op(&inst, HelperOp::Install),
            InstallOutcome::Refused(Refusal::NotBundled),
            "{}",
            exe.display()
        );
    }
    assert_eq!(f.recorded(), None);
}

/// PI-osascript-pinned (G4): a writable stub is refused unrun; the real osascript passes.
#[test]
fn osascript_pin_check() {
    let f = Fixture::new("A.app", 0, "", 0);
    fs::set_permissions(&f.stub, fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(
        run_op(&f.installer(), HelperOp::Install),
        InstallOutcome::Refused(Refusal::OsascriptUnpinned)
    );
    assert_eq!(f.recorded(), None);
    // Another owner than the required one.
    let g = Fixture::new("B.app", 0, "", 0);
    let inst = MacHelperInstaller::with(g.app.clone(), g.stub.clone(), me() + 1);
    assert_eq!(
        run_op(&inst, HelperOp::Install),
        InstallOutcome::Refused(Refusal::OsascriptUnpinned)
    );
    assert_eq!(g.recorded(), None);
    assert_eq!(check_pinned_path(Path::new(OSASCRIPT), 0, &has_acl), Ok(()));
    assert_eq!(
        MacHelperInstaller::production().program,
        PathBuf::from(OSASCRIPT)
    );
}

/// PI-stderr-bounded: 1 MiB of stderr then the error number; read without a hang, mapped from
/// the last line; the cancel number maps to `Cancelled`.
#[test]
fn stderr_is_bounded_and_mapped() {
    let f = Fixture::new("A.app", 1024 * 1024, "0:1: execution error: x (4)", 1);
    assert_eq!(
        run_op(&f.installer(), HelperOp::Install),
        InstallOutcome::Failed(FailCode(4))
    );
    let g = Fixture::new(
        "B.app",
        0,
        "0:52: execution error: User canceled. (-128)",
        1,
    );
    assert_eq!(
        run_op(&g.installer(), HelperOp::Install),
        InstallOutcome::Cancelled
    );
}

/// PI-osascript-real-quoting (§8b): the real `/usr/bin/osascript`, with the built text minus the
/// administrator clause and the same cleared environment, runs `/bin/bash` on a script whose app
/// path holds each special character; the script's `$0` and `$1` equal the path and the uid.
/// The full text (with the clause) compiles with `osacompile`.
#[test]
fn real_osascript_quoting() {
    for name in [
        "My App.app",
        "it's.app",
        "say \"hi\".app",
        "back\\slash.app",
        "$(touch pwned).app",
        "`id`;x.app",
        "x\" & (do shell script \"id\") & \".app",
        "café.app",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join(name);
        let res = app.join("Contents/Resources/helper");
        fs::create_dir_all(&res).unwrap();
        let out = tmp.path().join("out");
        write_exec(
            &res.join("install.sh"),
            &format!("printf '%s\\0%s' \"$0\" \"$1\" > '{}'\n", out.display()),
        );
        let real = fs::canonicalize(&app).unwrap();
        let script = CheckedScript::new(
            ScriptKind::Install,
            &real,
            &real.join("Contents/Resources/helper/install.sh"),
        )
        .unwrap();
        let argv = admin_argv(&script, ScriptArgs::Install(AllowedUid::new(501).unwrap())).unwrap();
        let text = &argv.as_slice()[2];
        let compiled = tmp.path().join("c.scpt");
        let c = Command::new("/usr/bin/osacompile")
            .arg("-e")
            .arg(text)
            .arg("-o")
            .arg(&compiled)
            .output()
            .unwrap();
        assert!(
            c.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&c.stderr)
        );
        let no_admin = text.strip_suffix(ADMIN_SUFFIX).unwrap();
        let r = Command::new(OSASCRIPT)
            .arg("-e")
            .arg(no_admin)
            .env_clear()
            .env("PATH", OSASCRIPT_PATH_VAR)
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert!(
            r.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        let got = fs::read(&out).unwrap();
        let mut want = real
            .join("Contents/Resources/helper/install.sh")
            .into_os_string()
            .into_encoded_bytes();
        want.push(0);
        want.extend_from_slice(b"501");
        assert_eq!(got, want, "{name}");
        assert!(!tmp.path().join("pwned").exists(), "{name}");
    }
}
