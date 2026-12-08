//! `packaging/helper-install.sh` under `--prefix <tmp>` with stub `launchctl`, `chown` and `id`
//! first on `PATH` (no root), `packaging/bundle-id.sh`, and the `make helper-install` recipe.
//!
//! The stub `launchctl` appends its arguments to `$STUB_LOG` and keeps "loaded" as the file
//! `$STUB_STATE` (`bootstrap` creates it, `bootout` removes it unless `STUB_STICKY` is set,
//! `print` exits 0 when it exists, else 113); `bootstrap` exits 5 when `STUB_FAIL_BOOTSTRAP` is
//! set. The stub `chown` appends its arguments to `$STUB_CHOWN_LOG`. The stub `id -u` prints
//! `$STUB_EUID` when set (0 = "running as root"), else runs `/usr/bin/id`.
//!
//! Each `Env` plants a bundled openconnect tree at `<tmp>/bundle` (`bin/openconnect` printing
//! `OpenConnect version v9.21`, `etc/gnutls-config` = packaging/gnutls-config (task 031.02),
//! `etc/vpnc-script`, `etc/vpnc-wrapper` = packaging/vpnc-wrapper.sh, `lib/liba.1.dylib`) for `--openconnect-dir` (task 031); the real debug Helper installs the
//! copy under the prefix with `--test-install-root`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ocui_core::BUNDLE_ID as ID;
use tempfile::TempDir;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn script() -> PathBuf {
    repo().join("packaging/helper-install.sh")
}

fn my_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn label() -> String {
    format!("{ID}.helper")
}

const LAUNCHCTL: &str = r#"#!/bin/bash
printf '%s\n' "$*" >> "$STUB_LOG"
case "$1" in
print) [ -e "$STUB_STATE" ] && exit 0; exit 113 ;;
bootout) [ -n "${STUB_STICKY:-}" ] || rm -f "$STUB_STATE"; exit 0 ;;
bootstrap) [ -n "${STUB_FAIL_BOOTSTRAP:-}" ] && exit 5; : > "$STUB_STATE"; exit 0 ;;
*) exit 64 ;;
esac
"#;

const CHOWN: &str = r#"#!/bin/bash
printf '%s\n' "$*" >> "$STUB_CHOWN_LOG"
"#;

/// The default fake openconnect.
const FAKE_OC: &str = "#!/bin/bash\nprintf 'OpenConnect version v9.21\\n'\n";
const FAKE_SCRIPT: &str = "#!/bin/sh\n# fake vpnc-script\nexit 0\n";

