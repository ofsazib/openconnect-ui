//! Task 029.01 SC-*: the check, its timer, the peer-seen signal and the removal's kill-switch
//! step.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use ocui_core::BUNDLE_ID;
use ocui_core::self_removal::{INSTALLED_BY, RemovalPaths, Target, WallSecs, decode};
use ocui_test_support::capture_logs;
use ocui_test_support::fake_pf::FakePf;
use tokio::sync::oneshot;

use super::*;
use crate::killswitch::{self, KillSwitchConfig};

const W0: u64 = 1_800_000_000;
const H: u64 = 3600;

fn me() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// A test root with the data dir (0700) and a record naming `<root>/Apps/OpenConnect UI.app`,
/// created when `app` is set; `extra` is appended to the record.
fn root_with(app: bool, extra: &str) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let data = RemovalPaths::under(&root).data_dir();
    fs::create_dir_all(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    let app_path = root.join("Apps/OpenConnect UI.app");
    if app {
        fs::create_dir_all(&app_path).unwrap();
    }
    let rec = data.join(INSTALLED_BY);
    fs::write(
        &rec,
        format!(
            "app_path = {:?}\nbundle_id = \"{BUNDLE_ID}\"\n{extra}",
            app_path.to_str().unwrap()
        ),
    )
    .unwrap();
    fs::set_permissions(&rec, fs::Permissions::from_mode(0o644)).unwrap();
    (tmp, root)
}

fn config(root: &Path) -> SelfCheckConfig {
    SelfCheckConfig::Test {
        root: root.to_path_buf(),
        owner: me(),
    }
}

fn app(root: &Path) -> PathBuf {
    root.join("Apps/OpenConnect UI.app")
}

fn record_bytes(root: &Path) -> Vec<u8> {
    fs::read(RemovalPaths::under(root).path(Target::InstalledBy)).unwrap()
}

fn stored(root: &Path) -> Option<WallSecs> {
    decode(&record_bytes(root)).unwrap().missing_since
}

fn at(check: &mut SelfCheck, offset: u64) -> Outcome {
    check.check_once(WallSecs(W0 + offset), Duration::from_secs(offset))
}

/// SC `check_once_writes_and_clears_missing_since` (AC3, §13.6).
#[test]
fn check_once_writes_and_clears_missing_since() {
    let (_tmp, root) = root_with(true, "");
    let mut check = SelfCheck::new(config(&root), Arc::default());
    let before = record_bytes(&root);
    assert_eq!(at(&mut check, 0), Outcome::Kept);
    assert_eq!(
        record_bytes(&root),
        before,
        "a found copy with no timer writes nothing"
    );
    fs::remove_dir(app(&root)).unwrap();
    assert_eq!(at(&mut check, 10), Outcome::Started);
    assert_eq!(stored(&root), Some(WallSecs(W0 + 10)));
    let rec = decode(&record_bytes(&root)).unwrap();
    assert_eq!(rec.app_path.as_path(), app(&root));
    assert_eq!(at(&mut check, 20), Outcome::Waiting);
    fs::create_dir(app(&root)).unwrap();
    assert_eq!(at(&mut check, 30), Outcome::Reset);
    assert_eq!(stored(&root), None);
    let m = fs::metadata(RemovalPaths::under(&root).path(Target::InstalledBy)).unwrap();
    assert_eq!(m.mode() & 0o7777, 0o644);
    // 24 h of no copy → Remove, with nothing written after the decision.
    fs::remove_dir(app(&root)).unwrap();
    assert_eq!(at(&mut check, 40), Outcome::Started);
    assert_eq!(at(&mut check, 40 + 24 * H - 1), Outcome::Waiting);
    let before = record_bytes(&root);
    assert_eq!(at(&mut check, 40 + 24 * H), Outcome::Remove);
    assert_eq!(record_bytes(&root), before);
}

