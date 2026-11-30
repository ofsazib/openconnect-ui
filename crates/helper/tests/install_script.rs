//! `packaging/helper-install.sh` under `--prefix <tmp>` with stub `launchctl`, `chown` and `id`
//! first on `PATH` (no root), `packaging/bundle-id.sh`, and the `make helper-install` recipe.
//!
//! The stub `launchctl` appends its arguments to `$STUB_LOG` and keeps "loaded" as the file
//! `$STUB_STATE` (`bootstrap` creates it, `bootout` removes it unless `STUB_STICKY` is set,
//! `print` exits 0 when it exists, else 113); `bootstrap` exits 5 when `STUB_FAIL_BOOTSTRAP` is
//! set. The stub `chown` appends its arguments to `$STUB_CHOWN_LOG`. The stub `id -u` prints
//! `$STUB_EUID` when set (0 = "running as root"), else runs `/usr/bin/id`.
//!
//! Each `Env` plants a fake Homebrew under `<prefix>/opt/homebrew` (`bin/openconnect` → a
//! relative symlink into `Cellar/openconnect/9.21/bin/`, printing `OpenConnect version v9.21`,
//! and `etc/vpnc/vpnc-script`) with its `bin` on `PATH`, and sets `TMPDIR=<tmp>/t` so the
//! script's staging dir can be checked.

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

/// The `--version` limit, in seconds, of [`Env::install_args`]: 60 s, so a fake slowed by a loaded
/// host still answers in time. The script's 5 s limit has its own tests
/// (`install_version_deadline_refuses_and_kills_the_fake`).
const NO_LOAD_WAIT: &str = "60";

/// The default fake openconnect.
const FAKE_OC: &str = "#!/bin/bash\nprintf 'OpenConnect version v9.21\\n'\n";
const FAKE_SCRIPT: &str = "#!/bin/sh\n# fake vpnc-script\nexit 0\n";
const CELLAR_BIN: &str = "Cellar/openconnect/9.21/bin";