fn write_exec(path: &Path, body: &[u8]) {
    let _ = fs::remove_file(path);
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

const ID_STUB: &str = r#"#!/bin/bash
if [ "${1:-}" = -u ] && [ -n "${STUB_EUID:-}" ]; then echo "$STUB_EUID"; exit 0; fi
exec /usr/bin/id "$@"
"#;

/// How the script is run: as the test user, or "as root" (stub `id -u` → 0) with `SUDO_UID`.
#[derive(Clone, Copy)]
enum As<'a> {
    User,
    Root(Option<&'a str>),
}

struct Env {
    tmp: TempDir,
    prefix: PathBuf,
    stubs: PathBuf,
    helper: PathBuf,
    bundle: PathBuf,
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("root");
        fs::create_dir(&prefix).unwrap();
        let stubs = tmp.path().join("stubs");
        fs::create_dir(&stubs).unwrap();
        for (name, body) in [("launchctl", LAUNCHCTL), ("chown", CHOWN), ("id", ID_STUB)] {
            let p = stubs.join(name);
            fs::write(&p, body).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let src = tmp.path().join("src");
        fs::create_dir(&src).unwrap();
        let helper = src.join("helper");
        fs::copy(env!("CARGO_BIN_EXE_helper"), &helper).unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
        let bundle = tmp.path().join("bundle");
        for d in ["bin", "etc", "lib"] {
            fs::create_dir_all(bundle.join(d)).unwrap();
        }
        write_exec(&bundle.join("bin/openconnect"), FAKE_OC.as_bytes());
        write_exec(&bundle.join("etc/vpnc-script"), FAKE_SCRIPT.as_bytes());
        write_exec(
            &bundle.join("etc/vpnc-wrapper"),
            &fs::read(repo().join("packaging/vpnc-wrapper.sh")).unwrap(),
        );
        fs::write(
            bundle.join("etc/gnutls-config"),
            fs::read(repo().join("packaging/gnutls-config")).unwrap(),
        )
        .unwrap();
        fs::set_permissions(
            bundle.join("etc/gnutls-config"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        fs::write(bundle.join("lib/liba.1.dylib"), b"liba").unwrap();
        fs::set_permissions(
            bundle.join("lib/liba.1.dylib"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        fs::create_dir(tmp.path().join("t")).unwrap();
        Env {
            tmp,
            prefix,
            stubs,
            helper,
            bundle,
        }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.prefix.join(rel)
    }

    fn bin(&self) -> PathBuf {
        self.path(&format!("Library/PrivilegedHelperTools/{ID}.helper"))
    }

    fn plist(&self) -> PathBuf {
        self.path(&format!("Library/LaunchDaemons/{ID}.helper.plist"))
    }

    /// `<id>/`: the directory holding the openconnect copy (task 031).
    fn oc_root(&self) -> PathBuf {
        self.path(&format!("Library/PrivilegedHelperTools/{ID}"))
    }

    /// The openconnect copy (task 031).
    fn copy(&self) -> PathBuf {
        self.oc_root().join("openconnect")
    }

    fn oc_bin(&self) -> PathBuf {
        self.copy().join("bin/openconnect")
    }

    fn oc_script(&self) -> PathBuf {
        self.copy().join("etc/vpnc-script")
    }

    /// The installed vpnc-wrapper (task 025).
    fn oc_wrapper(&self) -> PathBuf {
        self.copy().join("etc/vpnc-wrapper")
    }

    /// A pre-031 flat copy: `<id>.<name>`.
    fn legacy(&self, name: &str) -> PathBuf {
        self.path(&format!("Library/PrivilegedHelperTools/{ID}.{name}"))
    }

    fn stage_root(&self) -> PathBuf {
        self.tmp.path().join("t")
    }

    fn sock_dir(&self) -> PathBuf {
        self.path(&format!("var/run/{ID}"))
    }

    fn launchctl_log_path(&self) -> PathBuf {
        self.tmp.path().join("launchctl.log")
    }

    fn chown_log_path(&self) -> PathBuf {
        self.tmp.path().join("chown.log")
    }

    fn state(&self) -> PathBuf {
        self.tmp.path().join("loaded")
    }

    fn lines(path: &Path) -> Vec<String> {
        fs::read_to_string(path).map_or_default(|s| s.lines().map(str::to_owned).collect())
    }

    /// Returns and clears the `launchctl` calls so far.
    fn take_launchctl(&self) -> Vec<String> {
        let lines = Env::lines(&self.launchctl_log_path());
        let _ = fs::remove_file(self.launchctl_log_path());
        lines
    }

    fn take_chown(&self) -> Vec<String> {
        let lines = Env::lines(&self.chown_log_path());
        let _ = fs::remove_file(self.chown_log_path());
        lines
    }

    fn command(&self, who: As<'_>, extra_env: &[(&str, &str)]) -> Command {
        let mut cmd = Command::new("bash");
        cmd.env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", self.stubs.display()),
            )
            .env("TMPDIR", self.stage_root())
            .env("STUB_LOG", self.launchctl_log_path())
            .env("STUB_CHOWN_LOG", self.chown_log_path())
            .env("STUB_STATE", self.state());
        if let As::Root(sudo_uid) = who {
            cmd.env("STUB_EUID", "0");
            if let Some(uid) = sudo_uid {
                cmd.env("SUDO_UID", uid);
            }
        }
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd
    }

    fn run(&self, args: &[&str], who: As<'_>, extra_env: &[(&str, &str)]) -> Output {
        self.command(who, extra_env)
            .arg(script())
            .args(args)
            .output()
            .unwrap()
    }

    fn install_args(&self) -> Vec<String> {
        vec![
            "install".into(),
            "--bundle-id".into(),
            ID.into(),
            "--helper-bin".into(),
            self.helper.to_str().unwrap().into(),
            "--openconnect-dir".into(),
            self.bundle.to_str().unwrap().into(),
            "--prefix".into(),
            self.prefix.to_str().unwrap().into(),
        ]
    }

    fn uninstall_args(&self) -> Vec<String> {
        vec![
            "uninstall".into(),
            "--bundle-id".into(),
            ID.into(),
            "--prefix".into(),
            self.prefix.to_str().unwrap().into(),
        ]
    }

    fn install(&self, who: As<'_>) -> Output {
        let args = self.install_args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run(&args, who, &[])
    }

    fn uninstall(&self) -> Output {
        let args = self.uninstall_args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run(&args, As::User, &[])
    }

    fn snapshot(&self) -> Tree {
        snapshot(&self.prefix)
    }

    fn plist_json(&self) -> serde_json::Value {
        let out = Command::new("plutil")
            .args(["-convert", "json", "-o", "-"])
            .arg(self.plist())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

/// relative path → (kind, mode & 0o7777, bytes or link target), with the prefix in file bytes
/// replaced by `<P>` so two prefixes compare equal.
type Tree = BTreeMap<String, (char, u32, Vec<u8>)>;

fn snapshot(root: &Path) -> Tree {
    let mut tree = Tree::new();
    walk(root, root, &mut tree);
    tree
}

fn walk(root: &Path, dir: &Path, tree: &mut Tree) {
    let prefix = root.to_str().unwrap();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let meta = fs::symlink_metadata(&path).unwrap();
        let mode = meta.permissions().mode() & 0o7777;
        let ft = meta.file_type();
        if ft.is_symlink() {
            let target = fs::read_link(&path).unwrap();
            tree.insert(rel, ('l', 0, target.to_str().unwrap().as_bytes().to_vec()));
        } else if ft.is_dir() {
            tree.insert(rel, ('d', mode, Vec::new()));
            walk(root, &path, tree);
        } else if ft.is_socket() {
            tree.insert(rel, ('s', mode, Vec::new()));
        } else if ft.is_fifo() {
            tree.insert(rel, ('p', mode, Vec::new()));
        } else {
            let bytes = fs::read(&path).unwrap();
            let bytes = String::from_utf8(bytes.clone())
                .map(|s| s.replace(prefix, "<P>").into_bytes())
                .unwrap_or(bytes);
            tree.insert(rel, ('f', mode, bytes));
        }
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn assert_exit(out: &Output, code: i32) {
    assert_eq!(
        out.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        stdout(out),
        stderr(out)
    );
}

fn print_call() -> String {
    format!("print system/{}", label())
}

fn bootout_call() -> String {
    format!("bootout system/{}", label())
}

fn bootstrap_call(env: &Env) -> String {
    format!("bootstrap system {}", env.plist().display())
}

/// The installed tree: the three parents, the log dir, the binary, the openconnect and
/// vpnc-script copies, the vpnc-wrapper (task 025), the priority file (task 031.02) and the plist, nothing else (the planted fake Homebrew under `opt/` aside).
fn assert_installed_tree(env: &Env) {
    let tree = env.snapshot();
    let keys: Vec<(&str, char, u32)> = tree
        .iter()
        .filter(|(k, _)| !k.starts_with("opt"))
        .map(|(k, v)| (k.as_str(), v.0, v.1))
        .collect();
    let bin = format!("Library/PrivilegedHelperTools/{ID}.helper");
    let root = format!("Library/PrivilegedHelperTools/{ID}");
    let c = |rel: &str| format!("{root}/openconnect{rel}");
    let (copy, cbin, coc, cetc, cconf, cscript, cwrapper, clib, cliba, cman) = (
        c(""),
        c("/bin"),
        c("/bin/openconnect"),
        c("/etc"),
        c("/etc/gnutls-config"),
        c("/etc/vpnc-script"),
        c("/etc/vpnc-wrapper"),
        c("/lib"),
        c("/lib/liba.1.dylib"),
        c("/manifest.sha256"),
    );
    let plist = format!("Library/LaunchDaemons/{ID}.helper.plist");
    let logs = format!("Library/Logs/{ID}");
    let mut want = vec![
        ("Library", 'd', 0o755),
        ("Library/LaunchDaemons", 'd', 0o755),
        (plist.as_str(), 'f', 0o644),
        ("Library/Logs", 'd', 0o755),
        (logs.as_str(), 'd', 0o755),
        ("Library/PrivilegedHelperTools", 'd', 0o755),
        (bin.as_str(), 'f', 0o755),
        (root.as_str(), 'd', 0o755),
        (copy.as_str(), 'd', 0o755),
        (cbin.as_str(), 'd', 0o755),
        (coc.as_str(), 'f', 0o755),
        (cetc.as_str(), 'd', 0o755),
        (cconf.as_str(), 'f', 0o644),
        (cscript.as_str(), 'f', 0o755),
        (cwrapper.as_str(), 'f', 0o755),
        (clib.as_str(), 'd', 0o755),
        (cliba.as_str(), 'f', 0o644),
        (cman.as_str(), 'f', 0o644),
    ];
    want.sort_unstable();
    assert_eq!(keys, want);
    assert_eq!(
        fs::read(env.bin()).unwrap(),
        fs::read(&env.helper).unwrap(),
        "the installed binary is the given one"
    );
    for rel in [
        "bin/openconnect",
        "etc/gnutls-config",
        "etc/vpnc-script",
        "etc/vpnc-wrapper",
        "lib/liba.1.dylib",
    ] {
        assert_eq!(
            fs::read(env.copy().join(rel)).unwrap(),
            fs::read(env.bundle.join(rel)).unwrap(),
            "the copy's {rel} is the bundle's"
        );
    }
    let manifest = fs::read_to_string(env.copy().join("manifest.sha256")).unwrap();
    assert_eq!(manifest.lines().count(), 5, "{manifest}");
}

fn assert_plist(env: &Env, uid: &str) {
    let lint = Command::new("plutil")
        .arg("-lint")
        .arg(env.plist())
        .output()
        .unwrap();
    assert!(lint.status.success(), "{}", stdout(&lint));
    let log = env.path(&format!("Library/Logs/{ID}/helper.log"));
    let want = serde_json::json!({
        "Label": label(),
        "ProgramArguments": [env.bin().to_str().unwrap(), "--allowed-uid", uid],
        // T37 (task 030.01): the Helper's XPC Mach service, exactly one name.
        "MachServices": { label(): true },
        "RunAtLoad": true,
        "KeepAlive": true,
        "StandardOutPath": log.to_str().unwrap(),
        "StandardErrorPath": log.to_str().unwrap(),
    });
    assert_eq!(env.plist_json(), want);
}

#[test]
fn install_as_root_writes_tree_with_modes_and_owners() {
    let env = Env::new();
    // Under umask 077 the modes still come out exact: the script sets them.
    let args = env.install_args();
    let out = env
        .command(As::Root(Some("501")), &[])
        .arg("-c")
        .arg("umask 077; exec bash \"$0\" \"$@\"")
        .arg(script())
        .args(&args)
        .output()
        .unwrap();
    assert_exit(&out, 0);
    assert_installed_tree(&env);
    assert_plist(&env, "501");
    let p = |rel: &str| format!("root:wheel {}", env.path(rel).display());
    assert_eq!(
        env.take_chown(),
        [
            p("Library/PrivilegedHelperTools"),
            p("Library/LaunchDaemons"),
            p("Library/Logs"),
            p(&format!("Library/Logs/{ID}")),
            p(&format!("Library/PrivilegedHelperTools/{ID}.helper.new")),
            p(&format!("Library/LaunchDaemons/{ID}.helper.plist.new")),
        ]
    );
    assert_eq!(env.take_launchctl(), [print_call(), bootstrap_call(&env)]);
}

#[test]
fn install_as_user_uses_own_uid_and_no_chown() {
    let env = Env::new();
    let args = env.install_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = env.run(&args, As::User, &[("SUDO_UID", "7")]);
    assert_exit(&out, 0);
    assert_installed_tree(&env);
    assert_plist(&env, &my_uid().to_string());
    assert_eq!(env.take_chown(), Vec::<String>::new());
    assert!(
        stdout(&out).contains(&format!("allowed uid {}", my_uid())),
        "{}",
        stdout(&out)
    );
}

#[test]
fn install_twice_is_idempotent() {
    let env = Env::new();
    assert_exit(&env.install(As::Root(Some("501"))), 0);
    let first = env.snapshot();
    env.take_launchctl();
    env.take_chown();
    assert_exit(&env.install(As::Root(Some("501"))), 0);
    assert_eq!(env.snapshot(), first);
    assert_eq!(
        env.take_launchctl(),
        [
            print_call(),
            bootout_call(),
            print_call(),
            bootstrap_call(&env)
        ]
    );
    // On a second run the parents exist: only the log dir and the two new files (the Helper and
    // the plist; the Helper writes the openconnect copy itself, task 031) are chowned.
    assert_eq!(env.take_chown().len(), 3);
}

#[test]
fn reinstall_replaces_a_changed_binary() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::copy("/usr/bin/true", &env.helper).unwrap();
    env.take_launchctl();
    assert_exit(&env.install(As::User), 0);
    assert_eq!(
        fs::read(env.bin()).unwrap(),
        fs::read("/usr/bin/true").unwrap()
    );
    let calls = env.take_launchctl();
    assert_eq!(calls[1], bootout_call());
    assert_eq!(calls.last().unwrap(), &bootstrap_call(&env));
}

#[test]
fn install_converges_when_plist_exists_but_job_not_loaded() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    let fresh = env.snapshot();
    fs::remove_file(env.state()).unwrap();
    env.take_launchctl();
    assert_exit(&env.install(As::User), 0);
    assert_eq!(env.take_launchctl(), [print_call(), bootstrap_call(&env)]);
    assert_eq!(env.snapshot(), fresh);
}

#[test]
fn install_converges_when_job_loaded_but_plist_missing() {
    let reference = Env::new();
    assert_exit(&reference.install(As::User), 0);
    let env = Env::new();
    fs::write(env.state(), b"").unwrap();
    assert_exit(&env.install(As::User), 0);
    assert_eq!(
        env.take_launchctl(),
        [
            print_call(),
            bootout_call(),
            print_call(),
            bootstrap_call(&env)
        ]
    );
    assert_eq!(env.snapshot(), reference.snapshot());
}

#[test]
fn bootstrap_failure_exits_1_and_rerun_converges() {
    let reference = Env::new();
    assert_exit(&reference.install(As::User), 0);
    let env = Env::new();
    let args = env.install_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = env.run(&args, As::User, &[("STUB_FAIL_BOOTSTRAP", "1")]);
    assert_exit(&out, 1);
    assert!(
        stderr(&out).contains("bootstrap failed"),
        "{}",
        stderr(&out)
    );
    assert!(!env.state().exists());
    assert_exit(&env.install(As::User), 0);
    assert!(env.state().exists());
    assert_eq!(env.snapshot(), reference.snapshot());
}

#[test]
fn install_exits_1_when_job_stays_loaded() {
    let env = Env::new();
    fs::write(env.state(), b"").unwrap();
    let args = env.install_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = env.run(&args, As::User, &[("STUB_STICKY", "1")]);
    assert_exit(&out, 1);
    assert!(stderr(&out).contains("still loaded"), "{}", stderr(&out));
    assert!(!env.bin().exists());
    assert!(!env.plist().exists());
    let calls = env.take_launchctl();
    assert!(
        !calls.iter().any(|c| c.starts_with("bootstrap")),
        "{calls:?}"
    );
}

/// Siblings in the same directories: another vendor's plist and helper, a log file.
fn plant_siblings(env: &Env) {
    fs::write(env.path("Library/LaunchDaemons/com.other.plist"), b"other").unwrap();
    fs::write(
        env.path("Library/PrivilegedHelperTools/com.other.helper"),
        b"other",
    )
    .unwrap();
    fs::write(env.path(&format!("Library/Logs/{ID}/helper.log")), b"log").unwrap();
}

/// A stale socket file at `dest` (`ocui_test_support::plant_socket_file`: this crate refuses
/// Unix-socket binding APIs, task 030.02).
fn plant_socket(dest: &Path) {
    ocui_test_support::plant_socket_file(dest);
}

/// A 030-era socket directory: `var/run/<id>/` (0755) holding `helper.sock` of `kind`
/// (`socket`, `file`, `symlink` to an outside file whose bytes the test checks, or `none`).
fn plant_030_dir(env: &Env, kind: &str) -> Option<PathBuf> {
    fs::create_dir_all(env.sock_dir()).unwrap();
    fs::set_permissions(env.sock_dir(), fs::Permissions::from_mode(0o755)).unwrap();
    let sock = env.sock_dir().join("helper.sock");
    match kind {
        "socket" => plant_socket(&sock),
        "file" => fs::write(&sock, b"old").unwrap(),
        "symlink" => {
            let outside = env.tmp.path().join("outside-target");
            fs::write(&outside, b"keep").unwrap();
            symlink(&outside, &sock).unwrap();
            return Some(outside);
        }
        _ => {}
    }
    None
}

/// T4a, T4b (task 030.02, AC 4, §8): install over a 030-era install removes `/var/run/<id>/`
/// for each shape the rule removes (a stale socket, a file, a symlink, nothing inside); the
/// installed tree is exactly the usual one; a symlink's target is untouched. T6a (§8b): the old
/// socket path then gives `NotFound` (ENOENT), not `ConnectionRefused` (a stale socket).
#[test]
fn install_over_030_era_install_removes_socket_dir() {
    for kind in ["socket", "file", "symlink", "none"] {
        let env = Env::new();
        assert_exit(&env.install(As::User), 0);
        let outside = plant_030_dir(&env, kind);
        // The prefix path is too long for `sun_path`: connect through a short link in /tmp to
        // the socket directory (followed as a path component).
        let short = tempfile::tempdir_in("/tmp").unwrap();
        symlink(env.sock_dir(), short.path().join("d")).unwrap();
        let sock = short.path().join("d/helper.sock");
        if kind == "socket" {
            let before = std::os::unix::net::UnixStream::connect(&sock).unwrap_err();
            assert_eq!(before.kind(), std::io::ErrorKind::ConnectionRefused);
        }
        let out = env.install(As::User);
        assert_exit(&out, 0);
        assert!(
            !stderr(&out).contains("left in place"),
            "{kind}: {}",
            stderr(&out)
        );
        assert!(
            fs::symlink_metadata(env.sock_dir()).is_err(),
            "{kind}: dir left"
        );
        // `var/run` stands in for the system's own /var/run (planted by this test): it is left
        // empty, and removing it (fails when not empty) leaves the usual installed tree.
        fs::remove_dir(env.path("var/run")).unwrap();
        fs::remove_dir(env.path("var")).unwrap();
        assert_installed_tree(&env);
        let after = std::os::unix::net::UnixStream::connect(&sock).unwrap_err();
        assert_eq!(after.kind(), std::io::ErrorKind::NotFound, "{kind}");
        if let Some(target) = outside {
            assert_eq!(fs::read(target).unwrap(), b"keep", "{kind}");
        }
    }
}

/// T4d (task 030.02, §8 upgrade with the old Helper running): a dry-run install over a loaded
/// job and a 030-era directory prints the bootout, then the removal, then the first copy; it
/// changes nothing.
#[test]
fn install_dry_run_boots_out_before_removing_the_socket_dir() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_030_dir(&env, "socket");
    let before = env.snapshot();
    let mut args = env.install_args();
    args.push("--dry-run".into());
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = env.run(&args_ref, As::User, &[]);
    assert_exit(&out, 0);
    assert_eq!(env.snapshot(), before);
    let text = stdout(&out);
    let at = |needle: &str| {
        text.lines()
            .position(|l| l.starts_with(needle))
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    let bootout = at(&format!("+ launchctl bootout system/{}", label()));
    let rm = at(&format!(
        "+ rm -f {}",
        env.sock_dir().join("helper.sock").display()
    ));
    let rmdir = at(&format!("+ rmdir {}", env.sock_dir().display()));
    let cp = at("+ cp ");
    assert!(bootout < rm && rm < rmdir && rmdir < cp, "{text}");
}

/// T4e (task 030.02, §8 directory already gone): install and uninstall with no socket directory
/// both exit 0 and report nothing left.
#[test]
fn install_and_uninstall_without_a_socket_dir() {
    let env = Env::new();
    let out = env.install(As::User);
    assert_exit(&out, 0);
    assert!(!stderr(&out).contains("left in place"), "{}", stderr(&out));
    let out = env.uninstall();
    assert_exit(&out, 0);
    assert!(!stderr(&out).contains("left in place"), "{}", stderr(&out));
    assert!(fs::symlink_metadata(env.sock_dir()).is_err());
}

/// What G2's `remove_sock_dir` does with one shape at `var/run/<id>`.
#[derive(Clone, Copy, Debug)]
enum SockDirWant {
    /// The path is gone afterwards; no `left in place` line.
    Removed,
    /// Left unchanged, with `left in place: … <reason>` on stderr.
    Left(&'static str),
}

/// An outside directory holding `keep` (the target of a planted symlink).
fn outside_dir(env: &Env) -> PathBuf {
    let outside = env.tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    outside
}

fn mkfifo(path: &Path) {
    let out = Command::new("/usr/bin/mkfifo").arg(path).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

/// The socket directory (0755) with `helper.sock` absent.
fn sock_dir_only(env: &Env) -> PathBuf {
    fs::create_dir_all(env.sock_dir()).unwrap();
    fs::set_permissions(env.sock_dir(), fs::Permissions::from_mode(0o755)).unwrap();
    env.sock_dir().join("helper.sock")
}

/// One G2 row: name, how to plant it, what install and uninstall do with it.
type SockDirShape = (&'static str, fn(&Env), SockDirWant);

/// G2's closed list (task 030.02 F1): one row per shape, each `(name, plant, want)`. The
/// unknown-construct row is a test-defined entry name (`zz-test-defined-entry`).
const SOCK_DIR_SHAPES: &[SockDirShape] = &[
    (
        "absent",
        |env| fs::create_dir_all(env.path("var/run")).unwrap(),
        SockDirWant::Removed,
    ),
    (
        "empty dir",
        |env| {
            sock_dir_only(env);
        },
        SockDirWant::Removed,
    ),
    (
        "helper.sock socket",
        |env| plant_socket(&sock_dir_only(env)),
        SockDirWant::Removed,
    ),
    (
        "helper.sock file",
        |env| fs::write(sock_dir_only(env), b"old").unwrap(),
        SockDirWant::Removed,
    ),
    (
        "helper.sock symlink to an outside file",
        |env| symlink(outside_dir(env).join("keep"), sock_dir_only(env)).unwrap(),
        SockDirWant::Removed,
    ),
    (
        "helper.sock symlink to an outside dir",
        |env| symlink(outside_dir(env), sock_dir_only(env)).unwrap(),
        SockDirWant::Removed,
    ),
    (
        "helper.sock dangling symlink",
        |env| symlink(env.tmp.path().join("missing"), sock_dir_only(env)).unwrap(),
        SockDirWant::Removed,
    ),
    (
        "path a symlink to an outside dir",
        |env| {
            fs::create_dir_all(env.path("var/run")).unwrap();
            symlink(outside_dir(env), env.sock_dir()).unwrap();
        },
        SockDirWant::Removed,
    ),
    (
        "path a dangling symlink",
        |env| {
            fs::create_dir_all(env.path("var/run")).unwrap();
            symlink(env.tmp.path().join("missing"), env.sock_dir()).unwrap();
        },
        SockDirWant::Removed,
    ),
    (
        "path a regular file",
        |env| {
            fs::create_dir_all(env.path("var/run")).unwrap();
            fs::write(env.sock_dir(), b"keep").unwrap();
        },
        SockDirWant::Left("is not a directory"),
    ),
    (
        "path a FIFO",
        |env| {
            fs::create_dir_all(env.path("var/run")).unwrap();
            mkfifo(&env.sock_dir());
        },
        SockDirWant::Left("is not a directory"),
    ),
    (
        "helper.sock a directory",
        |env| {
            let sock = sock_dir_only(env);
            fs::create_dir(&sock).unwrap();
            fs::write(sock.join("keep"), b"keep").unwrap();
        },
        SockDirWant::Left("is not a socket or file"),
    ),
    (
        "helper.sock a FIFO",
        |env| mkfifo(&sock_dir_only(env)),
        SockDirWant::Left("is not a socket or file"),
    ),
    (
        "only a dotfile",
        |env| fs::write(sock_dir_only(env).with_file_name(".hidden"), b"keep").unwrap(),
        SockDirWant::Left("holds more than helper.sock"),
    ),
    (
        "helper.sock and a dotfile",
        |env| {
            let sock = sock_dir_only(env);
            plant_socket(&sock);
            fs::write(sock.with_file_name(".x"), b"keep").unwrap();
        },
        SockDirWant::Left("holds more than helper.sock"),
    ),
    (
        "helper.sock and a test-defined entry",
        |env| {
            let sock = sock_dir_only(env);
            fs::write(&sock, b"old").unwrap();
            fs::write(sock.with_file_name("zz-test-defined-entry"), b"keep").unwrap();
        },
        SockDirWant::Left("holds more than helper.sock"),
    ),
    (
        "an entry named with a newline",
        |env| fs::write(sock_dir_only(env).with_file_name("a\nb"), b"keep").unwrap(),
        SockDirWant::Left("holds more than helper.sock"),
    ),
    (
        "a subdirectory",
        |env| fs::create_dir(sock_dir_only(env).with_file_name("sub")).unwrap(),
        SockDirWant::Left("holds more than helper.sock"),
    ),
];

/// T4h (task 030.02, G2, review r1 F1): every row of [`SOCK_DIR_SHAPES`] over an installed
/// Helper, for install and for uninstall. A removed shape: exit 0, no `left in place`, the path
/// gone. A left shape: `left in place: <path> <reason>`, `var/run` unchanged; install exits 0
/// and installs the Helper, uninstall exits 1 and still removes it. Either way an outside
/// symlink target is unchanged.
#[test]
fn socket_dir_shapes_on_install_and_uninstall() {
    // The 36 (row, op) runs, each in its own `Env`, on 4 worker threads: one by one they take
    // over a minute, all at once they starve this file's timing tests (the 5 s `--version` limit).
    let runs: Vec<_> = SOCK_DIR_SHAPES
        .iter()
        .flat_map(|&(name, plant, want)| {
            ["install", "uninstall"].map(move |op| (name, plant, want, op))
        })
        .collect();
    assert_eq!(runs.len(), 36);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(&(name, plant, want, op)) =
                    runs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    check_sock_dir_shape(name, plant, want, op);
                }
            });
        }
    });
}

/// One row of [`socket_dir_shapes_on_install_and_uninstall`].
fn check_sock_dir_shape(name: &str, plant: fn(&Env), want: SockDirWant, op: &str) {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant(&env);
    let run_before = snapshot(&env.path("var/run"));
    let outside = env.tmp.path().join("outside");
    let outside_before = outside.exists().then(|| snapshot(&outside));
    let out = if op == "install" {
        env.install(As::User)
    } else {
        env.uninstall()
    };
    let err = stderr(&out);
    match want {
        SockDirWant::Removed => {
            assert_exit(&out, 0);
            assert!(!err.contains("left in place"), "{name} {op}: {err}");
            assert!(
                fs::symlink_metadata(env.sock_dir()).is_err(),
                "{name} {op}: path left"
            );
        }
        SockDirWant::Left(reason) => {
            assert_exit(&out, i32::from(op == "uninstall"));
            let line = format!(
                "helper-install: left in place: {}",
                env.sock_dir().display()
            );
            assert!(
                err.lines()
                    .any(|l| l.starts_with(&line) && l.ends_with(reason)),
                "{name} {op}: {err}"
            );
            assert_eq!(snapshot(&env.path("var/run")), run_before, "{name} {op}");
        }
    }
    assert_eq!(
        env.bin().exists() && env.plist().exists(),
        op == "install",
        "{name} {op}: Helper installed?"
    );
    if let Some(before) = outside_before {
        assert_eq!(snapshot(&outside), before, "{name} {op}: outside changed");
    }
}

#[test]
fn uninstall_removes_exactly_its_paths() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_siblings(&env);
    fs::create_dir_all(env.sock_dir()).unwrap();
    plant_socket(&env.sock_dir().join("helper.sock"));
    let mut want = env.snapshot();
    for rel in [
        format!("Library/PrivilegedHelperTools/{ID}.helper"),
        format!("Library/PrivilegedHelperTools/{ID}"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/bin"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/bin/openconnect"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/etc"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/etc/gnutls-config"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/etc/vpnc-script"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/etc/vpnc-wrapper"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/lib"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/lib/liba.1.dylib"),
        format!("Library/PrivilegedHelperTools/{ID}/openconnect/manifest.sha256"),
        format!("Library/LaunchDaemons/{ID}.helper.plist"),
        format!("var/run/{ID}"),
        format!("var/run/{ID}/helper.sock"),
    ] {
        assert!(want.remove(&rel).is_some(), "{rel}");
    }
    env.take_launchctl();
    let out = env.uninstall();
    assert_exit(&out, 0);
    assert_eq!(env.snapshot(), want);
    assert_eq!(
        env.take_launchctl(),
        [print_call(), bootout_call(), print_call()]
    );
}

#[test]
fn uninstall_with_nothing_installed_exits_0() {
    let env = Env::new();
    fs::create_dir_all(env.path("Library/LaunchDaemons")).unwrap();
    fs::create_dir_all(env.path("Library/PrivilegedHelperTools")).unwrap();
    fs::create_dir_all(env.path(&format!("Library/Logs/{ID}"))).unwrap();
    plant_siblings(&env);
    let before = env.snapshot();
    let out = env.uninstall();
    assert_exit(&out, 0);
    assert_eq!(env.snapshot(), before);
    assert_eq!(env.take_launchctl(), [print_call()]);
}

#[test]
fn uninstall_unlinks_a_symlink_at_bin_and_keeps_its_target() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    let outside = env.tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let target = outside.join("true-copy");
    fs::copy("/usr/bin/true", &target).unwrap();
    fs::remove_file(env.bin()).unwrap();
    symlink(&target, env.bin()).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.bin()).is_err());
    assert_eq!(
        fs::read(&target).unwrap(),
        fs::read("/usr/bin/true").unwrap()
    );
}