/// SC `refusal_logs_self_check_disabled_and_writes_nothing` (AC5): the record refused for a
/// reason logs `self_check_disabled` once over two checks, writes nothing and never looks up
/// the app path.
#[test]
fn refusal_logs_self_check_disabled_and_writes_nothing() {
    type Shape = fn(&Path);
    let rows: [(&str, Shape, &str); 4] = [
        (
            "unknown key",
            |r| {
                let p = RemovalPaths::under(r).path(Target::InstalledBy);
                let mut t = fs::read_to_string(&p).unwrap();
                t.push_str("zz_029_01 = 1\n");
                fs::write(&p, t).unwrap();
            },
            "unknown_field",
        ),
        (
            "group writable",
            |r| {
                let p = RemovalPaths::under(r).path(Target::InstalledBy);
                fs::set_permissions(&p, fs::Permissions::from_mode(0o664)).unwrap();
            },
            "bad_mode",
        ),
        (
            "missing",
            |r| {
                fs::remove_file(RemovalPaths::under(r).path(Target::InstalledBy)).unwrap();
            },
            "missing",
        ),
        (
            "oversized",
            |r| {
                let p = RemovalPaths::under(r).path(Target::InstalledBy);
                let mut t = fs::read_to_string(&p).unwrap();
                t.push_str(&"#".repeat(4097));
                fs::write(&p, t).unwrap();
            },
            "oversized",
        ),
    ];
    for (name, shape, kind) in rows {
        let (_tmp, root) = root_with(false, "missing_since = 1700000000\n");
        shape(&root);
        let before = fs::read(RemovalPaths::under(&root).path(Target::InstalledBy)).ok();
        let looked = Arc::new(AtomicUsize::new(0));
        let l = Arc::clone(&looked);
        let mut check = SelfCheck::with_lookup(
            config(&root),
            Arc::default(),
            Box::new(move |_| {
                l.fetch_add(1, Ordering::SeqCst);
                false
            }),
        );
        let logs = capture_logs();
        for i in 0..2 {
            let out = at(&mut check, 48 * H + i);
            assert!(
                matches!(out, Outcome::Disabled(r) if r.kind() == kind),
                "{name}: {out:?}"
            );
        }
        let text = logs.text();
        assert_eq!(
            text.matches(&format!("event=\"self_check_disabled\" reason=\"{kind}\""))
                .count(),
            1,
            "{name}: {text}"
        );
        assert_eq!(
            fs::read(RemovalPaths::under(&root).path(Target::InstalledBy)).ok(),
            before
        );
        assert_eq!(looked.load(Ordering::SeqCst), 0, "{name}");
    }
    let mut check = SelfCheck::new(SelfCheckConfig::Disabled(Refusal::NotRoot), Arc::default());
    assert_eq!(at(&mut check, 0), Outcome::Disabled(Refusal::NotRoot));
}

/// SC `accepted_hello_resets_the_timer` (F1, D14): a `Hello` accepted since the last check
/// resets a 23 h old timer; with no new `Hello` the timer runs on.
#[test]
fn accepted_hello_resets_the_timer() {
    let (_tmp, root) = root_with(false, &format!("missing_since = {}\n", W0 - 23 * H));
    let peers = Arc::new(PeerSeen::default());
    let mut check = SelfCheck::new(config(&root), Arc::clone(&peers));
    assert_eq!(at(&mut check, 0), Outcome::Waiting);
    drop(peers.hello_accepted());
    assert_eq!(at(&mut check, 10), Outcome::Reset);
    assert_eq!(stored(&root), None);
    // No new Hello, nothing open: the next check starts a new window.
    assert_eq!(at(&mut check, 20), Outcome::Started);
}

/// SC `open_subscription_counts_as_seen` (F1, D14).
#[test]
fn open_subscription_counts_as_seen() {
    let (_tmp, root) = root_with(false, &format!("missing_since = {}\n", W0 - 30 * H));
    let peers = Arc::new(PeerSeen::default());
    let open = peers.hello_accepted();
    let mut check = SelfCheck::new(config(&root), Arc::clone(&peers));
    // Built after the Hello: only the open connection makes the copy found.
    assert_eq!(peers.open(), 1);
    assert_eq!(at(&mut check, 0), Outcome::Reset);
    assert_eq!(at(&mut check, 10), Outcome::Kept);
    drop(open);
    assert_eq!(peers.open(), 0);
    assert_eq!(at(&mut check, 20), Outcome::Started);
}

