//! Task 029.01 RM-*: the fixed deletion targets, their order, idempotence, symlinks, the stop
//! flag and the races with `uninstall.sh`.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ocui_core::BUNDLE_ID;
use ocui_core::self_removal::{RemovalPaths, Target};

use super::{remove_files, spawn_bootout};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Plants every target under `root` (a directory per `Entry` target where it fits).
fn plant(root: &Path) -> RemovalPaths {
    let p = RemovalPaths::under(root);
    let data = p.path(Target::DataDir);
    fs::create_dir_all(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    for t in [
        Target::KillSwitchState,
        Target::KillSwitchStateNew,
        Target::InstalledBy,
        Target::InstalledByNew,
    ] {
        fs::write(p.path(t), "x").unwrap();
    }
    let copy = p.path(Target::Copy);
    fs::create_dir_all(copy.join("bin")).unwrap();
    fs::write(copy.join("bin/openconnect"), "oc").unwrap();
    fs::write(p.path(Target::CopyNew), "new").unwrap();
    fs::create_dir_all(p.path(Target::CopyOld).join("lib")).unwrap();
    let plist = p.path(Target::Plist);
    fs::create_dir_all(plist.parent().unwrap()).unwrap();
    fs::write(&plist, "plist").unwrap();
    fs::write(p.path(Target::HelperBinary), "bin").unwrap();
    p
}

fn all_gone(p: &RemovalPaths) -> bool {
    p.targets()
        .iter()
        .all(|(_, path)| fs::symlink_metadata(path).is_err())
}

fn run_all(p: &RemovalPaths) -> super::RemovalReport {
    remove_files(p, &mut |_| true)
}

/// RM `only_the_fixed_targets_are_deleted` (§8b, G3, §13.7).
#[test]
fn only_the_fixed_targets_are_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let p = plant(r);
    assert_eq!(p.targets().len(), 11);
    // A path the record could name, and a stranger in the data dir, stay.
    let planted = r.join("planted.app");
    fs::create_dir(&planted).unwrap();
    fs::write(planted.join("file"), "keep").unwrap();
    let keep = p.path(Target::DataDir).join("keep");
    fs::write(&keep, "keep").unwrap();
    let sibling = r.join(format!("Library/PrivilegedHelperTools/{BUNDLE_ID}.other"));
    fs::write(&sibling, "keep").unwrap();
    let report = run_all(&p);
    assert_eq!(report.left_in_place, 1, "the data dir with `keep`");
    assert_eq!(report.failed, 0);
    assert_eq!(report.stopped_at, None);
    assert_eq!(fs::read_to_string(planted.join("file")).unwrap(), "keep");
    assert_eq!(fs::read_to_string(&keep).unwrap(), "keep");
    assert_eq!(fs::read_to_string(&sibling).unwrap(), "keep");
    for (t, path) in p.targets() {
        if t != Target::DataDir {
            assert!(fs::symlink_metadata(&path).is_err(), "{t:?}");
        }
    }
}

/// RM `removal_is_idempotent_from_every_step` (AC6, §13.8): with the first `k` targets
/// already gone (a Helper killed after step `k`), a run removes the rest.
#[test]
fn removal_is_idempotent_from_every_step() {
    for k in 0..=11 {
        let tmp = tempfile::tempdir().unwrap();
        let p = plant(tmp.path());
        let mut step = 0;
        let first = remove_files(&p, &mut |_| {
            step += 1;
            step <= k
        });
        if k < 11 {
            assert_eq!(first.stopped_at, Some(Target::ORDER[k]), "k={k}");
        }
        let report = run_all(&p);
        assert_eq!(report.left_in_place, 0, "k={k}");
        assert_eq!(report.failed, 0, "k={k}");
        assert!(all_gone(&p), "k={k}");
    }
    let tmp = tempfile::tempdir().unwrap();
    let report = run_all(&RemovalPaths::under(tmp.path()));
    assert_eq!(report, super::RemovalReport::default());
}

/// RM `removal_order` (AC6, D7): `go_on` sees the targets in the fixed order.
#[test]
fn removal_order() {
    let tmp = tempfile::tempdir().unwrap();
    let p = plant(tmp.path());
    let mut seen = Vec::new();
    remove_files(&p, &mut |t| {
        seen.push(t);
        true
    });
    assert_eq!(seen, Target::ORDER);
}