#[test]
fn uninstall_refuses_a_directory_at_bin() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::remove_file(env.bin()).unwrap();
    fs::create_dir(env.bin()).unwrap();
    fs::write(env.bin().join("keep"), b"keep").unwrap();
    let out = env.uninstall();
    assert_exit(&out, 1);
    assert!(stderr(&out).contains("is not a file"), "{}", stderr(&out));
    assert_eq!(fs::read(env.bin().join("keep")).unwrap(), b"keep");
    assert!(!env.plist().exists(), "the other paths are still removed");
}

#[test]
fn uninstall_unlinks_a_symlink_to_dir_at_plist() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    let outside = env.tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    fs::remove_file(env.plist()).unwrap();
    symlink(&outside, env.plist()).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.plist()).is_err());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
}

#[test]
fn install_replaces_a_symlink_at_bin_without_following() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    let outside = env.tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::remove_file(env.bin()).unwrap();
    symlink(&outside, env.bin()).unwrap();
    assert_exit(&env.install(As::User), 0);
    let meta = fs::symlink_metadata(env.bin()).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        0,
        "nothing moved into the target"
    );
}

#[test]
fn install_refuses_a_directory_at_plist() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::remove_file(env.plist()).unwrap();
    fs::create_dir(env.plist()).unwrap();
    fs::write(env.plist().join("keep"), b"keep").unwrap();
    let out = env.install(As::User);
    assert_exit(&out, 1);
    assert!(stderr(&out).contains("is a directory"), "{}", stderr(&out));
    assert_eq!(fs::read(env.plist().join("keep")).unwrap(), b"keep");
    let mut new = env.plist().into_os_string();
    new.push(".new");
    assert!(!Path::new(&new).exists(), "the temp plist is removed");
}

#[test]
fn uid_bounds_accepted() {
    for uid in ["1", "4294967294"] {
        let env = Env::new();
        assert_exit(&env.install(As::Root(Some(uid))), 0);
        assert_plist(&env, uid);
    }
}