/// SC `logs_hold_no_path_or_secret` (§13.10): the check and the removal log no path.
#[tokio::test(flavor = "multi_thread")]
async fn logs_hold_no_path_or_secret() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("PLANTED-029-01");
    let data = RemovalPaths::under(&root).data_dir();
    fs::create_dir_all(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    let rec = data.join(INSTALLED_BY);
    let app = root.join("PLANTED-029-01.app");
    fs::write(
        &rec,
        format!(
            "app_path = {:?}\nbundle_id = \"{BUNDLE_ID}\"\nmissing_since = {}\n",
            app.to_str().unwrap(),
            W0 - 25 * H
        ),
    )
    .unwrap();
    fs::set_permissions(&rec, fs::Permissions::from_mode(0o644)).unwrap();
    let logs = capture_logs();
    let mut check = SelfCheck::new(config(&root), Arc::default());
    fs::create_dir(&app).unwrap();
    assert_eq!(at(&mut check, 0), Outcome::Reset);
    fs::remove_dir(&app).unwrap();
    assert_eq!(at(&mut check, 1), Outcome::Started);
    fs::set_permissions(&rec, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(at(&mut check, 2), Outcome::Disabled(_)));
    let fake = FakePf::new();
    let ks = killswitch::spawn(&KillSwitchConfig::Test {
        dir: fake.dir().to_owned(),
        owner: me(),
    });
    let r = remove_self(
        RemovalPaths::under(&root),
        &ks,
        Duration::from_secs(30),
        Some(root.join("launchctl")),
        std::future::pending(),
    )
    .await;
    assert_eq!(r, Ok(()));
    let text = logs.text();
    assert!(text.contains("helper_self_removed"), "{text}");
    assert!(!text.contains("PLANTED"), "{text}");
    assert!(!text.contains(tmp.path().to_str().unwrap()), "{text}");
}

/// A root with every removal target planted.
fn planted_root() -> (tempfile::TempDir, PathBuf) {
    let (tmp, root) = root_with(false, "");
    let p = RemovalPaths::under(&root);
    for t in [Target::KillSwitchState, Target::InstalledByNew] {
        fs::write(p.path(t), "x").unwrap();
    }
    fs::create_dir_all(p.path(Target::Copy).join("bin")).unwrap();
    fs::create_dir_all(p.path(Target::Plist).parent().unwrap()).unwrap();
    fs::write(p.path(Target::Plist), "plist").unwrap();
    fs::write(p.path(Target::HelperBinary), "bin").unwrap();
    (tmp, root)
}

fn every_target_present(root: &Path) -> bool {
    let p = RemovalPaths::under(root);
    [
        Target::KillSwitchState,
        Target::Copy,
        Target::Plist,
        Target::HelperBinary,
        Target::InstalledBy,
    ]
    .iter()
    .all(|t| p.path(*t).exists())
}

fn every_target_gone(root: &Path) -> bool {
    RemovalPaths::under(root)
        .targets()
        .iter()
        .all(|(_, p)| fs::symlink_metadata(p).is_err())
}

fn ks(fake: &FakePf) -> crate::killswitch::KillSwitchHandle {
    killswitch::spawn(&KillSwitchConfig::Test {
        dir: fake.dir().to_owned(),
        owner: me(),
    })
}

/// SC `removal_clears_the_kill_switch_first` (§9b 028/032): `pfctl -F` runs while every file is
/// still there, then the files go and the bootout is spawned.
#[tokio::test(flavor = "multi_thread")]
async fn removal_clears_the_kill_switch_first() {
    let (_tmp, root) = planted_root();
    let fake = FakePf::new();
    fake.gate("F");
    let h = ks(&fake);
    let launchctl = root.join("launchctl");
    fs::write(
        &launchctl,
        "#!/bin/bash\nprintf '%s\\n' \"$*\" >> \"$0.log\"\n",
    )
    .unwrap();
    fs::set_permissions(&launchctl, fs::Permissions::from_mode(0o755)).unwrap();
    let r2 = root.clone();
    let opener = std::thread::spawn(move || {
        fake.wait_for_line("stalled F");
        let present = every_target_present(&r2);
        fake.open_gate("F");
        (present, fake)
    });
    let r = remove_self(
        RemovalPaths::under(&root),
        &h,
        Duration::from_secs(30),
        Some(launchctl.clone()),
        std::future::pending(),
    )
    .await;
    let (present, fake) = opener.join().unwrap();
    assert!(present, "files present while pfctl -F ran");
    assert_eq!(r, Ok(()));
    assert!(fake.log().iter().any(|l| l.ends_with("-F rules")));
    assert!(every_target_gone(&root));
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while !root.join("launchctl.log").exists() {
        assert!(std::time::Instant::now() < end, "no bootout");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        fs::read_to_string(root.join("launchctl.log")).unwrap(),
        format!("bootout system/{BUNDLE_ID}.helper\n")
    );
}