/// RM `stop_flag_skips_the_remaining_steps` (F4): stopped after the plist step, the binary,
/// the record and the directories stay.
#[test]
fn stop_flag_skips_the_remaining_steps() {
    let tmp = tempfile::tempdir().unwrap();
    let p = plant(tmp.path());
    let mut ran = Vec::new();
    let report = remove_files(&p, &mut |t| {
        if t == Target::HelperBinary {
            return false;
        }
        ran.push(t);
        true
    });
    assert_eq!(report.stopped_at, Some(Target::HelperBinary));
    assert_eq!(ran.last(), Some(&Target::Plist));
    assert!(fs::symlink_metadata(p.path(Target::Plist)).is_err());
    for t in [Target::HelperBinary, Target::InstalledBy, Target::DataDir] {
        assert!(fs::symlink_metadata(p.path(t)).is_ok(), "{t:?}");
    }
}

/// RM `symlink_targets_are_unlinked_not_followed` (§8b).
#[test]
fn symlink_targets_are_unlinked_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let p = plant(r);
    let outside = r.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("f"), "keep").unwrap();
    for t in [Target::Plist, Target::HelperBinary, Target::KillSwitchState] {
        fs::remove_file(p.path(t)).unwrap();
        symlink(outside.join("f"), p.path(t)).unwrap();
    }
    fs::remove_dir_all(p.path(Target::Copy)).unwrap();
    symlink(&outside, p.path(Target::Copy)).unwrap();
    // A symlink inside the copy tree.
    fs::create_dir_all(p.path(Target::CopyOld)).unwrap();
    symlink(&outside, p.path(Target::CopyOld).join("link")).unwrap();
    let report = run_all(&p);
    assert_eq!(report.failed, 0);
    assert!(all_gone(&p));
    assert_eq!(fs::read_to_string(outside.join("f")).unwrap(), "keep");
}

/// §8b (G3): a symlinked parent directory is not followed: the targets below it stay where the
/// link points; the link itself (an `EmptyDir` target) is unlinked.
#[test]
fn symlinked_parent_dirs_are_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let p = RemovalPaths::under(r);
    let elsewhere = r.join("elsewhere");
    fs::create_dir_all(elsewhere.join("openconnect")).unwrap();
    fs::write(elsewhere.join("openconnect/x"), "keep").unwrap();
    fs::write(elsewhere.join("installed-by.toml"), "keep").unwrap();
    for t in [Target::CopyDir, Target::DataDir] {
        fs::create_dir_all(p.path(t).parent().unwrap()).unwrap();
        symlink(&elsewhere, p.path(t)).unwrap();
    }
    let report = run_all(&p);
    assert_eq!(report.failed, 0);
    assert_eq!(
        fs::read_to_string(elsewhere.join("openconnect/x")).unwrap(),
        "keep"
    );
    assert_eq!(
        fs::read_to_string(elsewhere.join("installed-by.toml")).unwrap(),
        "keep"
    );
    assert!(fs::symlink_metadata(p.path(Target::CopyDir)).is_err());
    assert!(fs::symlink_metadata(p.path(Target::DataDir)).is_err());
}

/// A directory where a file target is expected is left in place.
#[test]
fn directory_at_a_file_target_is_left_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let p = plant(tmp.path());
    fs::remove_file(p.path(Target::Plist)).unwrap();
    fs::create_dir(p.path(Target::Plist)).unwrap();
    let report = run_all(&p);
    assert_eq!(report.left_in_place, 1);
    assert!(p.path(Target::Plist).is_dir());
}

const LAUNCHCTL_LOG: &str = "#!/bin/bash\nprintf '%s\\n' \"$*\" >> \"$0.log\"\n";