#[test]
fn dry_run_changes_nothing_and_prints_every_write() {
    let env = Env::new();
    let mut args = env.install_args();
    args.push("--dry-run".into());
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
    let before = env.snapshot();
    let out = env.run(&args_ref, As::User, &[]);
    assert_exit(&out, 0);
    assert_eq!(env.snapshot(), before);
    assert_eq!(env.take_launchctl(), [print_call()]);
    let text = stdout(&out);
    let oc = format!(
        "+ /usr/bin/env -i PATH=/usr/bin:/bin {} --install-openconnect {} --test-install-root {}\n",
        env.bin().display(),
        env.bundle.display(),
        env.prefix.display()
    );
    assert!(text.contains(&oc), "{oc}: {text}");
    for path in [env.bin(), env.plist()] {
        assert!(
            text.contains(&format!("+ chmod -N {}.new\n", path.display())),
            "{}: {text}",
            path.display()
        );
    }
    for want in [
        "+ mkdir -p ",
        "+ cp ",
        "+ plutil -create xml1 ",
        "+ plutil -lint ",
        "+ chmod 0755 ",
        "+ chmod 0644 ",
        "+ chmod -N ",
        "+ mv -f ",
        "+ launchctl bootstrap system ",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    assert!(
        text.lines().filter(|l| !l.starts_with("+ ")).count() <= 1,
        "{text}"
    );

    assert_exit(&env.install(As::User), 0);
    let installed = env.snapshot();
    env.take_launchctl();
    let mut args = env.uninstall_args();
    args.push("--dry-run".into());
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = env.run(&args_ref, As::User, &[]);
    assert_exit(&out, 0);
    assert_eq!(env.snapshot(), installed);
    assert_eq!(env.take_launchctl(), [print_call()]);
    let text = stdout(&out);
    assert!(
        text.contains(&format!("+ launchctl bootout system/{}", label())),
        "{text}"
    );
    assert!(
        text.contains(&format!("+ rm -f {}", env.bin().display())),
        "{text}"
    );
    assert!(
        text.contains(&format!("+ rm -f {}", env.plist().display())),
        "{text}"
    );
    // T53 (task 031): the copy is removed, then its empty `<id>/`.
    for want in [
        format!("+ rm -rf {}\n", env.copy().display()),
        format!("+ rmdir {}\n", env.oc_root().display()),
    ] {
        assert!(text.contains(&want), "{want}: {text}");
    }
}

/// Every refused input: exit 2, its reason on stderr, no change and no `launchctl` or `chown`.
#[test]
#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "one table row per refused input; short names keep each row on one line"
)]
fn refused_inputs_exit_2_and_change_nothing() {
    let env = Env::new();
    fs::create_dir_all(env.path("Library/LaunchDaemons")).unwrap();
    fs::write(env.path("Library/LaunchDaemons/com.other.plist"), b"other").unwrap();
    let t = env.tmp.path();
    let link_prefix = t.join("link-prefix");
    symlink(&env.prefix, &link_prefix).unwrap();
    let spaced = t.join("a b");
    fs::create_dir(&spaced).unwrap();
    fs::create_dir(t.join("a")).unwrap();
    let bin_dir = t.join("bin-dir");
    fs::create_dir(&bin_dir).unwrap();
    let bin_link = t.join("bin-link");
    symlink(&env.helper, &bin_link).unwrap();
    let oc_link = t.join("oc-link");
    symlink(&env.bundle, &oc_link).unwrap();
    let bin_noexec = t.join("bin-noexec");
    fs::copy(&env.helper, &bin_noexec).unwrap();
    fs::set_permissions(&bin_noexec, fs::Permissions::from_mode(0o644)).unwrap();

    let p = env.prefix.to_str().unwrap().to_owned();
    let h = env.helper.to_str().unwrap().to_owned();
    let s = |x: &Path| x.to_str().unwrap().to_owned();
    let o = env.bundle.to_str().unwrap().to_owned();
    let install = |prefix: &str, bin: &str| -> Vec<String> {
        [
            "install",
            "--bundle-id",
            ID,
            "--helper-bin",
            bin,
            "--openconnect-dir",
            &o,
            "--prefix",
            prefix,
        ]
        .map(str::to_owned)
        .to_vec()
    };
    let with_id = |id: &str| -> Vec<String> {
        [
            "install",
            "--bundle-id",
            id,
            "--helper-bin",
            &h,
            "--openconnect-dir",
            &o,
            "--prefix",
            &p,
        ]
        .map(str::to_owned)
        .to_vec()
    };
    let v = |a: &[&str]| -> Vec<String> { a.iter().map(|x| (*x).to_owned()).collect() };

    let user = As::User;
    let cases: Vec<(&str, Vec<String>, As<'_>, &str)> = vec![
        ("no subcommand", vec![], user, "missing subcommand"),
        (
            "unknown subcommand",
            v(&["reinstall", "--bundle-id", ID]),
            user,
            "unknown subcommand",
        ),
        (
            "unknown option",
            {
                let mut a = install(&p, &h);
                a.push("--force".into());
                a
            },
            user,
            "unknown option: --force",
        ),
        (
            "--helper-bin on uninstall",
            v(&[
                "uninstall",
                "--bundle-id",
                ID,
                "--helper-bin",
                &h,
                "--prefix",
                &p,
            ]),
            user,
            "unknown option for uninstall",
        ),
        (
            "repeated --prefix",
            {
                let mut a = install(&p, &h);
                a.extend(["--prefix".to_owned(), p.clone()]);
                a
            },
            user,
            "repeated option",
        ),
        (
            "--prefix missing value",
            v(&["install", "--bundle-id", ID, "--helper-bin", &h, "--prefix"]),
            user,
            "missing value for --prefix",
        ),
        (
            "missing --bundle-id",
            v(&["install", "--helper-bin", &h, "--prefix", &p]),
            user,
            "missing option: --bundle-id",
        ),
        (
            "missing --helper-bin",
            v(&["install", "--bundle-id", ID, "--prefix", &p]),
            user,
            "missing option: --helper-bin",
        ),
        (
            "relative prefix",
            install("x", &h),
            user,
            "invalid --prefix",
        ),
        ("prefix ../x", install("../x", &h), user, "invalid --prefix"),
        (
            "prefix with ..",
            install(&format!("{}/a/../b", s(t)), &h),
            user,
            "invalid --prefix",
        ),
        ("prefix /", install("/", &h), user, "invalid --prefix"),
        (
            "prefix trailing /",
            install(&format!("{p}/"), &h),
            user,
            "invalid --prefix",
        ),
        (
            "prefix //",
            install(&format!("{}//root", s(t)), &h),
            user,
            "invalid --prefix",
        ),
        (
            "prefix symlink",
            install(&s(&link_prefix), &h),
            user,
            "is not an existing directory",
        ),
        (
            "prefix absent",
            install(&s(&t.join("absent")), &h),
            user,
            "is not an existing directory",
        ),
        (
            "prefix with a space",
            install(&s(&spaced), &h),
            user,
            "invalid --prefix",
        ),
        ("empty bundle id", with_id(""), user, "invalid --bundle-id"),
        ("bundle id /", with_id("/"), user, "invalid --bundle-id"),
        (
            "bundle id a/b",
            with_id("dev.a/b"),
            user,
            "invalid --bundle-id",
        ),
        ("bundle id ..", with_id(".."), user, "invalid --bundle-id"),
        (
            "bundle id one component",
            with_id("dev"),
            user,
            "invalid --bundle-id",
        ),
        (
            "bundle id upper case",
            with_id("Dev.X"),
            user,
            "invalid --bundle-id",
        ),
        (
            "bundle id empty component",
            with_id("dev..x"),
            user,
            "invalid --bundle-id",
        ),
        (
            "helper-bin relative",
            install(&p, "helper"),
            user,
            "invalid --helper-bin",
        ),
        (
            "helper-bin missing",
            install(&p, &s(&t.join("absent-bin"))),
            user,
            "is not an executable regular file",
        ),
        (
            "helper-bin dir",
            install(&p, &s(&bin_dir)),
            user,
            "is not an executable regular file",
        ),
        (
            "helper-bin symlink",
            install(&p, &s(&bin_link)),
            user,
            "is not an executable regular file",
        ),
        (
            "helper-bin not executable",
            install(&p, &s(&bin_noexec)),
            user,
            "is not an executable regular file",
        ),
        (
            "root without SUDO_UID",
            install(&p, &h),
            As::Root(None),
            "without SUDO_UID",
        ),
        (
            "SUDO_UID empty",
            install(&p, &h),
            As::Root(Some("")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID 0",
            install(&p, &h),
            As::Root(Some("0")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID -1",
            install(&p, &h),
            As::Root(Some("-1")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID abc",
            install(&p, &h),
            As::Root(Some("abc")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID with a space",
            install(&p, &h),
            As::Root(Some("1 2")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID leading zero",
            install(&p, &h),
            As::Root(Some("01")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID (uid_t)-1",
            install(&p, &h),
            As::Root(Some("4294967295")),
            "invalid SUDO_UID",
        ),
        (
            "SUDO_UID too large",
            install(&p, &h),
            As::Root(Some("4294967296")),
            "invalid SUDO_UID",
        ),
        (
            "user without --prefix",
            v(&[
                "install",
                "--bundle-id",
                ID,
                "--helper-bin",
                &h,
                "--openconnect-dir",
                &o,
            ]),
            user,
            "run it with sudo",
        ),
        // T50 / T54 (task 031): --openconnect-dir refusals and the removed --test-version-wait.
        (
            "--openconnect-dir missing",
            v(&[
                "install",
                "--bundle-id",
                ID,
                "--helper-bin",
                &h,
                "--prefix",
                &p,
            ]),
            user,
            "missing option: --openconnect-dir",
        ),
        (
            "--openconnect-dir relative",
            {
                let mut a = install(&p, &h);
                let i = a.iter().position(|x| x == "--openconnect-dir").unwrap();
                a[i + 1] = "rel/bundle".into();
                a
            },
            user,
            "invalid --openconnect-dir",
        ),
        (
            "--openconnect-dir a symlink",
            {
                let mut a = install(&p, &h);
                let i = a.iter().position(|x| x == "--openconnect-dir").unwrap();
                a[i + 1] = s(&oc_link);
                a
            },
            user,
            "invalid --openconnect-dir",
        ),
        (
            "--openconnect-dir missing dir",
            {
                let mut a = install(&p, &h);
                let i = a.iter().position(|x| x == "--openconnect-dir").unwrap();
                a[i + 1] = s(&t.join("no-such-bundle"));
                a
            },
            user,
            "invalid --openconnect-dir",
        ),
        (
            "--openconnect-dir a file",
            {
                let mut a = install(&p, &h);
                let i = a.iter().position(|x| x == "--openconnect-dir").unwrap();
                a[i + 1] = s(&bin_noexec);
                a
            },
            user,
            "invalid --openconnect-dir",
        ),
        (
            "--openconnect-dir on uninstall",
            v(&[
                "uninstall",
                "--bundle-id",
                ID,
                "--prefix",
                &p,
                "--openconnect-dir",
                &o,
            ]),
            user,
            "unknown option for uninstall: --openconnect-dir",
        ),
        (
            "repeated --openconnect-dir",
            {
                let mut a = install(&p, &h);
                a.extend(["--openconnect-dir".to_owned(), o.clone()]);
                a
            },
            user,
            "repeated option: --openconnect-dir",
        ),
        (
            "--test-version-wait is gone",
            {
                let mut a = install(&p, &h);
                a.extend(["--test-version-wait".to_owned(), "60".to_owned()]);
                a
            },
            user,
            "unknown option: --test-version-wait",
        ),
        (
            "user uninstall without --prefix",
            v(&["uninstall", "--bundle-id", ID]),
            user,
            "run it with sudo",
        ),
    ];
    let before = env.snapshot();
    for (name, args, who, want) in cases {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = env.run(&args, who, &[]);
        assert_eq!(out.status.code(), Some(2), "{name}: {}", stderr(&out));
        assert!(stderr(&out).contains(want), "{name}: {}", stderr(&out));
        assert_eq!(env.snapshot(), before, "{name}: the tree changed");
        assert!(
            env.take_launchctl().is_empty(),
            "{name}: launchctl was called"
        );
        assert!(env.take_chown().is_empty(), "{name}: chown was called");
    }
}

/// T52 (task 031): the pre-031 flat copies are removed by install and by uninstall (a file or a
/// symlink, its target kept); a directory there is left in place with exit 1.
#[test]
fn legacy_flat_copies_are_removed() {
    let target_dir = tempfile::tempdir().unwrap();
    let target = target_dir.path().join("keep");
    fs::write(&target, b"keep").unwrap();
    let plant = |env: &Env| {
        fs::create_dir_all(env.path("Library/PrivilegedHelperTools")).unwrap();
        fs::write(env.legacy("openconnect"), b"old").unwrap();
        fs::write(env.legacy("vpnc-script"), b"old").unwrap();
        symlink(&target, env.legacy("vpnc-wrapper")).unwrap();
    };
    let env = Env::new();
    plant(&env);
    assert_exit(&env.install(As::User), 0);
    for n in ["openconnect", "vpnc-script", "vpnc-wrapper"] {
        assert!(fs::symlink_metadata(env.legacy(n)).is_err(), "{n}");
    }
    assert_eq!(fs::read(&target).unwrap(), b"keep");

    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant(&env);
    assert_exit(&env.uninstall(), 0);
    for n in ["openconnect", "vpnc-script", "vpnc-wrapper"] {
        assert!(fs::symlink_metadata(env.legacy(n)).is_err(), "{n}");
    }
    assert_eq!(fs::read(&target).unwrap(), b"keep");

    let env = Env::new();
    fs::create_dir_all(env.legacy("openconnect")).unwrap();
    let out = env.install(As::User);
    assert_exit(&out, 1);
    assert!(env.legacy("openconnect").is_dir());
    assert!(!env.state().exists(), "not bootstrapped");
}

/// T53 (task 031): uninstall removes `<id>/openconnect`, a leftover `.new` and `.old`, then the
/// empty `<id>/`; `<id>/` a symlink is unlinked with its target kept; `<id>/` holding anything
/// else is left in place (exit 1).
#[test]
fn uninstall_removes_the_copy_dir() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::create_dir(env.oc_root().join("openconnect.new")).unwrap();
    fs::write(env.oc_root().join("openconnect.old"), b"x").unwrap();
    let target_dir = tempfile::tempdir().unwrap();
    let target = target_dir.path().join("keep");
    fs::write(&target, b"keep").unwrap();
    symlink(&target, env.copy().join("lib/link.dylib")).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.oc_root()).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"keep");

    let env = Env::new();
    fs::create_dir_all(env.path("Library/PrivilegedHelperTools")).unwrap();
    let elsewhere = env.tmp.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("keep"), b"keep").unwrap();
    symlink(&elsewhere, env.oc_root()).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.oc_root()).is_err());
    assert_eq!(fs::read(elsewhere.join("keep")).unwrap(), b"keep");

    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::write(env.oc_root().join("other"), b"other").unwrap();
    let out = env.uninstall();
    assert_exit(&out, 1);
    assert!(stderr(&out).contains("left in place"), "{}", stderr(&out));
    assert!(!env.copy().exists());
    assert_eq!(fs::read(env.oc_root().join("other")).unwrap(), b"other");
    assert!(!env.bin().exists());
}

/// T40c / T51 (task 031): install runs the installed Helper's `--install-openconnect` with an
/// `env -i PATH=/usr/bin:/bin` environment after the Helper copy and before `launchctl
/// bootstrap`; its failure exits 1 and nothing is bootstrapped.
#[test]
fn install_calls_helper_install_openconnect() {
    let env = Env::new();
    let log = env.tmp.path().join("helper-stub.log");
    let stub = format!(
        "#!/bin/bash\nprintf '%s\\n' \"$*\" > '{0}'\n/usr/bin/env >> '{0}'\n[ -e '{1}' ] && echo bootstrapped-before >> '{0}'\nexit ${{STUB_HELPER_EXIT:-0}}\n",
        log.display(),
        env.state().display()
    );
    write_exec(&env.helper, stub.as_bytes());
    assert_exit(&env.install(As::User), 0);
    let text = fs::read_to_string(&log).unwrap();
    let mut lines = text.lines();
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "--install-openconnect {} --test-install-root {}",
            env.bundle.display(),
            env.prefix.display()
        )
    );
    let rest: Vec<&str> = lines.collect();
    assert!(rest.contains(&"PATH=/usr/bin:/bin"), "{text}");
    for l in &rest {
        let name = l.split('=').next().unwrap();
        assert!(
            matches!(name, "PATH" | "PWD" | "SHLVL" | "_" | "OLDPWD"),
            "{l}: {text}"
        );
    }
    assert!(env.state().exists(), "bootstrapped after");

    let env = Env::new();
    let stub = "#!/bin/bash\necho 'helper: source layout refused' >&2\nexit 1\n";
    write_exec(&env.helper, stub.as_bytes());
    env.take_launchctl();
    let out = env.install(As::User);
    assert_exit(&out, 1);
    assert!(
        stderr(&out).contains("--install-openconnect failed"),
        "{}",
        stderr(&out)
    );
    assert!(!env.state().exists(), "not bootstrapped");
    assert!(
        !env.take_launchctl()
            .iter()
            .any(|c| c.starts_with("bootstrap")),
        "no bootstrap"
    );
}

