//! `packaging/helper-install.sh` under `--prefix <tmp>` with stub `launchctl`, `chown` and `id`
//! first on `PATH` (no root), `packaging/bundle-id.sh`, and the `make helper-install` recipe.
//!
//! The stub `launchctl` appends its arguments to `$STUB_LOG` and keeps "loaded" as the file
//! `$STUB_STATE` (`bootstrap` creates it, `bootout` removes it unless `STUB_STICKY` is set,
//! `print` exits 0 when it exists, else 113); `bootstrap` exits 5 when `STUB_FAIL_BOOTSTRAP` is
//! set. The stub `chown` appends its arguments to `$STUB_CHOWN_LOG`. The stub `id -u` prints
//! `$STUB_EUID` when set (0 = "running as root"), else runs `/usr/bin/id`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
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

/// The installed tree: the three parents, the log dir, the binary and the plist, nothing else.
fn assert_installed_tree(env: &Env) {
    let tree = env.snapshot();
    let keys: Vec<(&str, char, u32)> = tree.iter().map(|(k, v)| (k.as_str(), v.0, v.1)).collect();
    let bin = format!("Library/PrivilegedHelperTools/{ID}.helper");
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
    ];
    want.sort_unstable();
    assert_eq!(keys, want);
    assert_eq!(
        fs::read(env.bin()).unwrap(),
        fs::read(&env.helper).unwrap(),
        "the installed binary is the given one"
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
    // On a second run the parents exist: only the log dir and the two new files are chowned.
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

/// Binds a socket in a short temp dir (the prefix path is too long for `sun_path`) and moves it
/// to `dest`.
fn plant_socket(dest: &Path) {
    let short = tempfile::tempdir_in("/tmp").unwrap();
    let path = short.path().join("s");
    drop(UnixListener::bind(&path).unwrap());
    fs::rename(&path, dest).unwrap();
}

#[test]
fn uninstall_removes_exactly_three_paths() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    plant_siblings(&env);
    fs::create_dir_all(env.sock_dir()).unwrap();
    plant_socket(&env.sock_dir().join("helper.sock"));
    let mut want = env.snapshot();
    for rel in [
        format!("Library/PrivilegedHelperTools/{ID}.helper"),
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
fn uninstall_leaves_a_socket_dir_with_other_content() {
    let env = Env::new();
    assert_exit(&env.install(As::User), 0);
    fs::create_dir_all(env.sock_dir()).unwrap();
    fs::write(env.sock_dir().join("other"), b"keep").unwrap();
    let out = env.uninstall();
    assert_exit(&out, 1);
    assert!(
        stderr(&out).contains("holds more than helper.sock"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fs::read(env.sock_dir().join("other")).unwrap(), b"keep");
    assert!(!env.bin().exists());
    assert!(!env.plist().exists());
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
fn uninstall_unlinks_symlinked_socket_dir() {
    let env = Env::new();
    let outside = env.tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    fs::create_dir_all(env.path("var/run")).unwrap();
    symlink(&outside, env.sock_dir()).unwrap();
    assert_exit(&env.uninstall(), 0);
    assert!(fs::symlink_metadata(env.sock_dir()).is_err());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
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
    for want in [
        "+ mkdir -p ",
        "+ cp ",
        "+ plutil -create xml1 ",
        "+ plutil -lint ",
        "+ chmod 0755 ",
        "+ chmod 0644 ",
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
            v(&["install", "--bundle-id", ID, "--helper-bin", &h]),
            user,
            "run it with sudo",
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