fn write_exec(path: &Path, body: &[u8]) {
    let _ = fs::remove_file(path);
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A fake Homebrew at `brew` (Homebrew's layout): `bin/openconnect` → `../<CELLAR_BIN>/openconnect`.
fn plant_brew(brew: &Path) {
    fs::create_dir_all(brew.join(CELLAR_BIN)).unwrap();
    fs::create_dir_all(brew.join("bin")).unwrap();
    fs::create_dir_all(brew.join("etc/vpnc")).unwrap();
    write_exec(
        &brew.join(CELLAR_BIN).join("openconnect"),
        FAKE_OC.as_bytes(),
    );
    symlink(
        format!("../{CELLAR_BIN}/openconnect"),
        brew.join("bin/openconnect"),
    )
    .unwrap();
    write_exec(&brew.join("etc/vpnc/vpnc-script"), FAKE_SCRIPT.as_bytes());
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
        plant_brew(&prefix.join("opt/homebrew"));
        fs::create_dir(tmp.path().join("t")).unwrap();
        Env {
            tmp,
            prefix,
            stubs,
            helper,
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

    fn oc_bin(&self) -> PathBuf {
        self.path(&format!("Library/PrivilegedHelperTools/{ID}.openconnect"))
    }

    fn oc_script(&self) -> PathBuf {
        self.path(&format!("Library/PrivilegedHelperTools/{ID}.vpnc-script"))
    }

    /// The installed vpnc-wrapper (task 025).
    fn oc_wrapper(&self) -> PathBuf {
        self.path(&format!("Library/PrivilegedHelperTools/{ID}.vpnc-wrapper"))
    }

    fn brew(&self) -> PathBuf {
        self.path("opt/homebrew")
    }

    /// The real file behind `<brew>/bin/openconnect`.
    fn brew_oc(&self) -> PathBuf {
        self.brew().join(CELLAR_BIN).join("openconnect")
    }

    /// Makes the fake openconnect print `bytes` (kept in a file next to it) after running `pre`.
    fn fake_prints(&self, bytes: &[u8]) {
        let data = self.brew().join("Cellar/openconnect/9.21/version.txt");
        fs::write(&data, bytes).unwrap();
        write_exec(
            &self.brew_oc(),
            format!("#!/bin/bash\n/bin/cat '{}'\n", data.display()).as_bytes(),
        );
    }

    fn fake_runs(&self, body: &str) {
        write_exec(&self.brew_oc(), format!("#!/bin/bash\n{body}\n").as_bytes());
    }

    fn stage_root(&self) -> PathBuf {
        self.tmp.path().join("t")
    }

    fn stage_dirs(&self) -> usize {
        fs::read_dir(self.stage_root()).unwrap().count()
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
                format!(
                    "{}:{}:/usr/bin:/bin:/usr/sbin:/sbin",
                    self.stubs.display(),
                    self.brew().join("bin").display()
                ),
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

    /// [`Env::install_args_default_wait`] plus `--test-version-wait` [`NO_LOAD_WAIT`].
    fn install_args(&self) -> Vec<String> {
        let mut args = self.install_args_default_wait();
        args.extend(["--test-version-wait".into(), NO_LOAD_WAIT.into()]);
        args
    }

    /// The install arguments with the script's own 5 s `--version` limit: for the deadline tests.
    fn install_args_default_wait(&self) -> Vec<String> {
        vec![
            "install".into(),
            "--bundle-id".into(),
            ID.into(),
            "--helper-bin".into(),
            self.helper.to_str().unwrap().into(),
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
/// vpnc-script copies, the vpnc-wrapper (task 025) and the plist, nothing else (the planted fake Homebrew under `opt/` aside).
fn assert_installed_tree(env: &Env) {
    let tree = env.snapshot();
    let keys: Vec<(&str, char, u32)> = tree
        .iter()
        .filter(|(k, _)| !k.starts_with("opt"))
        .map(|(k, v)| (k.as_str(), v.0, v.1))
        .collect();
    let bin = format!("Library/PrivilegedHelperTools/{ID}.helper");
    let oc = format!("Library/PrivilegedHelperTools/{ID}.openconnect");
    let oc_script = format!("Library/PrivilegedHelperTools/{ID}.vpnc-script");
    let oc_wrapper = format!("Library/PrivilegedHelperTools/{ID}.vpnc-wrapper");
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
        (oc.as_str(), 'f', 0o755),
        (oc_script.as_str(), 'f', 0o755),
        (oc_wrapper.as_str(), 'f', 0o755),
    ];
    want.sort_unstable();
    assert_eq!(keys, want);
    assert_eq!(
        fs::read(env.bin()).unwrap(),
        fs::read(&env.helper).unwrap(),
        "the installed binary is the given one"
    );
    assert_eq!(
        fs::read(env.oc_bin()).unwrap(),
        fs::read(env.brew_oc()).unwrap(),
        "the pinned openconnect is Homebrew's"
    );
    assert_eq!(
        fs::read(env.oc_script()).unwrap(),
        fs::read(env.brew().join("etc/vpnc/vpnc-script")).unwrap(),
        "the pinned vpnc-script is Homebrew's"
    );
    assert_eq!(
        fs::read(env.oc_wrapper()).unwrap(),
        fs::read(repo().join("packaging/vpnc-wrapper.sh")).unwrap(),
        "the pinned vpnc-wrapper is packaging/vpnc-wrapper.sh (T28)"
    );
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
            p(&format!(
                "Library/PrivilegedHelperTools/{ID}.openconnect.new"
            )),
            p(&format!(
                "Library/PrivilegedHelperTools/{ID}.vpnc-script.new"
            )),
            p(&format!(
                "Library/PrivilegedHelperTools/{ID}.vpnc-wrapper.new"
            )),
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
    // On a second run the parents exist: only the log dir and the five new files (task 025: the
    // vpnc-wrapper is the fifth) are chowned.
    assert_eq!(env.take_chown().len(), 6);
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
fn uninstall_removes_exactly_six_paths() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_siblings(&env);
    fs::create_dir_all(env.sock_dir()).unwrap();
    plant_socket(&env.sock_dir().join("helper.sock"));
    let mut want = env.snapshot();
    for rel in [
        format!("Library/PrivilegedHelperTools/{ID}.helper"),
        format!("Library/PrivilegedHelperTools/{ID}.openconnect"),
        format!("Library/PrivilegedHelperTools/{ID}.vpnc-script"),
        format!("Library/PrivilegedHelperTools/{ID}.vpnc-wrapper"),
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
    let staged = format!("+ cp {}/ocui-install.", env.stage_root().display());
    assert!(text.contains(&staged), "{staged}: {text}");
    assert_eq!(env.stage_dirs(), 0, "the staging dir is removed");
    for path in [
        env.oc_bin(),
        env.oc_script(),
        env.oc_wrapper(),
        env.bin(),
        env.plist(),
    ] {
        assert!(
            text.contains(&format!("+ chmod -N {}.new\n", path.display())),
            "{}: {text}",
            path.display()
        );
    }
    for path in [env.oc_bin(), env.oc_script(), env.oc_wrapper()] {
        assert!(
            text.contains(&format!(
                "+ mv -f {}.new {}\n",
                path.display(),
                path.display()
            )),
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
    for path in [env.oc_bin(), env.oc_script(), env.oc_wrapper()] {
        assert!(
            text.contains(&format!("+ rm -f {}\n", path.display())),
            "{text}"
        );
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
    let bin_noexec = t.join("bin-noexec");
    fs::copy(&env.helper, &bin_noexec).unwrap();
    fs::set_permissions(&bin_noexec, fs::Permissions::from_mode(0o644)).unwrap();

    let p = env.prefix.to_str().unwrap().to_owned();
    let h = env.helper.to_str().unwrap().to_owned();
    let s = |x: &Path| x.to_str().unwrap().to_owned();
    let install = |prefix: &str, bin: &str| -> Vec<String> {
        [
            "install",
            "--bundle-id",
            ID,
            "--helper-bin",
            bin,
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
            "--prefix",
            &p,
        ]
        .map(str::to_owned)
        .to_vec()
    };
    let v = |a: &[&str]| -> Vec<String> { a.iter().map(|x| (*x).to_owned()).collect() };

    let user = As::User;
    let mut cases: Vec<(&str, Vec<String>, As<'_>, &str)> = vec![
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
            v(&["install", "--bundle-id", ID, "--helper-bin", &h]),
            user,
            "run it with sudo",
        ),
        (
            "--test-version-wait, user, no --prefix",
            v(&[
                "install",
                "--bundle-id",
                ID,
                "--helper-bin",
                &h,
                "--test-version-wait",
                "60",
            ]),
            user,
            "--test-version-wait needs --prefix",
        ),
        (
            "--test-version-wait, root, no --prefix",
            v(&[
                "install",
                "--bundle-id",
                ID,
                "--helper-bin",
                &h,
                "--test-version-wait",
                "60",
            ]),
            As::Root(Some("501")),
            "--test-version-wait needs --prefix",
        ),
        (
            "--test-version-wait, user --dry-run, no --prefix",
            v(&[
                "install",
                "--bundle-id",
                ID,
                "--helper-bin",
                &h,
                "--dry-run",
                "--test-version-wait",
                "60",
            ]),
            user,
            "--test-version-wait needs --prefix",
        ),
        (
            "--test-version-wait missing value",
            {
                let mut a = install(&p, &h);
                a.push("--test-version-wait".into());
                a
            },
            user,
            "missing value for --test-version-wait",
        ),
        (
            "repeated --test-version-wait",
            {
                let mut a = install(&p, &h);
                a.extend(
                    ["--test-version-wait", "60", "--test-version-wait", "60"].map(str::to_owned),
                );
                a
            },
            user,
            "repeated option: --test-version-wait",
        ),
        (
            "--test-version-wait on uninstall",
            v(&[
                "uninstall",
                "--bundle-id",
                ID,
                "--prefix",
                &p,
                "--test-version-wait",
                "60",
            ]),
            user,
            "unknown option for uninstall: --test-version-wait",
        ),
        (
            "--test-version-wait=60",
            {
                let mut a = install(&p, &h);
                a.push("--test-version-wait=60".into());
                a
            },
            user,
            "unknown option: --test-version-wait=60",
        ),
        (
            "--test-version-wait before the subcommand",
            {
                let mut a = v(&["--test-version-wait", "60"]);
                a.extend(install(&p, &h));
                a
            },
            user,
            "unknown subcommand: --test-version-wait",
        ),
        (
            "user uninstall without --prefix",
            v(&["uninstall", "--bundle-id", ID]),
            user,
            "run it with sudo",
        ),
    ];
    for (name, bad) in [
        ("--test-version-wait 4", "4"),
        ("--test-version-wait 121", "121"),
        ("--test-version-wait 05", "05"),
        ("--test-version-wait 0", "0"),
        ("--test-version-wait abc", "abc"),
        ("--test-version-wait empty", ""),
        ("--test-version-wait -5", "-5"),
    ] {
        let mut a = install(&p, &h);
        a.extend(["--test-version-wait".to_owned(), bad.to_owned()]);
        cases.push((name, a, user, "invalid --test-version-wait"));
    }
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

/// T18: both copies and the vpnc-wrapper (task 025) land at the pinned paths (core's constants
/// under the prefix), 0755, the copies with Homebrew's bytes; the fake Homebrew is left as it was.
#[test]
fn install_copies_openconnect_and_vpnc_script() {
    let env = Env::new();
    let brew_before = snapshot(&env.brew());
    assert_exit(&env.install(As::User), 0);
    assert_installed_tree(&env);
    for (path, pinned) in [
        (env.oc_bin(), ocui_core::openconnect::paths::OPENCONNECT),
        (env.oc_script(), ocui_core::openconnect::paths::VPNC_SCRIPT),
        (
            env.oc_wrapper(),
            ocui_core::openconnect::paths::VPNC_WRAPPER,
        ),
    ] {
        assert_eq!(path, env.path(pinned.trim_start_matches('/')));
        let meta = fs::symlink_metadata(&path).unwrap();
        assert!(meta.file_type().is_file());
        assert_eq!(meta.permissions().mode() & 0o7777, 0o755);
    }
    assert_eq!(snapshot(&env.brew()), brew_before);
    assert_eq!(env.stage_dirs(), 0, "the staging dir is removed");
}

/// T19: a symlink at the pinned openconnect path is unlinked (its target kept); a directory there
/// is left in place with exit 1 while the other paths are still removed.
#[test]
fn uninstall_handles_odd_shapes_at_the_pinned_copies() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    let target = env.tmp.path().join("oc-target");
    fs::write(&target, b"keep").unwrap();
    fs::remove_file(env.oc_bin()).unwrap();
    symlink(&target, env.oc_bin()).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.oc_bin()).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"keep");

    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::remove_file(env.oc_script()).unwrap();
    fs::create_dir(env.oc_script()).unwrap();
    fs::write(env.oc_script().join("keep"), b"keep").unwrap();
    let out = env.uninstall();
    assert_exit(&out, 1);
    assert!(stderr(&out).contains("is not a file"), "{}", stderr(&out));
    assert_eq!(fs::read(env.oc_script().join("keep")).unwrap(), b"keep");
    assert!(!env.oc_bin().exists());
    assert!(!env.bin().exists());

    // T28 (task 025): the same two shapes at the vpnc-wrapper path.
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::remove_file(env.oc_wrapper()).unwrap();
    symlink(&target, env.oc_wrapper()).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.oc_wrapper()).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"keep");

    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::remove_file(env.oc_wrapper()).unwrap();
    fs::create_dir(env.oc_wrapper()).unwrap();
    fs::write(env.oc_wrapper().join("keep"), b"keep").unwrap();
    let out = env.uninstall();
    assert_exit(&out, 1);
    assert!(stderr(&out).contains("is not a file"), "{}", stderr(&out));
    assert_eq!(fs::read(env.oc_wrapper().join("keep")).unwrap(), b"keep");
    assert!(!env.oc_script().exists());
    assert!(!env.bin().exists());
}

/// T29 (task 025, G5): the script copied with a missing, symlinked or directory
/// `vpnc-wrapper.sh` beside it refuses install (exit 2, its message) with and without
/// `--dry-run`, before any change: the tree unchanged, no `launchctl` or `chown` call, no
/// staging dir.
#[test]
fn install_refuses_a_bad_wrapper_source() {
    type Plant = fn(&Path);
    let rows: [(&str, Plant); 3] = [
        ("missing", |_| {}),
        ("a symlink", |dir| {
            let real = dir.join("real-wrapper.sh");
            fs::copy(repo().join("packaging/vpnc-wrapper.sh"), &real).unwrap();
            symlink(&real, dir.join("vpnc-wrapper.sh")).unwrap();
        }),
        ("a directory", |dir| {
            fs::create_dir(dir.join("vpnc-wrapper.sh")).unwrap();
        }),
    ];
    for (name, plant) in rows {
        for dry in [false, true] {
            let env = Env::new();
            let dir = env.tmp.path().join("pkg");
            fs::create_dir(&dir).unwrap();
            fs::copy(script(), dir.join("helper-install.sh")).unwrap();
            plant(&dir);
            let before = env.snapshot();
            let mut args = env.install_args();
            if dry {
                args.push("--dry-run".into());
            }
            let out = env
                .command(As::User, &[])
                .arg(dir.join("helper-install.sh"))
                .args(&args)
                .output()
                .unwrap();
            assert_exit(&out, 2);
            assert!(
                stderr(&out).contains("vpnc-wrapper missing, a symlink or not a regular file"),
                "{name}: {}",
                stderr(&out)
            );
            assert_eq!(env.snapshot(), before, "{name}");
            assert!(env.take_launchctl().is_empty(), "{name}");
            assert!(env.take_chown().is_empty(), "{name}");
            assert_eq!(env.stage_dirs(), 0, "{name}");
        }
    }
    // The pass side: the same copied script with a regular vpnc-wrapper.sh beside it installs.
    let env = Env::new();
    let dir = env.tmp.path().join("pkg");
    fs::create_dir(&dir).unwrap();
    fs::copy(script(), dir.join("helper-install.sh")).unwrap();
    fs::copy(
        repo().join("packaging/vpnc-wrapper.sh"),
        dir.join("vpnc-wrapper.sh"),
    )
    .unwrap();
    let out = env
        .command(As::User, &[])
        .arg(dir.join("helper-install.sh"))
        .args(env.install_args())
        .output()
        .unwrap();
    assert_exit(&out, 0);
    assert_installed_tree(&env);
}

type Setup = Box<dyn Fn(&Env) -> Vec<(String, String)>>;

/// T20: each refused openconnect / vpnc-script source exits 2 with its message, with and without
/// `--dry-run`: the prefix tree unchanged (fake Homebrew included), no `launchctl` or `chown`
/// call, the staging dir gone.
#[test]
#[allow(clippy::too_many_lines, reason = "one table row per refused source")]
fn install_refuses_missing_or_wrong_openconnect() {
    /// A full fake Homebrew-like tree at `dir` (bin/openconnect + etc/vpnc/vpnc-script) put first
    /// on `PATH`; only its location differs from the valid one, which stays planted.
    fn ahead(env: &Env, dir: &Path, path_entry: &str) -> Vec<(String, String)> {
        plant_brew(dir);
        vec![(
            "PATH".into(),
            format!(
                "{}:{path_entry}:{}:/usr/bin:/bin",
                env.stubs.display(),
                env.brew().join("bin").display()
            ),
        )]
    }
    let no_path = |env: &Env| -> Vec<(String, String)> {
        vec![(
            "PATH".into(),
            format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", env.stubs.display()),
        )]
    };
    let not_brew = "is not a Homebrew install (/opt/homebrew or /usr/local)";
    let not_cellar = "does not resolve into";
    let not_v9 = "is not v9.x";
    let no_script = "vpnc-script missing or not a regular file";
    let rows: Vec<(&str, Setup, &str)> = vec![
        (
            "no openconnect on PATH",
            Box::new(no_path),
            "openconnect not found on PATH",
        ),
        (
            "prints v8.20",
            Box::new(|e: &Env| {
                e.fake_prints(b"OpenConnect version v8.20\n");
                vec![]
            }),
            not_v9,
        ),
        (
            "prints v10.0",
            Box::new(|e: &Env| {
                e.fake_prints(b"OpenConnect version v10.0\n");
                vec![]
            }),
            not_v9,
        ),
        (
            "prints nothing",
            Box::new(|e: &Env| {
                e.fake_prints(b"");
                vec![]
            }),
            not_v9,
        ),
        (
            "exits 3",
            Box::new(|e: &Env| {
                e.fake_runs("printf 'OpenConnect version v9.21\\n'; exit 3");
                vec![]
            }),
            not_v9,
        ),
        (
            "vpnc-script missing",
            Box::new(|e: &Env| {
                fs::remove_file(e.brew().join("etc/vpnc/vpnc-script")).unwrap();
                vec![]
            }),
            no_script,
        ),
        (
            "vpnc-script is a directory",
            Box::new(|e: &Env| {
                let p = e.brew().join("etc/vpnc/vpnc-script");
                fs::remove_file(&p).unwrap();
                fs::create_dir(&p).unwrap();
                vec![]
            }),
            no_script,
        ),
        (
            "vpnc-script symlink outside the prefix",
            Box::new(|e: &Env| {
                let outside = e.tmp.path().join("elsewhere");
                fs::create_dir_all(&outside).unwrap();
                write_exec(&outside.join("vpnc-script"), FAKE_SCRIPT.as_bytes());
                let p = e.brew().join("etc/vpnc/vpnc-script");
                fs::remove_file(&p).unwrap();
                symlink(outside.join("vpnc-script"), &p).unwrap();
                vec![]
            }),
            no_script,
        ),
        (
            "~/bin ahead of Homebrew",
            Box::new(|e: &Env| {
                let home = e.tmp.path().join("home");
                ahead(e, &home, &home.join("bin").display().to_string())
            }),
            not_brew,
        ),
        (
            "MacPorts /opt/local",
            Box::new(|e: &Env| {
                let ports = e.path("opt/local");
                ahead(e, &ports, &ports.join("bin").display().to_string())
            }),
            not_brew,
        ),
        (
            "/tmp/x/bin",
            Box::new(|e: &Env| {
                let x = e.tmp.path().join("x");
                ahead(e, &x, &x.join("bin").display().to_string())
            }),
            not_brew,
        ),
        (
            "relative PATH entry",
            Box::new(|e: &Env| {
                // The script runs with the Env's tmp dir as cwd.
                let x = e.tmp.path().join("rel");
                let mut v = ahead(e, &x, "rel/bin");
                v.push(("CWD".into(), e.tmp.path().display().to_string()));
                v
            }),
            not_brew,
        ),
        (
            "openconnect dir with a space",
            Box::new(|e: &Env| {
                let x = e.tmp.path().join("a b");
                ahead(e, &x, &x.join("bin").display().to_string())
            }),
            not_brew,
        ),
        (
            "bin/openconnect symlinked outside Cellar",
            Box::new(|e: &Env| {
                let outside = e.tmp.path().join("elsewhere");
                fs::create_dir_all(&outside).unwrap();
                write_exec(&outside.join("openconnect"), FAKE_OC.as_bytes());
                let link = e.brew().join("bin/openconnect");
                fs::remove_file(&link).unwrap();
                symlink(outside.join("openconnect"), &link).unwrap();
                vec![]
            }),
            not_cellar,
        ),
        (
            "bin/openconnect symlinked into another Cellar formula",
            Box::new(|e: &Env| {
                let other = e.brew().join("Cellar/other/1/bin");
                fs::create_dir_all(&other).unwrap();
                write_exec(&other.join("openconnect"), FAKE_OC.as_bytes());
                let link = e.brew().join("bin/openconnect");
                fs::remove_file(&link).unwrap();
                symlink("../Cellar/other/1/bin/openconnect", &link).unwrap();
                vec![]
            }),
            not_cellar,
        ),
        (
            "Cellar openconnect not executable",
            Box::new(|e: &Env| {
                fs::set_permissions(e.brew_oc(), fs::Permissions::from_mode(0o644)).unwrap();
                vec![]
            }),
            not_cellar,
        ),
    ];
    for (name, setup, want) in rows {
        for dry in [false, true] {
            let env = Env::new();
            let extra = setup(&env);
            let before = env.snapshot();
            let mut args = env.install_args();
            if dry {
                args.push("--dry-run".into());
            }
            let mut cmd = env.command(As::Root(Some("501")), &[]);
            for (k, v) in &extra {
                if k == "CWD" {
                    cmd.current_dir(v);
                } else {
                    cmd.env(k, v);
                }
            }
            let start = std::time::Instant::now();
            let out = cmd.arg(script()).args(&args).output().unwrap();
            let label = format!("{name} (dry run {dry})");
            assert_eq!(out.status.code(), Some(2), "{label}: {}", stderr(&out));
            assert!(stderr(&out).contains(want), "{label}: {}", stderr(&out));
            // Far below the 60 s `--test-version-wait`: no row waits on the version limit.
            assert!(
                start.elapsed() < std::time::Duration::from_secs(30),
                "{label}: slow"
            );
            assert_eq!(env.snapshot(), before, "{label}: the tree changed");
            assert!(
                env.take_launchctl().is_empty(),
                "{label}: launchctl was called"
            );
            assert!(env.take_chown().is_empty(), "{label}: chown was called");
            assert_eq!(env.stage_dirs(), 0, "{label}: the staging dir is left");
        }
    }
}

/// Kills the `sleep 3600` a timed-out fake forked, when the test ends (also on a failed assert).
struct KillOnDrop(PathBuf);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(pid) = fs::read_to_string(&self.0)
            .ok()
            .and_then(|t| t.trim().parse::<i32>().ok())
        {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
    }
}

/// §13.7 (task 005.01): with the script's own 5 s limit, a `--version` that blocks is refused at
/// the limit (exit 2, "did not finish within 5 s", ≥ 5 s and < 30 s), changes nothing, and the
/// fake (one pid through `env -i` and `exec`) is killed and reaped. The "forks a child" row: the
/// refusal still comes at the limit; the child is not killed by the script (known limit) and the
/// test kills it. Both under `--dry-run` too. The hold (3600 s) can't end inside any load.
#[test]
fn install_version_deadline_refuses_and_kills_the_fake() {
    for forks in [false, true] {
        for dry in [false, true] {
            let env = Env::new();
            let vpid = env.tmp.path().join("vpid");
            let gpid = env.tmp.path().join("gpid");
            let _guard = KillOnDrop(gpid.clone());
            let child = if forks {
                format!("/bin/sleep 3600 & echo $! > '{}'; ", gpid.display())
            } else {
                String::new()
            };
            env.fake_runs(&format!(
                "echo $$ > '{}'; {child}printf 'OpenConnect version v9.21\\n'; exec /bin/sleep 3600",
                vpid.display()
            ));
            let before = env.snapshot();
            let mut args = env.install_args_default_wait();
            if dry {
                args.push("--dry-run".into());
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let label = format!("forks {forks}, dry run {dry}");
            let start = std::time::Instant::now();
            let out = env.run(&args, As::User, &[]);
            let took = start.elapsed();
            assert_eq!(out.status.code(), Some(2), "{label}: {}", stderr(&out));
            assert!(
                stderr(&out).contains("did not finish within 5 s"),
                "{label}: {}",
                stderr(&out)
            );
            assert!(
                took >= std::time::Duration::from_secs(5),
                "{label}: {took:?}"
            );
            assert!(
                took < std::time::Duration::from_secs(30),
                "{label}: {took:?}"
            );
            assert_eq!(env.snapshot(), before, "{label}: the tree changed");
            assert!(
                env.take_launchctl().is_empty(),
                "{label}: launchctl was called"
            );
            assert_eq!(env.stage_dirs(), 0, "{label}: the staging dir is left");
            let pid: i32 = fs::read_to_string(&vpid).unwrap().trim().parse().unwrap();
            assert_eq!(
                nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
                Err(nix::errno::Errno::ESRCH),
                "{label}: the timed-out fake {pid} still runs"
            );
        }
    }
}

/// T9 (task 005.01): a `--version` that takes 7 s (past the script's own 5 s limit) installs
/// under [`Env::install_args`]'s 60 s `--test-version-wait`. Red without it: exit 2 "did not
/// finish within 5 s".
#[test]
fn slow_version_within_test_wait_installs() {
    let env = Env::new();
    env.fake_runs("/bin/sleep 7; printf 'OpenConnect version v9.21\\n'");
    assert_exit(&env.install(As::User), 0);
    assert_installed_tree(&env);
}

/// T7 (task 005.01): `--test-version-wait` accepts both ends, 5 and 120, with `--prefix`.
#[test]
fn test_version_wait_bounds() {
    for wait in ["5", "120"] {
        let env = Env::new();
        let mut args = env.install_args_default_wait();
        args.extend(["--test-version-wait".to_owned(), wait.to_owned()]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_exit(&env.run(&args, As::User, &[]), 0);
        assert_installed_tree(&env);
    }
}

/// T21: the script's first-line rule matches `ocui_core::openconnect::version` on the shared
/// table, plus the flood and 4096-byte boundary rows.
#[test]
fn version_rule_matches_core() {
    fn line_of(len: usize) -> Vec<u8> {
        let mut v = b"OpenConnect version v9.21 ".to_vec();
        v.resize(len, b'x');
        v
    }
    let mut rows: Vec<(Vec<u8>, bool)> = ocui_test_support::OPENCONNECT_VERSION_SHAPES
        .iter()
        .map(|(out, want)| (out.to_vec(), want.is_some()))
        .collect();
    let mut tail = b"OpenConnect version v9.21\n".to_vec();
    tail.resize(1 << 20, b'x');
    rows.push((tail, true));
    rows.push((vec![b'x'; 8192], false));
    let mut l4095 = line_of(4095);
    l4095.push(b'\n');
    rows.push((l4095, true));
    rows.push((line_of(4096), true));
    let mut l4096n = line_of(4096);
    l4096n.push(b'\n');
    rows.push((l4096n, false));
    rows.push((line_of(4097), false));
    for (out, ok) in rows {
        let env = Env::new();
        env.fake_prints(&out);
        let mut args = env.install_args();
        args.push("--dry-run".into());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let res = env.run(&args, As::User, &[]);
        let shown = String::from_utf8_lossy(&out[..out.len().min(60)]).into_owned();
        assert_eq!(
            res.status.code(),
            Some(if ok { 0 } else { 2 }),
            "{shown:?} ({} bytes): {}",
            out.len(),
            stderr(&res)
        );
    }
}

/// T22 (§8 Intel Mac): a Homebrew at `/usr/local` (and none at `/opt/homebrew`) is used.
#[test]
fn install_resolves_a_usr_local_layout() {
    let env = Env::new();
    fs::remove_dir_all(env.brew()).unwrap();
    let local = env.path("usr/local");
    plant_brew(&local);
    write_exec(
        &local.join(CELLAR_BIN).join("openconnect"),
        b"#!/bin/bash\nprintf 'OpenConnect version v9.12 intel\\n'\n",
    );
    let path = format!(
        "{}:{}:/usr/bin:/bin",
        env.stubs.display(),
        local.join("bin").display()
    );
    let args = env.install_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_exit(&env.run(&args, As::User, &[("PATH", &path)]), 0);
    assert_eq!(
        fs::read(env.oc_bin()).unwrap(),
        fs::read(local.join(CELLAR_BIN).join("openconnect")).unwrap()
    );
    assert_eq!(fs::read(env.oc_script()).unwrap(), FAKE_SCRIPT.as_bytes());
}

/// T23: a reinstall copies the new Homebrew build; a refused one leaves the pinned copy as it was.
#[test]
fn reinstall_replaces_the_pinned_copy() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    env.fake_runs("printf 'OpenConnect version v9.22\\n' # upgraded");
    assert_exit(&env.install(As::User), 0);
    let upgraded = fs::read(env.brew_oc()).unwrap();
    assert_eq!(fs::read(env.oc_bin()).unwrap(), upgraded);
    env.fake_runs("printf 'OpenConnect version v8.20\\n'");
    assert_exit(&env.install(As::User), 2);
    assert_eq!(
        fs::read(env.oc_bin()).unwrap(),
        upgraded,
        "kept after a refusal"
    );
}

/// `make helper-install` builds only the Helper (no bundle) and runs the script under sudo.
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
    for absent in ["bundle.sh", "codesign", "make bundle"] {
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
/// Homebrew sources, or on the pinned copies of an earlier install. Existing parents are left as
/// they were.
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
            "ACL on the Homebrew sources",
            |env| {
                add_acl(&env.brew_oc(), "everyone allow write");
                add_acl(
                    &env.brew().join("etc/vpnc/vpnc-script"),
                    "everyone allow write",
                );
            },
            false,
        ),
        (
            "ACL on the pinned copies of an earlier install",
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
            env.oc_bin(),
            env.oc_script(),
            env.oc_wrapper(),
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