/// `make helper-install` builds only the Helper (no app bundle), bundles openconnect (task 031)
/// and runs the script under sudo with `--openconnect-dir`.
#[test]
fn make_helper_install_builds_only_the_helper() {
    let out = Command::new("make")
        .args(["-n", "helper-install"])
        .current_dir(repo())
        .env_remove("MAKEFLAGS")
        .env_remove("MFLAGS")
        .env_remove("MAKELEVEL")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("cargo build --release --locked -p helper\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "sudo bash packaging/helper-install.sh install --bundle-id \"$id\" --helper-bin "
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "bash packaging/bundle-openconnect.sh --out target/release/openconnect-bundle"
        ),
        "{text}"
    );
    assert!(
        text.contains("/target/release/openconnect-bundle\"\n"),
        "{text}"
    );
    for absent in [
        "packaging/bundle.sh",
        "codesign",
        "make bundle\n",
        "make -s bundle\n",
    ] {
        assert!(!text.contains(absent), "{absent}: {text}");
    }
}

#[test]
fn bundle_id_script_prints_the_compiled_bundle_id() {
    let out = Command::new("bash")
        .arg(repo().join("packaging/bundle-id.sh"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("{ID}\n"));
}

/// Adds one ACL entry (`chmod +a`) to `path` (owned by the test user).
fn add_acl(path: &Path, entry: &str) {
    let ok = Command::new("/bin/chmod")
        .args(["+a", entry])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "chmod +a {entry:?} {}", path.display());
}

fn acl_entries(path: &Path) -> usize {
    exacl::getfacl(path, exacl::AclOption::SYMLINK_ACL)
        .unwrap()
        .len()
}

/// Inheritable on files and directories, granting a non-owner write and add/remove.
const INHERITED_WRITE: &str =
    "everyone allow write,append,add_file,delete_child,file_inherit,directory_inherit";

type AclPlant = fn(&Env);

/// F1 (round 2): no path install writes carries an ACL entry, whichever ACL the tree had before:
/// inheritable ACLs on the existing parents, on the dir above a parent install creates, on the
/// bundled sources, or on the copy of an earlier install. Existing parents are left as they
/// were.
#[test]
fn install_leaves_no_acl_on_any_path_it_writes() {
    let parents = |env: &Env| {
        [
            "Library/PrivilegedHelperTools",
            "Library/LaunchDaemons",
            "Library/Logs",
        ]
        .map(|rel| env.path(rel))
    };
    let rows: [(&str, AclPlant, bool); 4] = [
        (
            "inheritable ACL on the three existing parents",
            |env| {
                for rel in [
                    "Library/PrivilegedHelperTools",
                    "Library/LaunchDaemons",
                    "Library/Logs",
                ] {
                    let d = env.path(rel);
                    fs::create_dir_all(&d).unwrap();
                    add_acl(&d, INHERITED_WRITE);
                }
            },
            true,
        ),
        (
            "inheritable ACL on <P>/Library; install creates the parents",
            |env| {
                let d = env.path("Library");
                fs::create_dir(&d).unwrap();
                add_acl(&d, INHERITED_WRITE);
            },
            false,
        ),
        (
            "ACL on the bundled sources",
            |env| {
                add_acl(&env.bundle.join("bin/openconnect"), "everyone allow write");
                add_acl(&env.bundle.join("etc/vpnc-script"), "everyone allow write");
            },
            false,
        ),
        (
            "ACL on the copy of an earlier install",
            |env| {
                assert_exit(&env.install(As::User), 0);
                for p in [
                    env.bin(),
                    env.oc_bin(),
                    env.oc_script(),
                    env.oc_wrapper(),
                    env.plist(),
                ] {
                    add_acl(&p, "everyone allow write");
                }
                add_acl(&env.path(&format!("Library/Logs/{ID}")), INHERITED_WRITE);
            },
            false,
        ),
    ];
    for (name, plant, parents_keep_acl) in rows {
        let env = Env::new();
        plant(&env);
        assert_exit(&env.install(As::User), 0);
        assert_installed_tree(&env);
        for p in [
            env.bin(),
            env.oc_root(),
            env.copy(),
            env.oc_bin(),
            env.oc_script(),
            env.oc_wrapper(),
            env.copy().join("manifest.sha256"),
            env.plist(),
            env.path(&format!("Library/Logs/{ID}")),
        ] {
            assert_eq!(acl_entries(&p), 0, "{name}: {}", p.display());
        }
        for d in parents(&env) {
            assert_eq!(
                acl_entries(&d) > 0,
                parents_keep_acl,
                "{name}: {}",
                d.display()
            );
        }
    }
}

/// Task 032: the uninstall's kill-switch steps against stub `<prefix>/sbin/pfctl` and
/// `<prefix>/usr/sbin/sysctl` that log into the `launchctl` stub's log.
const PFCTL_STUB: &str = "#!/bin/bash\nprintf 'pfctl %s\\n' \"$*\" >> \"$STUB_LOG\"\n";
const SYSCTL_STUB: &str = "#!/bin/bash\nprintf 'sysctl %s\\n' \"$*\" >> \"$STUB_LOG\"\nprintf '%s\\n' \"${STUB_BOOT:-}\"\n";
const BOOT: &str = "0d4a3c4e-8b1f-4c2a-9e3d-5f6a7b8c9d0e";

fn plant_pf_stubs(env: &Env) {
    for (rel, body) in [("sbin/pfctl", PFCTL_STUB), ("usr/sbin/sysctl", SYSCTL_STUB)] {
        let p = env.path(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        write_exec(&p, body.as_bytes());
    }
}

fn ks_dir(env: &Env) -> PathBuf {
    env.path(&format!("Library/Application Support/{ID}"))
}

fn plant_state(env: &Env, token: &str, boot: Option<&str>) {
    fs::create_dir_all(ks_dir(env)).unwrap();
    let mut text = format!(
        "schema_version = 1\nactive = true\nprofile_id = \"\"\nhost = \"\"\ngateways = []\nport = 0\nallow_lan = false\n{token}\n"
    );
    if let Some(b) = boot {
        text.push_str("boot_id = \"");
        text.push_str(b);
        text.push_str("\"\n");
    }
    fs::write(ks_dir(env).join("killswitch.toml"), text).unwrap();
}

fn flush_call() -> String {
    format!("pfctl -a com.apple/250.{ID} -F rules")
}

/// The real Mac's form of [`BOOT`]: `kern.bootsessionuuid` prints upper-case hex.
const BOOT_UPPER: &str = "0D4A3C4E-8B1F-4C2A-9E3D-5F6A7B8C9D0E";

/// T30 (AC8, F1; sec F3 / review F1): bootout comes before the flush; a same-boot token is
/// released whatever the case of either side (the Helper writes the file lower-case, macOS
/// prints upper-case); the state file and its empty directory are gone.
#[test]
fn uninstall_flushes_anchor_and_deletes_state() {
    let rows: [(&str, &str); 4] = [
        (BOOT, BOOT_UPPER),
        (BOOT, BOOT),
        (BOOT, "0d4A3c4E-8b1F-4c2A-9e3D-5f6A7b8C9d0E"),
        (BOOT_UPPER, BOOT_UPPER),
    ];
    // One install: the first row checks bootout → flush; later rows rerun the uninstall on
    // the same prefix (the job is gone, so only the kill-switch steps differ).
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_pf_stubs(&env);
    for (i, (file_boot, sysctl_out)) in rows.into_iter().enumerate() {
        plant_state(&env, "token = \"123\"", Some(file_boot));
        env.take_launchctl();
        let out = env.run(
            &env.uninstall_args()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            As::User,
            &[("STUB_BOOT", sysctl_out)],
        );
        assert_exit(&out, 0);
        let log = env.take_launchctl();
        let flush = log.iter().position(|l| *l == flush_call()).unwrap();
        if i == 0 {
            let bootout = log.iter().position(|l| *l == bootout_call()).unwrap();
            assert!(bootout < flush, "{sysctl_out}: {log:?}");
        }
        assert!(
            log.contains(&"pfctl -X 123".to_owned()),
            "{file_boot} / {sysctl_out}: {log:?}"
        );
        assert!(
            log.contains(&"sysctl -n kern.bootsessionuuid".to_owned()),
            "{log:?}"
        );
        assert!(!stderr(&out).contains("stale_token"), "{sysctl_out}");
        assert!(!ks_dir(&env).exists());
    }
}

/// T30 (F9; sec F3): no `-X` (and `stale_token`) for another boot (either case), a missing,
/// empty or malformed `boot_id`, a sysctl output that is empty or not exactly one UUID, a token
/// that is not 1–20 digits or a missing token; a directory holding another file is kept.
#[test]
fn uninstall_releases_only_a_well_formed_token() {
    let rows: [(&str, Option<&str>, &str); 13] = [
        (
            "token = \"123\"",
            Some("11111111-2222-4333-8444-555555555555"),
            BOOT,
        ),
        (
            "token = \"123\"",
            Some("11111111-2222-4333-8444-555555555555"),
            BOOT_UPPER,
        ),
        ("token = \"123\"", None, BOOT),
        ("token = \"123\"", Some(""), BOOT),
        ("token = \"123\"", Some("not-a-uuid"), BOOT),
        ("token = \"123\"", Some(&BOOT[..35]), BOOT),
        ("token = \"123\"", Some(BOOT), ""),
        ("token = \"123\"", Some(BOOT), "not-a-uuid"),
        (
            "token = \"123\"",
            Some(BOOT),
            "0D4A3C4E-8B1F-4C2A-9E3D-5F6A7B8C9D0E x",
        ),
        (
            "token = \"123\"",
            Some(BOOT),
            "0D4A3C4E8B1F4C2A9E3D5F6A7B8C9D0E",
        ),
        ("token = \"1;2\"", Some(BOOT), BOOT),
        ("x = 1", Some(BOOT), BOOT),
        ("token = \"123\"\ntoken = \"456\"", Some(BOOT), BOOT),
    ];
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_pf_stubs(&env);
    for (token, boot, current) in rows {
        plant_state(&env, token, boot);
        fs::write(ks_dir(&env).join("helper.toml"), "keep").unwrap();
        env.take_launchctl();
        let out = env.run(
            &env.uninstall_args()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            As::User,
            &[("STUB_BOOT", current)],
        );
        assert_exit(&out, 0);
        let log = env.take_launchctl();
        let row = format!("{token} / {boot:?} / {current}");
        assert!(log.contains(&flush_call()), "{row}: {log:?}");
        assert!(
            !log.iter().any(|l| l.starts_with("pfctl -X")),
            "{row}: {log:?}"
        );
        assert!(stderr(&out).contains("stale_token"), "{row}");
        assert!(!ks_dir(&env).join("killswitch.toml").exists(), "{row}");
        assert_eq!(fs::read(ks_dir(&env).join("helper.toml")).unwrap(), b"keep");
    }
}

/// T30 (F1): a bootout that leaves the job loaded exits 1 and runs no pfctl.
#[test]
fn uninstall_with_a_failed_bootout_runs_no_pfctl() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_pf_stubs(&env);
    plant_state(&env, "token = \"123\"", Some(BOOT));
    env.take_launchctl();
    let out = env.run(
        &env.uninstall_args()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        As::User,
        &[("STUB_BOOT", BOOT), ("STUB_STICKY", "1")],
    );
    assert_exit(&out, 1);
    let log = env.take_launchctl();
    assert!(!log.iter().any(|l| l.starts_with("pfctl")), "{log:?}");
    assert!(ks_dir(&env).join("killswitch.toml").exists());
}

/// T30: `--dry-run` prints the kill-switch commands and changes nothing.
#[test]
fn uninstall_dry_run_prints_kill_switch_steps() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_pf_stubs(&env);
    plant_state(&env, "token = \"123\"", Some(BOOT));
    env.take_launchctl();
    let before = env.snapshot();
    let mut args = env.uninstall_args();
    args.push("--dry-run".into());
    let out = env.run(
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
        As::User,
        &[("STUB_BOOT", BOOT)],
    );
    assert_exit(&out, 0);
    assert_eq!(env.snapshot(), before);
    let printed = stdout(&out);
    assert!(
        printed.contains(&format!("-a com.apple/250.{ID} -F rules")),
        "{printed}"
    );
    assert!(printed.contains("-X 123"), "{printed}");
    assert!(printed.contains("killswitch.toml"), "{printed}");
    assert!(!env.take_launchctl().iter().any(|l| l.starts_with("pfctl")));
}

// ---- Task 029: `--allowed-uid`, app source paths, the bundled wrappers ----

/// Runs the script with `args` + `extra` as `who`.
fn run_with(env: &Env, mut args: Vec<String>, extra: &[&str], who: As<'_>) -> Output {
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    env.run(&args, who, &[])
}

