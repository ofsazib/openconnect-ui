//! Task 020 T21–T23: the real launcher against the fake openconnect in a `FakeDir`.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::sys::signal::kill;
use nix::unistd::geteuid;
use ocui_core::openconnect::PinReason;
use ocui_core::openconnect::sso::authenticate_args;
use ocui_core::profile::{
    PinnedProfile, Profile, ProfileFields, ProfileId, ProfileInput, SsoProfile,
};
use ocui_test_support::fake::{FAKE_WAIT, FakeDir};
use tokio::io::AsyncReadExt as _;

use super::*;

const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

fn args() -> AuthArgs {
    let fields = ProfileFields::parse(&ProfileInput {
        name: "Work".into(),
        server_url: "https://vpn.example.com".into(),
        username: "u".into(),
        server_fingerprint: Some(PIN.into()),
        auth: Some("sso".into()),
        ..ProfileInput::default()
    })
    .unwrap();
    let p = PinnedProfile::try_from(Profile::new(ProfileId::new_v4(), fields)).unwrap();
    authenticate_args(&SsoProfile::try_from(p).unwrap())
}

fn euid() -> u32 {
    geteuid().as_raw()
}

/// T21 (AC3, §13): the fake records exactly the 8 tokens, an environment of `PATH` only, the
/// user's uid and the pinned path; its stdout reaches the reader.
#[tokio::test]
async fn fake_records_exact_argv_env_and_user() {
    let fake = FakeDir::new(&["output", "exit=0"]);
    fake.set_output(b"COOKIE='abc'\n", b"stderr line\n");
    let launcher = PinnedLauncher::in_dir(&fake.pins(), euid());
    let a = args();
    let mut child = launcher.launch(&a, &KillCell::default()).unwrap();
    let mut out = Vec::new();
    child.stdout.read_to_end(&mut out).await.unwrap();
    assert_eq!(out, b"COOKIE='abc'\n");
    let pid = fake.wait_for("printed");
    let r = fake.record(pid);
    let want: Vec<OsString> = a.tokens().iter().map(OsString::from).collect();
    assert_eq!(r.argv, want);
    assert_eq!(
        r.env_without_coverage(),
        vec![OsString::from("PATH=/usr/bin:/bin:/usr/sbin:/sbin")]
    );
    let owner = fs::metadata(
        fake.root()
            .join("records")
            .join(pid.to_string())
            .join("argv"),
    )
    .unwrap()
    .uid();
    assert_eq!(owner, euid(), "runs as the user");
    assert_eq!(
        fs::canonicalize(&r.exe).unwrap(),
        fs::canonicalize(fake.openconnect()).unwrap()
    );
}

/// T22 (§8b Guard 1): each refused binary shape starts nothing.
#[tokio::test]
async fn refused_binary_shapes_start_nothing() {
    type Setup = fn(&FakeDir) -> u32;
    let rows: Vec<(&str, Setup, PinReason)> = vec![
        (
            "symlink",
            |f| {
                let real = f.root().join("real-openconnect");
                fs::rename(f.openconnect(), &real).unwrap();
                std::os::unix::fs::symlink(&real, f.openconnect()).unwrap();
                euid()
            },
            PinReason::Symlink,
        ),
        (
            "not root-owned (owner 0 required)",
            |_| 0,
            PinReason::NotRootOwned,
        ),
        (
            "group-writable",
            |f| {
                fs::set_permissions(f.openconnect(), fs::Permissions::from_mode(0o775)).unwrap();
                euid()
            },
            PinReason::Writable,
        ),
        (
            "world-writable",
            |f| {
                fs::set_permissions(f.openconnect(), fs::Permissions::from_mode(0o757)).unwrap();
                euid()
            },
            PinReason::Writable,
        ),
        (
            "parent group-writable",
            |f| {
                fs::set_permissions(f.pins().join("bin"), fs::Permissions::from_mode(0o775))
                    .unwrap();
                euid()
            },
            PinReason::ParentWritable,
        ),
        (
            "missing",
            |f| {
                fs::remove_file(f.openconnect()).unwrap();
                euid()
            },
            PinReason::Missing,
        ),
        (
            "FIFO (a kind made here)",
            |f| {
                fs::remove_file(f.openconnect()).unwrap();
                nix::unistd::mkfifo(&f.openconnect(), nix::sys::stat::Mode::S_IRWXU).unwrap();
                euid()
            },
            PinReason::NotRegular,
        ),
        (
            "ACL entry",
            |f| {
                let ok = std::process::Command::new("/bin/chmod")
                    .args(["+a", "everyone deny delete"])
                    .arg(f.openconnect())
                    .status()
                    .unwrap()
                    .success();
                assert!(ok, "chmod +a failed");
                euid()
            },
            PinReason::Acl,
        ),
    ];
    for (name, setup, want) in rows {
        let fake = FakeDir::new(&["exit=0"]);
        let owner = setup(&fake);
        let launcher = PinnedLauncher::in_dir(&fake.pins(), owner);
        let got = launcher.launch(&args(), &KillCell::default());
        assert_eq!(got.err(), Some(LaunchError::Unavailable(want)), "{name}");
        assert_eq!(
            fake.spawned(),
            Vec::<u32>::new(),
            "{name}: a process started"
        );
    }
}

/// G6 with the real launcher: a closed cell spawns nothing.
#[tokio::test]
async fn closed_cell_spawns_nothing() {
    let fake = FakeDir::new(&["exit=0"]);
    let launcher = PinnedLauncher::in_dir(&fake.pins(), euid());
    let cell = KillCell::default();
    cell.close();
    assert_eq!(
        launcher.launch(&args(), &cell).err(),
        Some(LaunchError::Closed)
    );
    assert_eq!(fake.spawned(), Vec::<u32>::new());
}

async fn gone(pid: u32) -> bool {
    let end = Instant::now() + FAKE_WAIT;
    let pid = nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap());
    while Instant::now() < end {
        if kill(pid, None) == Err(Errno::ESRCH) {
            return true;
        }
        // Killed but not reaped yet (its `Child` is still held): a zombie.
        let stat = std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        if String::from_utf8_lossy(&stat.stdout)
            .trim_start()
            .starts_with('Z')
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

/// T23 (§4c): dropping the child kills it; `close` of its cell kills it too (gone, or a
/// zombie until its `Child` is dropped).
#[tokio::test]
async fn dropping_the_child_or_closing_the_cell_kills_it() {
    let fake = FakeDir::new(&["output"]);
    fake.set_output(b"HOST='x'\n", b"");
    let launcher = PinnedLauncher::in_dir(&fake.pins(), euid());
    let child = launcher.launch(&args(), &KillCell::default()).unwrap();
    let pid = fake.wait_for("printed");
    drop(child);
    assert!(gone(pid).await, "the child outlived its drop");

    let fake = FakeDir::new(&["output"]);
    fake.set_output(b"HOST='x'\n", b"");
    let launcher = PinnedLauncher::in_dir(&fake.pins(), euid());
    let cell = KillCell::default();
    let child = launcher.launch(&args(), &cell).unwrap();
    let pid = fake.wait_for("printed");
    cell.close();
    assert!(gone(pid).await, "the child outlived close");
    drop(child);
}

/// T24 (task 031, D13): the production launcher checks the copy's `bin/openconnect`, owner root.
#[test]
fn production_launcher_names_the_copy() {
    let p = PinnedLauncher::production();
    assert_eq!(
        p.path,
        Path::new(
            "/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/bin/openconnect"
        )
    );
    assert_eq!(p.owner, 0);
}