/// RM `removal_order` (bootout part): the bootout runs `<launchctl> bootout system/<label>`
/// with an empty environment.
#[test]
fn bootout_argv_and_environment() {
    let tmp = tempfile::tempdir().unwrap();
    let launchctl = tmp.path().join("launchctl");
    fs::write(
        &launchctl,
        "#!/bin/bash\nprintf '%s|%s\\n' \"$*\" \"$(/usr/bin/env | /usr/bin/grep -v '^PWD=\\|^SHLVL=\\|^_=' | /usr/bin/tr '\\n' ' ')\" >> \"$0.log\"\n",
    )
    .unwrap();
    fs::set_permissions(&launchctl, fs::Permissions::from_mode(0o755)).unwrap();
    spawn_bootout(&launchctl, &RemovalPaths::label()).unwrap();
    let log = tmp.path().join("launchctl.log");
    let line = wait_file(&log);
    assert_eq!(line, format!("bootout system/{BUNDLE_ID}.helper|\n"));
    assert!(spawn_bootout(&tmp.path().join("missing"), "x").is_err());
}

/// Polls `path` until it holds a full line (the bootout child is not awaited).
fn wait_file(path: &Path) -> String {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Ok(s) = fs::read_to_string(path)
            && s.ends_with('\n')
        {
            return s;
        }
        assert!(std::time::Instant::now() < end, "no line in {path:?}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A stub dir with a `launchctl` that logs; `print` says "not loaded".
fn stubs(tmp: &Path, launchctl: &str) -> PathBuf {
    let d = tmp.join("stubs");
    fs::create_dir(&d).unwrap();
    fs::write(d.join("launchctl"), launchctl).unwrap();
    fs::set_permissions(d.join("launchctl"), fs::Permissions::from_mode(0o755)).unwrap();
    d
}

fn uninstall_cmd(prefix: &Path, stubs: &Path) -> Command {
    let mut c = Command::new("/bin/bash");
    c.arg(repo().join("packaging/helper-install.sh"))
        .args(["uninstall", "--bundle-id", BUNDLE_ID, "--prefix"])
        .arg(prefix)
        .env_clear()
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", stubs.display()),
        )
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    c
}

/// RM `removal_racing_uninstall_script` (§13.9, Helper first): the removal is held after its
/// first step while `uninstall.sh` runs to its end; then it goes on: both end clean and every
/// target is gone.
#[test]
fn removal_racing_uninstall_script() {
    let tmp = tempfile::tempdir().unwrap();
    let prefix = tmp.path().join("root");
    fs::create_dir(&prefix).unwrap();
    let p = plant(&prefix);
    let stubs = stubs(
        tmp.path(),
        &format!("{LAUNCHCTL_LOG}[ \"$1\" = print ] && exit 113\nexit 0\n"),
    );
    let mut script_exit = None;
    let report = remove_files(&p, &mut |t| {
        if t == Target::KillSwitchStateNew {
            let out = uninstall_cmd(&prefix, &stubs).output().unwrap();
            script_exit = Some((
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ));
        }
        true
    });
    let (code, stderr) = script_exit.unwrap();
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(report.failed, 0);
    assert_eq!(report.left_in_place, 0);
    assert!(all_gone(&p));
}

/// RM `uninstall_script_racing_removal` (§13.9, script first): the script is held in its
/// `launchctl bootout` (the job "loaded") while the removal runs to its end; then the script
/// goes on and ends 0 with every target gone.
#[test]
fn uninstall_script_racing_removal() {
    let tmp = tempfile::tempdir().unwrap();
    let prefix = tmp.path().join("root");
    fs::create_dir(&prefix).unwrap();
    let p = plant(&prefix);
    let gate = tmp.path().join("gate");
    nix::unistd::mkfifo(&gate, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let entered = tmp.path().join("entered");
    let loaded = tmp.path().join("loaded");
    fs::write(&loaded, "").unwrap();
    let stub = format!(
        "{LAUNCHCTL_LOG}case \"$1\" in\nprint) [ -e '{l}' ] && exit 0; exit 113 ;;\nbootout) : > '{e}'; read -r _ < '{g}'; rm -f '{l}'; exit 0 ;;\nesac\nexit 0\n",
        l = loaded.display(),
        e = entered.display(),
        g = gate.display()
    );
    let stubs = stubs(tmp.path(), &stub);
    let child = uninstall_cmd(&prefix, &stubs).spawn().unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !entered.exists() {
        assert!(
            std::time::Instant::now() < end,
            "the script never reached bootout"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let report = run_all(&p);
    assert_eq!(report.failed, 0);
    assert!(all_gone(&p));
    fs::OpenOptions::new()
        .write(true)
        .open(&gate)
        .unwrap()
        .write_all(b"go\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(all_gone(&p));
}