/// SC-allowed-uid-plist (AC 3): as root, `--allowed-uid` is the plist's uid, with no `SUDO_UID`
/// and over a different `SUDO_UID`.
#[test]
fn allowed_uid_is_the_plist_uid_as_root() {
    let uid = my_uid().to_string();
    let env = Env::new();
    let out = run_with(
        &env,
        env.install_args(),
        &["--allowed-uid", &uid],
        As::Root(None),
    );
    assert_exit(&out, 0);
    assert_plist(&env, &uid);
    let env = Env::new();
    let out = run_with(
        &env,
        env.install_args(),
        &["--allowed-uid", "501"],
        As::Root(Some("7")),
    );
    assert_exit(&out, 0);
    assert_plist(&env, "501");
    // As the user, --allowed-uid equal to the caller's uid passes.
    let env = Env::new();
    assert_exit(
        &run_with(&env, env.install_args(), &["--allowed-uid", &uid], As::User),
        0,
    );
    assert_plist(&env, &uid);
}

/// Name, base args, extra args, who, expected stderr text.
type UidCase<'a> = (&'a str, Vec<String>, &'a [&'a str], As<'a>, &'a str);

/// SC-allowed-uid-refused (D6): each refused `--allowed-uid` exits 2 with nothing changed.
#[test]
fn allowed_uid_refused_shapes() {
    let env = Env::new();
    let other = (my_uid() + 1).to_string();
    let cases: Vec<UidCase<'_>> = vec![
        (
            "zero",
            env.install_args(),
            &["--allowed-uid", "0"],
            As::Root(None),
            "invalid --allowed-uid",
        ),
        (
            "max",
            env.install_args(),
            &["--allowed-uid", "4294967295"],
            As::Root(None),
            "invalid --allowed-uid",
        ),
        (
            "non-numeric",
            env.install_args(),
            &["--allowed-uid", "12a"],
            As::Root(None),
            "invalid --allowed-uid",
        ),
        (
            "empty",
            env.install_args(),
            &["--allowed-uid", ""],
            As::Root(None),
            "invalid --allowed-uid",
        ),
        (
            "leading zero",
            env.install_args(),
            &["--allowed-uid", "0501"],
            As::Root(None),
            "invalid --allowed-uid",
        ),
        (
            "missing value",
            env.install_args(),
            &["--allowed-uid"],
            As::Root(None),
            "missing value",
        ),
        (
            "repeated",
            env.install_args(),
            &["--allowed-uid", "501", "--allowed-uid", "501"],
            As::Root(None),
            "repeated option: --allowed-uid",
        ),
        (
            "on uninstall",
            env.uninstall_args(),
            &["--allowed-uid", "501"],
            As::Root(None),
            "unknown option for uninstall: --allowed-uid",
        ),
    ];
    let before = env.snapshot();
    let mut all = cases;
    let other_args = env.install_args();
    all.push((
        "user, another uid",
        other_args,
        &[],
        As::User,
        "not your uid",
    ));
    for (name, args, extra, who, want) in all {
        let extra: Vec<&str> = if name == "user, another uid" {
            vec!["--allowed-uid", other.as_str()]
        } else {
            extra.to_vec()
        };
        let out = run_with(&env, args, &extra, who);
        assert_eq!(out.status.code(), Some(2), "{name}: {}", stderr(&out));
        assert!(stderr(&out).contains(want), "{name}: {}", stderr(&out));
        assert_eq!(env.snapshot(), before, "{name}: the tree changed");
        assert!(
            env.take_launchctl().is_empty(),
            "{name}: launchctl was called"
        );
    }
}

/// Copies the Env's Helper and openconnect tree under `dir` (an app-like path).
fn sources_under(env: &Env, dir: &Path) -> (PathBuf, PathBuf) {
    fs::create_dir_all(dir).unwrap();
    let helper = dir.join("helper");
    fs::copy(&env.helper, &helper).unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
    let oc = dir.join("openconnect");
    let st = Command::new("/bin/cp")
        .arg("-Rp")
        .arg(&env.bundle)
        .arg(&oc)
        .status()
        .unwrap();
    assert!(st.success());
    (helper, oc)
}

/// SC-src-path-quoting (§8): app source paths with a space, quotes, `$(…)` and `\` install;
/// a newline, `..`, a relative path and `/` are refused.
#[test]
fn app_source_paths_with_special_characters() {
    for name in ["OpenConnect UI.app", "A B'\"$(touch pwned)\\x.app"] {
        let env = Env::new();
        let (helper, oc) = sources_under(&env, &env.tmp.path().join(name).join("Contents"));
        let args: Vec<String> = [
            "install",
            "--bundle-id",
            ID,
            "--helper-bin",
            helper.to_str().unwrap(),
            "--openconnect-dir",
            oc.to_str().unwrap(),
            "--prefix",
            env.prefix.to_str().unwrap(),
        ]
        .map(str::to_owned)
        .to_vec();
        let out = run_with(&env, args, &[], As::User);
        assert_exit(&out, 0);
        assert_eq!(fs::read(env.bin()).unwrap(), fs::read(&helper).unwrap());
        assert!(env.oc_bin().is_file(), "{name}");
        assert!(!env.tmp.path().join("pwned").exists());
        assert!(!Path::new("pwned").exists());
    }
    let env = Env::new();
    let before = env.snapshot();
    let h = env.helper.to_str().unwrap().to_owned();
    let o = env.bundle.to_str().unwrap().to_owned();
    for (what, bin, dir) in [
        ("newline in bin", format!("{h}\nx"), o.clone()),
        ("tab in dir", h.clone(), format!("{o}\tx")),
        ("dot-dot bin", format!("{h}/../helper"), o.clone()),
        ("relative dir", h.clone(), "bundle".to_owned()),
        ("root dir", h.clone(), "/".to_owned()),
        ("trailing slash dir", h.clone(), format!("{o}/")),
        ("901-byte dir", h.clone(), format!("/{}", "a".repeat(900))),
    ] {
        let args: Vec<String> = [
            "install",
            "--bundle-id",
            ID,
            "--helper-bin",
            &bin,
            "--openconnect-dir",
            &dir,
            "--prefix",
            env.prefix.to_str().unwrap(),
        ]
        .map(str::to_owned)
        .to_vec();
        let out = run_with(&env, args, &[], As::User);
        assert_eq!(out.status.code(), Some(2), "{what}: {}", stderr(&out));
        assert!(
            stderr(&out).contains("invalid --"),
            "{what}: {}",
            stderr(&out)
        );
        assert_eq!(env.snapshot(), before, "{what}");
    }
}

/// SC-update-replaces (AC 4): a second install with another Helper and another openconnect
/// tree replaces both; the job is booted out before and bootstrapped after.
#[test]
fn update_replaces_helper_and_copy() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    let old_bin = fs::read(env.bin()).unwrap();
    // Helper B: the same program, signed again with another identifier (other bytes).
    let st = Command::new("codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--identifier",
            "dev.test.helper-b",
        ])
        .arg(&env.helper)
        .status()
        .unwrap();
    assert!(st.success());
    assert_ne!(fs::read(&env.helper).unwrap(), old_bin);
    // Tree B: another openconnect and another library.
    write_exec(
        &env.bundle.join("bin/openconnect"),
        b"#!/bin/bash\nprintf 'OpenConnect version v9.22\\n'\n",
    );
    fs::remove_file(env.bundle.join("lib/liba.1.dylib")).unwrap();
    fs::write(env.bundle.join("lib/libb.1.dylib"), b"libb").unwrap();
    fs::set_permissions(
        env.bundle.join("lib/libb.1.dylib"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    env.take_launchctl();
    assert_exit(&env.install(As::User), 0);
    assert_eq!(fs::read(env.bin()).unwrap(), fs::read(&env.helper).unwrap());
    assert_eq!(
        fs::read(env.oc_bin()).unwrap(),
        fs::read(env.bundle.join("bin/openconnect")).unwrap()
    );
    assert!(!env.copy().join("lib/liba.1.dylib").exists());
    assert_eq!(
        fs::read(env.copy().join("lib/libb.1.dylib")).unwrap(),
        b"libb"
    );
    let manifest = fs::read_to_string(env.copy().join("manifest.sha256")).unwrap();
    assert!(manifest.contains("lib/libb.1.dylib"), "{manifest}");
    assert!(!manifest.contains("liba"), "{manifest}");
    let calls = env.take_launchctl();
    assert_eq!(calls[1], bootout_call());
    assert_eq!(calls.last().unwrap(), &bootstrap_call(&env));
}

/// SC-uninstall-leaves-nothing (AC 5): after install + uninstall no plist, Helper, copy
/// directory, socket directory or kill-switch state is left, and the job is not loaded.
#[test]
fn uninstall_leaves_nothing_behind() {
    let env = Env::new();
    let uid = my_uid().to_string();
    assert_exit(
        &run_with(&env, env.install_args(), &["--allowed-uid", &uid], As::User),
        0,
    );
    fs::create_dir_all(env.sock_dir()).unwrap();
    let ks = env.path(&format!("Library/Application Support/{ID}"));
    fs::create_dir_all(&ks).unwrap();
    fs::write(ks.join("killswitch.toml"), b"active = false\n").unwrap();
    assert!(env.state().exists(), "the job is loaded");
    assert_exit(&env.uninstall(), 0);
    for p in [
        env.plist(),
        env.bin(),
        env.oc_root(),
        env.sock_dir(),
        ks.clone(),
    ] {
        assert!(!p.exists(), "{} is left", p.display());
    }
    assert!(!env.state().exists(), "the job is still loaded");
}

/// A fake app holding the two wrappers and a recording `helper-install.sh`: it writes its argv
/// (NUL-separated) to `args.log`, its environment (`env`) to `env.log` and where `launchctl`
/// resolves (`command -v`) to `launchctl.log`, each beside itself (task 034: `uninstall.sh` clears
/// the environment, so the log path can't come from a variable).
struct FakeApp {
    _tmp: TempDir,
    app: PathBuf,
    log: PathBuf,
}

const RECORDER: &str = "#!/bin/bash\nd=$(dirname \"$0\")\nprintf '%s\\0' \"$@\" > \"$d/args.log\"\nenv > \"$d/env.log\"\ncommand -v launchctl > \"$d/launchctl.log\"\n";

impl FakeApp {
    fn new(name: &str) -> FakeApp {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join(name);
        let res = app.join("Contents/Resources/helper");
        fs::create_dir_all(&res).unwrap();
        write_exec(
            &res.join("install.sh"),
            &fs::read(repo().join("packaging/app-helper-install.sh")).unwrap(),
        );
        write_exec(
            &res.join("uninstall.sh"),
            &fs::read(repo().join("packaging/app-helper-uninstall.sh")).unwrap(),
        );
        write_exec(&res.join("helper-install.sh"), RECORDER.as_bytes());
        let plist = app.join("Contents/Info.plist");
        let ok = Command::new("plutil")
            .args(["-create", "xml1"])
            .arg(&plist)
            .status()
            .unwrap()
            .success()
            && Command::new("plutil")
                .args(["-insert", "CFBundleIdentifier", "-string", ID])
                .arg(&plist)
                .status()
                .unwrap()
                .success();
        assert!(ok);
        let log = res.join("args.log");
        FakeApp {
            _tmp: tmp,
            app,
            log,
        }
    }

    fn run(&self, script: &str, args: &[&str]) -> Output {
        self.run_env(script, args, &[])
    }

    /// Runs `script` under a cleared environment holding only `env`.
    fn run_env(&self, script: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut cmd = Command::new("/bin/bash");
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.arg(self.app.join("Contents/Resources/helper").join(script))
            .args(args)
            .output()
            .unwrap()
    }

    /// A log the recorder wrote beside itself, then removed.
    fn side_log(&self, name: &str) -> Option<String> {
        let p = self.app.join("Contents/Resources/helper").join(name);
        let text = fs::read_to_string(&p).ok()?;
        let _ = fs::remove_file(&p);
        Some(text)
    }

    fn recorded(&self) -> Option<Vec<String>> {
        let bytes = fs::read(&self.log).ok()?;
        let _ = fs::remove_file(&self.log);
        Some(
            bytes
                .split(|b| *b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8(s.to_vec()).unwrap())
                .collect(),
        )
    }
}

/// SC-wrapper-forwards-uid (AC 3) and SC-wrapper-uninstall-argv (AC 5): the wrappers pass
/// exactly the bundle's values and the uid, for app names with special characters, under the
/// macOS `/bin/bash` (3.2).
#[test]
fn wrappers_forward_exact_arguments() {
    for name in ["OpenConnect UI.app", "A B'\"$(touch pwned)\\x.app"] {
        let fake = FakeApp::new(name);
        let real = fs::canonicalize(&fake.app).unwrap();
        let app = real.to_str().unwrap();
        let out = fake.run("install.sh", &["501"]);
        assert_exit(&out, 0);
        assert_eq!(
            fake.recorded().unwrap(),
            [
                "install".to_owned(),
                "--bundle-id".to_owned(),
                ID.to_owned(),
                "--helper-bin".to_owned(),
                format!("{app}/Contents/MacOS/helper"),
                "--openconnect-dir".to_owned(),
                format!("{app}/Contents/Helpers/openconnect"),
                "--allowed-uid".to_owned(),
                "501".to_owned(),
                "--app-path".to_owned(),
                app.to_owned(),
            ]
        );
        let out = fake.run("uninstall.sh", &[]);
        assert_exit(&out, 0);
        assert_eq!(
            fake.recorded().unwrap(),
            [
                "uninstall".to_owned(),
                "--bundle-id".to_owned(),
                ID.to_owned()
            ]
        );
        assert!(!real.parent().unwrap().join("pwned").exists());
    }
    // Task 048 T4 (G2 default branch): any argument count but 0 or 1 is refused, with or without
    // `SUDO_UID`; no argument without `SUDO_UID` is refused too (T3 has the message).
    let fake = FakeApp::new("X.app");
    for (script, args, sudo_uid) in [
        ("install.sh", vec![], None),
        ("install.sh", vec!["501", "x"], None),
        ("install.sh", vec!["501", "x"], Some("501")),
        ("install.sh", vec!["501", "502", "503"], Some("501")),
        ("uninstall.sh", vec!["x"], None),
    ] {
        let env: Vec<(&str, &str)> = sudo_uid.map(|u| ("SUDO_UID", u)).into_iter().collect();
        let out = fake.run_env(script, &args, &env);
        assert_exit(&out, 2);
        assert_eq!(fake.recorded(), None, "{script} {args:?} {sudo_uid:?}");
    }
}

/// The wrappers refuse to run outside `<app>/Contents/Resources/helper`.
#[test]
fn wrappers_refuse_outside_an_app() {
    let tmp = tempfile::tempdir().unwrap();
    // Task 048 T9: the cask's no-argument mode (`SUDO_UID` set) is refused the same way.
    for (src, name, args) in [
        ("packaging/app-helper-install.sh", "install.sh", vec!["501"]),
        ("packaging/app-helper-install.sh", "install.sh", vec![]),
        ("packaging/app-helper-uninstall.sh", "uninstall.sh", vec![]),
    ] {
        let p = tmp.path().join(name);
        write_exec(&p, &fs::read(repo().join(src)).unwrap());
        let out = Command::new("/bin/bash")
            .env("SUDO_UID", "501")
            .arg(&p)
            .args(&args)
            .output()
            .unwrap();
        assert_exit(&out, 2);
        assert!(
            stderr(&out).contains("not inside an app"),
            "{}",
            stderr(&out)
        );
    }
}

/// Task 034 G6 (plan P2): Homebrew runs the cask's `uninstall.sh` with `sudo -E`, so root gets the
/// caller's environment. The wrapper starts `helper-install.sh` under `env -i` with only the
/// system `PATH`: a planted `launchctl` first on the caller's `PATH` is not found and planted
/// variables (one defined here, and `BASH_ENV`) don't reach it.
#[test]
fn uninstall_wrapper_clears_the_environment() {
    let fake = FakeApp::new("OpenConnect UI.app");
    let stubs = tempfile::tempdir().unwrap();
    let planted = stubs.path().join("launchctl");
    write_exec(&planted, b"#!/bin/sh\nexit 0\n");
    let bash_env = stubs.path().join("bash_env.sh");
    fs::write(&bash_env, "OCUI_TEST_FROM_BASH_ENV=1\n").unwrap();
    let path = format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", stubs.path().display());
    // The outer bash sources BASH_ENV (a file that only sets a shell variable); the variable
    // itself must not reach helper-install.sh.
    let out = fake.run_env(
        "uninstall.sh",
        &[],
        &[
            ("PATH", &path),
            ("OCUI_TEST_VAR", "1"),
            ("BASH_ENV", bash_env.to_str().unwrap()),
            ("HOME", "/tmp/ocui-test-home"),
        ],
    );
    assert_exit(&out, 0);
    assert_eq!(
        fake.recorded().unwrap(),
        [
            "uninstall".to_owned(),
            "--bundle-id".to_owned(),
            ID.to_owned()
        ]
    );
    let env = fake.side_log("env.log").unwrap();
    let names: Vec<&str> = env.lines().map(|l| l.split('=').next().unwrap()).collect();
    for n in &names {
        assert!(
            ["PATH", "PWD", "SHLVL", "_", "OLDPWD"].contains(n),
            "unexpected variable {n} in {env}"
        );
    }
    assert!(
        env.lines()
            .any(|l| l == "PATH=/usr/bin:/bin:/usr/sbin:/sbin"),
        "{env}"
    );
    assert_eq!(
        fake.side_log("launchctl.log").unwrap().trim(),
        "/bin/launchctl"
    );
}

impl FakeApp {
    /// Runs `script` as a program (its shebang applies, as under Homebrew's `sudo -E -- <script>`),
    /// under a cleared environment holding only `env`.
    fn exec_env(&self, script: &str, env: &[(&str, &str)]) -> Output {
        let mut cmd = Command::new(self.app.join("Contents/Resources/helper").join(script));
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }

    fn expected_argv(&self, script: &str) -> Vec<String> {
        let real = fs::canonicalize(&self.app).unwrap();
        let app = real.to_str().unwrap();
        let mut v: Vec<String> = match script {
            "install.sh" => vec!["install".into()],
            _ => vec!["uninstall".into()],
        };
        v.extend(["--bundle-id".into(), ID.into()]);
        if script == "install.sh" {
            v.extend([
                "--helper-bin".into(),
                format!("{app}/Contents/MacOS/helper"),
                "--openconnect-dir".into(),
                format!("{app}/Contents/Helpers/openconnect"),
                "--allowed-uid".into(),
                "501".into(),
                // Task 029.01: the wrapper records the app's path (not translocated here).
                "--app-path".into(),
                app.to_owned(),
            ]);
        }
        v
    }
}

const SYSTEM_DIRS: [&str; 4] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];