/// SC `clear_failure_defers_and_keeps_every_file` (F3, D16).
#[tokio::test(flavor = "multi_thread")]
async fn clear_failure_defers_and_keeps_every_file() {
    let (_tmp, root) = planted_root();
    let fake = FakePf::new();
    fake.fail("F", true);
    let h = ks(&fake);
    let logs = capture_logs();
    let r = remove_self(
        RemovalPaths::under(&root),
        &h,
        Duration::from_secs(30),
        None,
        std::future::pending(),
    )
    .await;
    assert_eq!(r, Err(RemovalEnd::Deferred("kill_switch_clear_failed")));
    assert!(every_target_present(&root));
    assert!(logs.text().contains("self_removal_deferred"));
    fake.fail("F", false);
    let r = remove_self(
        RemovalPaths::under(&root),
        &h,
        Duration::from_secs(30),
        None,
        std::future::pending(),
    )
    .await;
    assert_eq!(r, Ok(()));
    assert!(every_target_gone(&root));
}

/// SC `clear_deadline_defers` (F3, D16): a `Clear` that does not answer within the wait defers
/// with every file kept.
#[tokio::test(flavor = "multi_thread")]
async fn clear_deadline_defers() {
    let (_tmp, root) = planted_root();
    let fake = FakePf::new();
    fake.gate("F");
    let h = ks(&fake);
    let r = remove_self(
        RemovalPaths::under(&root),
        &h,
        Duration::from_millis(300),
        None,
        std::future::pending(),
    )
    .await;
    assert_eq!(r, Err(RemovalEnd::Deferred("kill_switch_timeout")));
    assert!(every_target_present(&root));
    fake.open_gate("F");
}

/// SC `signal_during_clear_aborts_removal` (§13.9, P8).
#[tokio::test(flavor = "multi_thread")]
async fn signal_during_clear_aborts_removal() {
    let (_tmp, root) = planted_root();
    let fake = FakePf::new();
    fake.gate("F");
    let h = ks(&fake);
    let r = remove_self(
        RemovalPaths::under(&root),
        &h,
        Duration::from_secs(30),
        None,
        std::future::ready(()),
    )
    .await;
    assert_eq!(r, Err(RemovalEnd::Aborted));
    assert!(every_target_present(&root));
    fake.open_gate("F");
}

/// A job that counts its calls and reports each on `done`.
fn counting(
    out: Outcome,
) -> (
    impl FnMut() -> Outcome + Send + 'static,
    Arc<AtomicUsize>,
    mpsc::Receiver<()>,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    (
        move || {
            c.fetch_add(1, Ordering::SeqCst);
            let _ = tx.lock().unwrap().send(());
            out
        },
        calls,
        rx,
    )
}

async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

const TIMING: Timing = Timing {
    grace: START_GRACE,
    every: CHECK_EVERY,
    deadline: CHECK_DEADLINE,
};

/// SC `checks_start_after_the_grace_then_hourly_and_send_once` (§13.5 timer, D15).
#[tokio::test(start_paused = true)]
async fn checks_start_after_the_grace_then_hourly() {
    assert_eq!(START_GRACE, Duration::from_secs(120));
    assert_eq!(CHECK_EVERY, Duration::from_secs(3600));
    assert_eq!(CHECK_DEADLINE, Duration::from_secs(10));
    let (job, calls, done) = counting(Outcome::Waiting);
    let (tx, mut rx) = oneshot::channel();
    let task = tokio::spawn(run_checks(job, TIMING, tx));
    settle().await;
    tokio::time::advance(Duration::from_secs(119)).await;
    settle().await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    tokio::time::advance(Duration::from_secs(1)).await;
    settle().await;
    done.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    tokio::time::advance(Duration::from_mins(59)).await;
    settle().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    tokio::time::advance(Duration::from_secs(60)).await;
    settle().await;
    done.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(rx.try_recv().is_err());
    task.abort();
}