/// A directory holding, under every name found in the four system directories plus
/// `ocui-test-tool` (a name defined here), a symlink to one stub that appends its own name to
/// `<dir>/ran.log` and then runs the real program. Returns (dir, ran.log).
fn plant_every_program() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran.log");
    let stub = dir.path().join(".stub");
    write_exec(
        &stub,
        format!(
            "#!/bin/sh\nn=${{0##*/}}\nprintf '%s\\n' \"$n\" >> '{}'\nfor d in {}; do [ -x \"$d/$n\" ] && exec \"$d/$n\" \"$@\"; done\nexit 127\n",
            ran.display(),
            SYSTEM_DIRS.join(" ")
        )
        .as_bytes(),
    );
    let mut names: Vec<String> = vec!["ocui-test-tool".into()];
    for d in SYSTEM_DIRS {
        for e in fs::read_dir(d).unwrap() {
            names.push(e.unwrap().file_name().to_str().unwrap().to_owned());
        }
    }
    names.sort();
    names.dedup();
    assert!(
        names.iter().any(|n| n == "dirname") && names.len() > 100,
        "{} names",
        names.len()
    );
    for n in &names {
        symlink(&stub, dir.path().join(n)).unwrap();
    }
    (dir, ran)
}

/// Task 034 fix round 2 (review r1 F1, plan G6): neither root wrapper runs a program found
/// through the caller's `PATH`. Every name a lookup could resolve (each program of the four
/// system directories, `dirname` among them, and a name defined here) is planted first on `PATH`;
/// none runs, whether the wrapper is started as `/bin/bash <script>` (the Agent) or as a program
/// (Homebrew, uninstall.sh only), from an absolute or a relative path.
#[test]
fn wrappers_run_no_program_from_the_callers_path() {
    let (planted, ran) = plant_every_program();
    let path = format!("{}:{}", planted.path().display(), SYSTEM_DIRS.join(":"));
    let fake = FakeApp::new("OpenConnect UI.app");
    // Task 048: install.sh run as a program with no argument (Homebrew's `sudo -E -- <script>`),
    // the uid from `SUDO_UID` (ignored by the other rows: uninstall.sh reads none, an argument wins).
    for (script, args, as_program) in [
        ("uninstall.sh", vec![], false),
        ("uninstall.sh", vec![], true),
        ("install.sh", vec!["501"], false),
        ("install.sh", vec![], true),
    ] {
        let env = [
            ("PATH", path.as_str()),
            ("HOME", "/tmp/ocui-test-home"),
            ("SUDO_UID", "501"),
        ];
        let out = if as_program {
            fake.exec_env(script, &env)
        } else {
            fake.run_env(script, &args, &env)
        };
        assert_exit(&out, 0);
        assert_eq!(
            fake.recorded().unwrap(),
            fake.expected_argv(script),
            "{script}"
        );
        assert!(
            !ran.exists(),
            "{script}: a planted program ran: {}",
            fs::read_to_string(&ran).unwrap_or_default()
        );
        let env_log = fake.side_log("env.log").unwrap();
        assert!(
            env_log
                .lines()
                .any(|l| l == "PATH=/usr/bin:/bin:/usr/sbin:/sbin"),
            "{script}: {env_log}"
        );
    }
    // Relative paths: no slash (DIR=.), and a relative directory with a planted CDPATH that
    // would send `cd` to another app.
    let decoy = FakeApp::new("OpenConnect UI.app");
    let helper_dir = fake.app.join("Contents/Resources/helper");
    let decoy_root = decoy.app.parent().unwrap().to_str().unwrap().to_owned();
    let rel = format!(
        "{}/Contents/Resources/helper/uninstall.sh",
        fake.app.file_name().unwrap().to_str().unwrap()
    );
    for (cwd, arg) in [
        (helper_dir.as_path(), "uninstall.sh"),
        (fake.app.parent().unwrap(), rel.as_str()),
    ] {
        let out = Command::new("/bin/bash")
            .env_clear()
            .env("PATH", &path)
            .env("CDPATH", &decoy_root)
            .current_dir(cwd)
            .arg(arg)
            .output()
            .unwrap();
        assert_exit(&out, 0);
        assert_eq!(
            fake.recorded().unwrap(),
            fake.expected_argv("uninstall.sh"),
            "{arg}"
        );
        assert_eq!(decoy.recorded(), None, "{arg}: CDPATH moved cd");
        assert!(!ran.exists(), "{arg}: a planted program ran");
    }
}

/// Task 034 fix round 2 (plan G6): run as a program, `uninstall.sh`'s `#!/bin/bash -p` makes
/// bash ignore `BASH_ENV`, `SHELLOPTS` and an exported function (`cd`, a builtin the script uses);
/// run as `/bin/bash <script>` the shebang does not apply and the same `BASH_ENV` is read (the
/// stated limit: that path is the Agent's, whose environment is `PATH` only).
#[test]
fn uninstall_wrapper_as_a_program_ignores_shell_startup_variables() {
    let fake = FakeApp::new("OpenConnect UI.app");
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("marker");
    let bash_env = tmp.path().join("bash_env.sh");
    fs::write(
        &bash_env,
        format!("/usr/bin/touch '{}'\n", marker.display()),
    )
    .unwrap();
    let func = format!(
        "() {{ /usr/bin/touch '{}'; builtin cd \"$@\"; }}",
        marker.display()
    );
    let env = [
        ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
        ("BASH_ENV", bash_env.to_str().unwrap()),
        ("SHELLOPTS", "xtrace"),
        ("BASH_FUNC_cd%%", func.as_str()),
    ];
    let out = fake.exec_env("uninstall.sh", &env);
    assert_exit(&out, 0);
    assert_eq!(fake.recorded().unwrap(), fake.expected_argv("uninstall.sh"));
    assert!(!marker.exists(), "BASH_ENV or the cd function ran");
    assert!(
        !stderr(&out).lines().any(|l| l.starts_with('+')),
        "xtrace from SHELLOPTS: {}",
        stderr(&out)
    );
    let out = fake.run_env("uninstall.sh", &[], &env);
    assert_exit(&out, 0);
    assert!(
        marker.exists(),
        "the other side: /bin/bash <script> reads BASH_ENV"
    );
}

// ---- Task 029.01 IS-*: the installing app's record `installed-by.toml`. ----

impl Env {
    fn data_dir(&self) -> PathBuf {
        self.path(&format!("Library/Application Support/{ID}"))
    }

    fn record(&self) -> PathBuf {
        self.data_dir().join("installed-by.toml")
    }

    /// An app directory `name` beside the prefix (not under it).
    fn app(&self, name: &str) -> PathBuf {
        let p = self.tmp.path().join("apps").join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn install_with(&self, extra: &[&str]) -> Output {
        let mut args = self.install_args();
        args.extend(extra.iter().map(|s| (*s).to_owned()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run(&args, As::User, &[])
    }
}

/// IS `install_records_the_app_path` (D13, §9b): the record decodes (the Helper's own decoder)
/// to the exact path, file 0644, directory 0700; quotes, backslashes, `$`, spaces and non-ASCII
/// pass.
#[test]
fn install_records_the_app_path() {
    for name in ["OpenConnect UI.app", "My \"VPN\" \\ $x é.app"] {
        let env = Env::new();
        let app = env.app(name);
        let out = env.install_with(&["--app-path", app.to_str().unwrap()]);
        assert_exit(&out, 0);
        let rec = ocui_core::self_removal::decode(&fs::read(env.record()).unwrap()).unwrap();
        assert_eq!(rec.app_path.as_path(), app, "{name}");
        assert_eq!(rec.missing_since, None);
        let mode = |p: &Path| fs::symlink_metadata(p).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&env.record()), 0o644);
        assert_eq!(mode(&env.data_dir()), 0o700);
        assert!(!env.data_dir().join("installed-by.toml.new").exists());
        // A second install replaces it.
        assert_exit(&env.install_with(&["--app-path", app.to_str().unwrap()]), 0);
        assert!(env.record().exists());
    }
}

/// IS `app_path_refusals_exit_2_before_any_change` (D13, D18).
#[test]
fn app_path_refusals_exit_2_before_any_change() {
    let env = Env::new();
    let real = env.app("Real.app");
    let link = env.tmp.path().join("apps/Link.app");
    symlink(&real, &link).unwrap();
    let not_app = env.app("NotAnApp");
    let transl = env.app("AppTranslocation/U/d/X.app");
    let file = env.tmp.path().join("apps/File.app");
    fs::write(&file, "x").unwrap();
    let before = env.snapshot();
    let real_s = real.to_str().unwrap();
    let rows: Vec<Vec<String>> = vec![
        vec!["--app-path".into(), "apps/Real.app".into()],
        vec!["--app-path".into(), link.to_str().unwrap().into()],
        vec![
            "--app-path".into(),
            env.tmp
                .path()
                .join("apps/Missing.app")
                .to_str()
                .unwrap()
                .into(),
        ],
        vec!["--app-path".into(), not_app.to_str().unwrap().into()],
        vec!["--app-path".into(), transl.to_str().unwrap().into()],
        vec!["--app-path".into(), file.to_str().unwrap().into()],
        vec!["--app-path".into(), format!("{real_s}/../Real.app")],
        vec!["--app-path".into(), "/a/.app".into()],
        vec![
            "--app-path".into(),
            real_s.into(),
            "--app-path".into(),
            real_s.into(),
        ],
        vec!["--app-path".into()],
    ];
    for extra in rows {
        let e: Vec<&str> = extra.iter().map(String::as_str).collect();
        let out = env.install_with(&e);
        assert_exit(&out, 2);
        assert_eq!(env.snapshot(), before, "{extra:?}");
        assert!(
            env.take_launchctl().iter().all(|l| l.starts_with("print")),
            "{extra:?}"
        );
    }
    let mut args = env.uninstall_args();
    args.extend(["--app-path".to_owned(), real_s.to_owned()]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_exit(&env.run(&args, As::User, &[]), 2);
    assert_eq!(env.snapshot(), before);
}

/// IS `install_without_app_path_removes_a_stale_record` (D13: dev installs never self-remove).
#[test]
fn install_without_app_path_removes_a_stale_record() {
    let env = Env::new();
    let app = env.app("A.app");
    assert_exit(&env.install_with(&["--app-path", app.to_str().unwrap()]), 0);
    fs::write(env.data_dir().join("installed-by.toml.new"), "x").unwrap();
    assert!(env.record().exists());
    assert_exit(&env.install(As::User), 0);
    assert!(!env.record().exists());
    assert!(!env.data_dir().join("installed-by.toml.new").exists());
}

/// IS `uninstall_after_app_install_removes_every_path` (AC1, §13.1, §9b 034): every target of
/// the Helper's own removal list is gone after `uninstall`, and the job is booted out.
#[test]
fn uninstall_after_app_install_removes_every_path() {
    let env = Env::new();
    let app = env.app("OpenConnect UI.app");
    assert_exit(&env.install_with(&["--app-path", app.to_str().unwrap()]), 0);
    fs::write(env.data_dir().join("installed-by.toml.new"), "x").unwrap();
    let _ = env.take_launchctl();
    assert_exit(&env.uninstall(), 0);
    for (t, p) in ocui_core::self_removal::RemovalPaths::under(&env.prefix).targets() {
        assert!(
            fs::symlink_metadata(&p).is_err(),
            "{t:?} left: {}",
            p.display()
        );
    }
    assert!(
        env.take_launchctl()
            .contains(&format!("bootout system/{}", label()))
    );
    assert!(app.exists(), "the app itself is not the script's to remove");
}

/// IS `install_writes_the_record_after_the_old_job_is_gone` (F4): with the job loaded, a dry
/// run prints the bootout before any write of the record, and the record before the bootstrap.
#[test]
fn install_writes_the_record_after_the_old_job_is_gone() {
    let env = Env::new();
    let app = env.app("A.app");
    assert_exit(&env.install_with(&["--app-path", app.to_str().unwrap()]), 0);
    assert!(env.state().exists(), "loaded");
    let out = env.install_with(&["--app-path", app.to_str().unwrap(), "--dry-run"]);
    assert_exit(&out, 0);
    let text = stdout(&out);
    let at = |needle: &str| {
        text.lines()
            .position(|l| l.starts_with(needle))
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    let bootout = at(&format!("+ launchctl bootout system/{}", label()));
    let write = at("+ write-file ");
    let bootstrap = at("+ launchctl bootstrap ");
    assert!(bootout < write && write < bootstrap, "{text}");
    for (i, l) in text.lines().enumerate() {
        if l.contains("installed-by.toml") {
            assert!(i > bootout, "{l}: {text}");
        }
    }
}

/// IS `translocated_app_records_nothing` (D18): the bundled `install.sh` of a translocated copy
/// passes no `--app-path`.
#[test]
fn translocated_app_records_nothing() {
    let fake = FakeApp::new("AppTranslocation/U/d/X.app");
    let out = fake.run("install.sh", &["501"]);
    assert_exit(&out, 0);
    let args = fake.recorded().unwrap();
    assert!(!args.contains(&"--app-path".to_owned()), "{args:?}");
    assert_eq!(args.last().map(String::as_str), Some("501"));
}

// ---- Task 048: install.sh's no-argument mode for the Homebrew cask (`sudo -E -- install.sh`). ----

/// T3 (AC 1, C1, G2): with no argument, install.sh passes `SUDO_UID` as `--allowed-uid`, every
/// other value as in the one-argument mode; with `SUDO_UID` unset or empty it exits 2 and runs
/// nothing. With an argument the argument wins over `SUDO_UID` (P5: the Agent's path).
#[test]
fn install_wrapper_without_argument_takes_sudo_uid() {
    let fake = FakeApp::new("OpenConnect UI.app");
    let path = ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    let out = fake.run_env("install.sh", &[], &[path, ("SUDO_UID", "501")]);
    assert_exit(&out, 0);
    assert_eq!(fake.recorded().unwrap(), fake.expected_argv("install.sh"));
    for env in [vec![path], vec![path, ("SUDO_UID", "")]] {
        let out = fake.run_env("install.sh", &[], &env);
        assert_exit(&out, 2);
        assert_eq!(fake.recorded(), None, "{env:?}");
        assert_eq!(
            stderr(&out),
            "install-helper: no argument and no SUDO_UID\n",
            "{env:?}"
        );
    }
    let out = fake.run_env("install.sh", &["501"], &[path, ("SUDO_UID", "777")]);
    assert_exit(&out, 0);
    assert_eq!(fake.recorded().unwrap(), fake.expected_argv("install.sh"));
}

/// T5 (C2, G2): run as a program (Homebrew's `sudo -E -- <script>`), install.sh's
/// `#!/bin/bash -p` makes bash ignore `BASH_ENV`, `SHELLOPTS` and an exported function (`cd`);
/// run as `/bin/bash <script> <uid>` (the Agent, whose environment is `PATH` only) the shebang
/// does not apply and the same `BASH_ENV` is read (the stated limit, as uninstall.sh).
#[test]
fn install_wrapper_as_a_program_ignores_shell_startup_variables() {
    let fake = FakeApp::new("OpenConnect UI.app");
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("marker");
    let bash_env = tmp.path().join("bash_env.sh");
    fs::write(
        &bash_env,
        format!("/usr/bin/touch '{}'\n", marker.display()),
    )
    .unwrap();
    let func = format!(
        "() {{ /usr/bin/touch '{}'; builtin cd \"$@\"; }}",
        marker.display()
    );
    let env = [
        ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
        ("SUDO_UID", "501"),
        ("BASH_ENV", bash_env.to_str().unwrap()),
        ("SHELLOPTS", "xtrace"),
        ("BASH_FUNC_cd%%", func.as_str()),
    ];
    let out = fake.exec_env("install.sh", &env);
    assert_exit(&out, 0);
    assert_eq!(fake.recorded().unwrap(), fake.expected_argv("install.sh"));
    assert!(!marker.exists(), "BASH_ENV or the cd function ran");
    assert!(
        !stderr(&out).lines().any(|l| l.starts_with('+')),
        "xtrace from SHELLOPTS: {}",
        stderr(&out)
    );
    let out = fake.run_env("install.sh", &["501"], &env);
    assert_exit(&out, 0);
    assert!(
        marker.exists(),
        "the other side: /bin/bash <script> reads BASH_ENV"
    );
}

/// T6 (C2, G2): in both modes install.sh starts helper-install.sh under `env -i` with only the
/// system `PATH`: a planted `launchctl` first on the caller's `PATH` is not found, and planted
/// variables (one defined here, `BASH_ENV`, `HOME`, `SUDO_UID` itself) don't reach it.
#[test]
fn install_wrapper_clears_the_environment() {
    let fake = FakeApp::new("OpenConnect UI.app");
    let stubs = tempfile::tempdir().unwrap();
    write_exec(&stubs.path().join("launchctl"), b"#!/bin/sh\nexit 0\n");
    let bash_env = stubs.path().join("bash_env.sh");
    fs::write(&bash_env, "OCUI_TEST_FROM_BASH_ENV=1\n").unwrap();
    let path = format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", stubs.path().display());
    for args in [vec!["501"], vec![]] {
        let out = fake.run_env(
            "install.sh",
            &args,
            &[
                ("PATH", &path),
                ("OCUI_TEST_VAR", "1"),
                ("BASH_ENV", bash_env.to_str().unwrap()),
                ("HOME", "/tmp/ocui-test-home"),
                ("SUDO_UID", "501"),
            ],
        );
        assert_exit(&out, 0);
        assert_eq!(
            fake.recorded().unwrap(),
            fake.expected_argv("install.sh"),
            "{args:?}"
        );
        let env = fake.side_log("env.log").unwrap();
        for n in env.lines().map(|l| l.split('=').next().unwrap()) {
            assert!(
                ["PATH", "PWD", "SHLVL", "_", "OLDPWD"].contains(&n),
                "{args:?}: unexpected variable {n} in {env}"
            );
        }
        assert!(
            env.lines()
                .any(|l| l == "PATH=/usr/bin:/bin:/usr/sbin:/sbin"),
            "{args:?}: {env}"
        );
        assert_eq!(
            fake.side_log("launchctl.log").unwrap().trim(),
            "/bin/launchctl",
            "{args:?}"
        );
    }
}

impl FakeApp {
    /// A fake app whose `helper-install.sh` is the real `packaging/helper-install.sh`, with an
    /// executable `Contents/MacOS/helper` and a `Contents/Helpers/openconnect` directory, so its
    /// path checks pass and its uid checks decide.
    fn new_with_real_installer() -> FakeApp {
        let fake = FakeApp::new("OpenConnect UI.app");
        let res = fake.app.join("Contents/Resources/helper");
        write_exec(&res.join("helper-install.sh"), &fs::read(script()).unwrap());
        fs::create_dir_all(fake.app.join("Contents/MacOS")).unwrap();
        write_exec(
            &fake.app.join("Contents/MacOS/helper"),
            b"#!/bin/sh\nexit 0\n",
        );
        fs::create_dir_all(fake.app.join("Contents/Helpers/openconnect")).unwrap();
        fake
    }
}

/// T7 (AC 5, §8b, C4): a `SUDO_UID` that is 0 or not a decimal uid in 1..4294967294 reaches the
/// real helper-install.sh as `--allowed-uid` and is refused there (exit 2, nothing written under
/// the app). Control: the caller's own uid passes the uid check and stops at the non-root
/// refusal, so the refusals above are the uid check's.
#[test]
fn install_wrapper_sudo_uid_refusals() {
    let fake = FakeApp::new_with_real_installer();
    let before = snapshot(&fake.app);
    let path = ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    for uid in [
        "0",
        "abc",
        "-1",
        "0501",
        "+501",
        "501 502",
        "501\n502",
        "4294967295",
        "99999999999",
    ] {
        let out = fake.run_env("install.sh", &[], &[path, ("SUDO_UID", uid)]);
        assert_exit(&out, 2);
        assert!(
            stderr(&out).contains("invalid --allowed-uid"),
            "{uid:?}: {}",
            stderr(&out)
        );
        assert_eq!(snapshot(&fake.app), before, "{uid:?}");
    }
    let me = my_uid().to_string();
    let out = fake.run_env("install.sh", &[], &[path, ("SUDO_UID", &me)]);
    assert_exit(&out, 2);
    assert!(
        stderr(&out).contains("run it with sudo"),
        "{}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("invalid --allowed-uid"));
    assert_eq!(snapshot(&fake.app), before);
}

/// T8 (§2 App side): the cask's mode and the Agent's mode hand helper-install.sh the same argv
/// (the same `--app-path`, so the same `installed-by.toml`): the cask-installed Helper is the one
/// the Agent's start check (`start_check_with_a_current_helper`) and the Helper's self-check
/// already accept.
#[test]
fn install_wrapper_modes_record_the_same_app() {
    let fake = FakeApp::new("OpenConnect UI.app");
    let path = ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    assert_exit(
        &fake.run_env("install.sh", &[], &[path, ("SUDO_UID", "501")]),
        0,
    );
    let cask = fake.recorded().unwrap();
    assert_exit(&fake.run_env("install.sh", &["501"], &[path]), 0);
    assert_eq!(cask, fake.recorded().unwrap());
    assert_eq!(cask, fake.expected_argv("install.sh"));
}