/// SC (D12) and SC `no_write_after_the_removal_decision` (F4): with no grace the first check
/// runs at once; a `Remove` sends once and the task ends: no further check.
#[tokio::test(start_paused = true)]
async fn remove_sends_once_and_ends() {
    let (job, calls, done) = counting(Outcome::Remove);
    let (tx, rx) = oneshot::channel();
    let timing = Timing {
        grace: Duration::ZERO,
        ..TIMING
    };
    let task = tokio::spawn(run_checks(job, timing, tx));
    settle().await;
    done.recv_timeout(Duration::from_secs(10)).unwrap();
    rx.await.unwrap();
    task.await.unwrap();
    tokio::time::advance(Duration::from_hours(5)).await;
    settle().await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// SC `slow_check_times_out_and_skips` (F2, D15): a check stalled past the deadline is
/// `self_check_timeout`; the next tick while it still runs is skipped; once it returns, the
/// next tick runs.
#[tokio::test(start_paused = true)]
async fn slow_check_times_out_and_skips() {
    let logs = capture_logs();
    let calls = Arc::new(AtomicUsize::new(0));
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (entered_tx, entered_rx) = mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let entered_tx = Mutex::new(entered_tx);
    let c = Arc::clone(&calls);
    let job = move || {
        let n = c.fetch_add(1, Ordering::SeqCst);
        let _ = entered_tx.lock().unwrap().send(());
        if n == 0 {
            let _ = release_rx.lock().unwrap().recv();
        }
        Outcome::Waiting
    };
    let (tx, _rx) = oneshot::channel();
    let timing = Timing {
        grace: Duration::ZERO,
        ..TIMING
    };
    let task = tokio::spawn(run_checks(job, timing, tx));
    settle().await;
    entered_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    tokio::time::advance(Duration::from_secs(10)).await;
    settle().await;
    assert!(
        logs.text().contains("self_check_timeout"),
        "{}",
        logs.text()
    );
    tokio::time::advance(Duration::from_secs(3600)).await;
    settle().await;
    assert!(
        logs.text()
            .contains("event=\"self_check_skipped\" reason=\"in_flight\""),
        "{}",
        logs.text()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    release_tx.send(()).unwrap();
    // Each later tick is skipped until the stalled call has returned (real time), then runs.
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while calls.load(Ordering::SeqCst) < 2 {
        assert!(
            std::time::Instant::now() < end,
            "no check after the release"
        );
        std::thread::sleep(Duration::from_millis(20));
        tokio::time::advance(Duration::from_secs(3600)).await;
        settle().await;
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    task.abort();
}

/// SC `non_root_without_the_flag_is_disabled` (config part): the grace and launchctl of each
/// config.
#[test]
fn config_grace_and_launchctl() {
    let t = config(Path::new("/r"));
    assert_eq!(t.grace(), Duration::ZERO);
    assert_eq!(t.every(), Duration::from_millis(500));
    assert_eq!(SelfCheckConfig::Production.every(), CHECK_EVERY);
    assert_eq!(t.launchctl(), Some(PathBuf::from("/r/launchctl")));
    assert_eq!(
        t.removal_paths(),
        Some(RemovalPaths::under(Path::new("/r")))
    );
    let d = SelfCheckConfig::Disabled(Refusal::NotRoot);
    assert_eq!(d.grace(), START_GRACE);
    assert_eq!(d.launchctl(), None);
    assert_eq!(d.removal_paths(), None);
    assert_eq!(SelfCheckConfig::Production.grace(), START_GRACE);
    assert_eq!(
        SelfCheckConfig::Production.removal_paths(),
        Some(RemovalPaths::under(Path::new("/")))
    );
}

/// Makes every record write fail: a directory at `installed-by.toml.new`.
fn block_writes(root: &Path) {
    fs::create_dir(RemovalPaths::under(root).path(Target::InstalledByNew)).unwrap();
}

/// Round 2 F1 (reviewer's probe, needs permanent test): a copy found while the `Reset` write
/// fails drops the record, so the next `NoCopy` (and every later one) never removes. Rows: a
/// directory copy at +12 h and +23 h; a peer copy at +12 h; a copy at +2 h of a 2 h old window.
#[test]
fn failed_reset_write_never_removes() {
    for row in 0..3 {
        let (since, copies, gone): (u64, &[u64], u64) = match row {
            0 => (W0, &[12 * H, 23 * H], 25 * H),
            1 => (W0, &[12 * H], 25 * H),
            _ => (W0 - 2 * H, &[0], 22 * H),
        };
        let (_tmp, root) = root_with(row != 1, &format!("missing_since = {since}\n"));
        block_writes(&root);
        let peers = Arc::new(PeerSeen::default());
        let mut check = SelfCheck::new(config(&root), Arc::clone(&peers));
        let mut outs = Vec::new();
        for c in copies {
            if row == 1 {
                drop(peers.hello_accepted());
            }
            outs.push(at(&mut check, *c));
        }
        if row != 1 {
            fs::remove_dir(app(&root)).unwrap();
        }
        outs.push(at(&mut check, gone));
        outs.push(at(&mut check, gone + 48 * H));
        assert!(!outs.contains(&Outcome::Remove), "row {row}: {outs:?}");
        assert_eq!(outs[0], Outcome::RecordDropped, "row {row}");
        assert!(
            !RemovalPaths::under(&root)
                .path(Target::InstalledBy)
                .exists()
        );
        // S3: a restarted Helper finds no record: disabled, never Remove.
        let mut restarted = SelfCheck::new(config(&root), Arc::default());
        assert_eq!(
            at(&mut restarted, gone + H),
            Outcome::Disabled(Refusal::Missing)
        );
    }
}

/// Round 2 F1: when the record can be neither rewritten nor deleted (a read-only directory),
/// the process keeps the found copy's time: the stale window never counts in this process.
#[test]
fn failed_reset_and_drop_keep_the_find_in_process() {
    let (_tmp, root) = root_with(true, &format!("missing_since = {W0}\n"));
    let data = RemovalPaths::under(&root).data_dir();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).unwrap();
    let mut check = SelfCheck::new(config(&root), Arc::default());
    let a = at(&mut check, 12 * H);
    let b = at(&mut check, 23 * H);
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    fs::remove_dir(app(&root)).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).unwrap();
    let c = at(&mut check, 25 * H);
    let d = at(&mut check, 73 * H);
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!([a, b, c, d], [Outcome::WriteFailed; 4]);
    assert_eq!(stored(&root), Some(WallSecs(W0)));
    // The next write that works starts a fresh window.
    assert_eq!(at(&mut check, 74 * H), Outcome::Started);
    assert_eq!(stored(&root), Some(WallSecs(W0 + 74 * H)));
}

/// Round 2 F1, S2: a failing `Start` write never makes progress.
#[test]
fn failed_start_write_never_progresses() {
    let (_tmp, root) = root_with(false, "");
    block_writes(&root);
    let mut check = SelfCheck::new(config(&root), Arc::default());
    let outs = [
        at(&mut check, 0),
        at(&mut check, 25 * H),
        at(&mut check, 50 * H),
    ];
    assert_eq!(outs, [Outcome::WriteFailed; 3]);
}

/// Round 2 (security note 2): a file-step task that panicked is not a clean removal: no
/// `helper_self_removed`, no bootout, `Incomplete`.
#[tokio::test(flavor = "multi_thread")]
async fn crashed_file_steps_are_not_success() {
    let tmp = tempfile::tempdir().unwrap();
    let launchctl = tmp.path().join("launchctl");
    fs::write(
        &launchctl,
        "#!/bin/bash\nprintf '%s\\n' \"$*\" >> \"$0.log\"\n",
    )
    .unwrap();
    fs::set_permissions(&launchctl, fs::Permissions::from_mode(0o755)).unwrap();
    let crashed = tokio::task::spawn_blocking(|| -> crate::platform::removal::RemovalReport {
        panic!("a file step panicked")
    })
    .await;
    assert!(crashed.is_err());
    let logs = capture_logs();
    let r = finish_removal(crashed.map_err(|_| ()), Some(launchctl.clone()));
    assert_eq!(r, Err(RemovalEnd::Incomplete));
    let text = logs.text();
    assert!(text.contains("event=\"self_removal_incomplete\""), "{text}");
    assert!(!text.contains("helper_self_removed"), "{text}");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!tmp.path().join("launchctl.log").exists(), "no bootout");
    // A clean report still ends Ok with the bootout.
    let ok = finish_removal(
        Ok(crate::platform::removal::RemovalReport::default()),
        Some(launchctl),
    );
    assert_eq!(ok, Ok(()));
}
