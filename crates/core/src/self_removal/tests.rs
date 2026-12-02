use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use proptest::prelude::*;

use super::{
    AppPath, Decision, Found, InstalledBy, MAX_APP_PATH, Refusal, RemovalPaths, Target, TargetKind,
    Timer, WINDOW, WallSecs, copy_found, decide, decode, encode,
};
use crate::BUNDLE_ID;

const W0: u64 = 1_800_000_000;
const H: u64 = 3600;

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Runs `decide` with the wall and monotonic clocks moved by the same amount from `W0` / 0.
fn at(timer: &mut Timer, stored: Option<u64>, offset: u64, found: Found) -> Decision {
    decide(
        timer,
        stored.map(WallSecs),
        WallSecs(W0 + offset),
        secs(offset),
        found,
    )
}

#[test]
fn decide_window_boundaries() {
    // Given a stored missing_since anchored at W0, When no copy is found
    let mut t = Timer::default();
    assert_eq!(at(&mut t, Some(W0), 0, Found::NoCopy), Decision::Wait);
    // Then 23 h 59 m waits, 24 h and 24 h + 1 s remove.
    assert_eq!(at(&mut t, Some(W0), 86_340, Found::NoCopy), Decision::Wait);
    assert_eq!(at(&mut t, Some(W0), 86_399, Found::NoCopy), Decision::Wait);
    assert_eq!(
        at(&mut t, Some(W0), 86_400, Found::NoCopy),
        Decision::Remove
    );
    assert_eq!(
        at(&mut t, Some(W0), 86_401, Found::NoCopy),
        Decision::Remove
    );
    assert_eq!(WINDOW, secs(86_400));
}

#[test]
fn copy_at_12h_resets_the_timer() {
    let mut t = Timer::default();
    assert_eq!(
        at(&mut t, None, 0, Found::NoCopy),
        Decision::Start(WallSecs(W0))
    );
    assert_eq!(at(&mut t, Some(W0), 43_200, Found::Copy), Decision::Reset);
    // The Reset wrote the record without missing_since.
    assert_eq!(
        at(&mut t, None, 43_201, Found::NoCopy),
        Decision::Start(WallSecs(W0 + 43_201))
    );
    let w1 = W0 + 43_201;
    assert_eq!(at(&mut t, Some(w1), 86_400, Found::NoCopy), Decision::Wait);
    assert_eq!(
        at(&mut t, Some(w1), 43_201 + 86_399, Found::NoCopy),
        Decision::Wait
    );
    assert_eq!(
        at(&mut t, Some(w1), 43_201 + 86_400, Found::NoCopy),
        Decision::Remove
    );
}

#[test]
fn copy_without_stored_keeps() {
    let mut t = Timer::default();
    assert_eq!(at(&mut t, None, 0, Found::Copy), Decision::Keep);
}

#[test]
fn unknown_never_progresses() {
    let mut t = Timer::default();
    assert_eq!(
        at(&mut t, Some(W0), 172_800, Found::Unknown),
        Decision::Keep
    );
    assert_eq!(at(&mut t, None, 172_800, Found::Unknown), Decision::Keep);
    // An Unknown leaves the timer untouched.
    assert_eq!(t, Timer::default());
}

#[test]
fn clock_table() {
    // (wall offset, mono offset, expected) after an anchor at (W0, mono 0).
    let rows: [(u64, u64, Decision); 3] = [
        (30 * H, H, Decision::Wait),        // clock pushed forward
        (24 * H, 24 * H, Decision::Remove), // both count 24 h
        (24 * H, 2 * H, Decision::Wait),    // slept 22 h
    ];
    for (wall, mono, want) in rows {
        let mut t = Timer::default();
        assert_eq!(
            decide(
                &mut t,
                Some(WallSecs(W0)),
                WallSecs(W0),
                secs(0),
                Found::NoCopy
            ),
            Decision::Wait
        );
        let got = decide(
            &mut t,
            Some(WallSecs(W0)),
            WallSecs(W0 + wall),
            secs(mono),
            Found::NoCopy,
        );
        assert_eq!(got, want, "wall +{wall} s, mono +{mono} s");
    }
    // A wall clock set before missing_since restarts the window.
    let mut t = Timer::default();
    assert_eq!(
        decide(
            &mut t,
            Some(WallSecs(W0)),
            WallSecs(W0 - 10),
            secs(5),
            Found::NoCopy
        ),
        Decision::Start(WallSecs(W0 - 10))
    );
    // A fresh timer (restarted Helper) with a stored W0 25 h old removes at once.
    let mut t = Timer::default();
    assert_eq!(
        decide(
            &mut t,
            Some(WallSecs(W0)),
            WallSecs(W0 + 25 * H),
            secs(7),
            Found::NoCopy
        ),
        Decision::Remove
    );
    // A fresh timer with a stored W0 23 h old waits, then counts on the monotonic clock.
    let mut t = Timer::default();
    assert_eq!(
        decide(
            &mut t,
            Some(WallSecs(W0)),
            WallSecs(W0 + 23 * H),
            secs(100),
            Found::NoCopy
        ),
        Decision::Wait
    );
    assert_eq!(
        decide(
            &mut t,
            Some(WallSecs(W0)),
            WallSecs(W0 + 24 * H),
            secs(100 + H),
            Found::NoCopy
        ),
        Decision::Remove
    );
}

type Row<'a> = (&'a str, &'a dyn Fn(&Path) -> bool, bool, Found);

#[test]
fn copy_found_table() {
    let recorded = AppPath::parse("/Applications/OpenConnect UI.app").unwrap();
    let present = |p: &Path| p == Path::new("/Applications/OpenConnect UI.app");
    let absent = |_: &Path| false;
    // (case, is_dir, peer_seen, expected)
    let rows: [Row<'_>; 6] = [
        ("updated in place", &present, false, Found::Copy),
        (
            "restored from the Trash to the same path",
            &present,
            false,
            Found::Copy,
        ),
        (
            "moved / renamed / translocated / on a DMG, and run",
            &absent,
            true,
            Found::Copy,
        ),
        (
            "Trash emptied, drive unplugged, moved and not run",
            &absent,
            false,
            Found::NoCopy,
        ),
        (
            "two copies, the recorded one deleted, the other run",
            &absent,
            true,
            Found::Copy,
        ),
        ("present and running", &present, true, Found::Copy),
    ];
    for (case, is_dir, peer, want) in rows {
        assert_eq!(copy_found(&recorded, is_dir, peer), want, "{case}");
    }
}

#[test]
fn app_path_rule_table() {
    let long_ok = format!("/{}.app", "a".repeat(MAX_APP_PATH - 5));
    let long_bad = format!("/{}.app", "a".repeat(MAX_APP_PATH - 4));
    assert_eq!(long_ok.len(), MAX_APP_PATH);
    assert_eq!(long_bad.len(), MAX_APP_PATH + 1);
    let refused = [
        "rel/A.app",
        "/a/../A.app",
        "/a/./A.app",
        "/a//A.app",
        "/A.app/",
        "/a/A",
        "/a/.app",
        "/a/A\u{7}.app",
        "/a/A\u{7f}.app",
        "/a\n/A.app",
        "/",
        "",
        "/..",
        long_bad.as_str(),
    ];
    for text in refused {
        assert_eq!(AppPath::parse(text), Err(Refusal::BadAppPath), "{text:?}");
    }
    let passed = [
        "/Applications/OpenConnect UI.app",
        "/Users/u/Downloads/My \"VPN\" \\ $(x).app",
        "/Volumes/é/A.app",
        "/A.app",
        long_ok.as_str(),
    ];
    for text in passed {
        assert_eq!(AppPath::parse(text).unwrap().as_str(), text);
    }
}

#[test]
fn app_path_debug_hides_the_path() {
    let p = AppPath::parse("/Users/u/PLANTED-029-01.app").unwrap();
    assert_eq!(format!("{p:?}"), "AppPath(..)");
    let rec = InstalledBy {
        app_path: p,
        missing_since: None,
    };
    assert!(!format!("{rec:?}").contains("PLANTED"));
}

fn rec(path: &str, since: Option<u64>) -> String {
    let mut s = format!("app_path = {path:?}\nbundle_id = \"{BUNDLE_ID}\"\n");
    if let Some(w) = since {
        let _ = writeln!(s, "missing_since = {w}");
    }
    s
}

#[test]
fn decode_refusal_table() {
    let ok = rec("/Applications/A.app", None);
    assert!(decode(ok.as_bytes()).is_ok());
    let at_cap = format!("{ok}{}", "#".repeat(4096 - ok.len()));
    assert_eq!(at_cap.len(), 4096);
    assert!(decode(at_cap.as_bytes()).is_ok());
    let over = format!("{at_cap}#");
    let rows: Vec<(Vec<u8>, Refusal)> = vec![
        (over.into_bytes(), Refusal::Oversized),
        (b"app_path = \"/A.app\"\xff".to_vec(), Refusal::NotUtf8),
        (b"app_path = ".to_vec(), Refusal::Malformed),
        (
            format!("{ok}extra = 1\n").into_bytes(),
            Refusal::UnknownField,
        ),
        (
            format!("{ok}zz_029_01 = \"x\"\n").into_bytes(),
            Refusal::UnknownField,
        ),
        (
            format!("{ok}[t]\na = 1\n").into_bytes(),
            Refusal::UnknownField,
        ),
        (
            format!("bundle_id = \"{BUNDLE_ID}\"\n").into_bytes(),
            Refusal::Malformed,
        ),
        (b"app_path = \"/A.app\"\n".to_vec(), Refusal::Malformed),
        (
            format!("app_path = 1\nbundle_id = \"{BUNDLE_ID}\"\n").into_bytes(),
            Refusal::Malformed,
        ),
        (
            b"app_path = \"/A.app\"\nbundle_id = \"com.example.other\"\n".to_vec(),
            Refusal::BundleIdMismatch,
        ),
        (rec("/a/../A.app", None).into_bytes(), Refusal::BadAppPath),
        (
            rec("/A.app", Some(0)).into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            format!("{ok}missing_since = -1\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            format!("{ok}missing_since = \"x\"\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            format!("{ok}missing_since = 1.5\n").into_bytes(),
            Refusal::BadMissingSince,
        ),
        (
            rec("/A.app", Some(253_402_300_800)).into_bytes(),
            Refusal::BadMissingSince,
        ),
    ];
    for (bytes, want) in rows {
        assert_eq!(
            decode(&bytes),
            Err(want),
            "{:?}",
            String::from_utf8_lossy(&bytes)
        );
    }
    assert_eq!(
        decode(rec("/A.app", Some(253_402_300_799)).as_bytes())
            .unwrap()
            .missing_since,
        Some(WallSecs(253_402_300_799))
    );
    assert_eq!(
        decode(rec("/A.app", Some(1)).as_bytes())
            .unwrap()
            .missing_since,
        Some(WallSecs(1))
    );
}

#[test]
fn refusal_kinds_are_distinct_snake_case() {
    let all = [
        Refusal::Missing,
        Refusal::Oversized,
        Refusal::NotUtf8,
        Refusal::Malformed,
        Refusal::UnknownField,
        Refusal::BundleIdMismatch,
        Refusal::BadAppPath,
        Refusal::BadMissingSince,
        Refusal::Symlink,
        Refusal::NotRegular,
        Refusal::NotRootOwned,
        Refusal::BadMode,
        Refusal::Hardlinked,
        Refusal::BadDir,
        Refusal::NotRoot,
        Refusal::Io,
    ];
    let mut kinds: Vec<&str> = all.iter().map(|r| r.kind()).collect();
    for (r, k) in all.iter().zip(&kinds) {
        assert_eq!(r.to_string(), *k);
        assert!(
            k.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );
    }
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds.len(), all.len());
}

fn path_strategy() -> impl Strategy<Value = String> {
    let part =
        "[a-zA-Z0-9 \"\\\\$()'é_.-]{1,12}".prop_filter("no dot parts", |s| s != "." && s != "..");
    (
        prop::collection::vec(part, 0..4),
        "[a-zA-Z0-9 \"\\\\$é]{1,8}",
    )
        .prop_map(|(dirs, stem)| {
            let mut p = String::new();
            for d in dirs {
                p.push('/');
                p.push_str(&d);
            }
            format!("{p}/{stem}.app")
        })
}

proptest! {
    #[test]
    fn encode_decode_round_trip(path in path_strategy(), since in prop::option::of(1u64..=253_402_300_799)) {
        let record = InstalledBy {
            app_path: AppPath::parse(&path).unwrap(),
            missing_since: since.map(WallSecs),
        };
        let text = encode(&record);
        prop_assert_eq!(decode(text.as_bytes()), Ok(record));
        let table: toml::Table = toml::from_str(&text).unwrap();
        prop_assert_eq!(table["bundle_id"].as_str(), Some(BUNDLE_ID));
    }
}

#[test]
fn removal_targets_are_the_fixed_list() {
    let r = RemovalPaths::under(Path::new("/R"));
    let id = BUNDLE_ID;
    let want: Vec<(Target, PathBuf)> = vec![
        (
            Target::KillSwitchState,
            format!("/R/Library/Application Support/{id}/killswitch.toml"),
        ),
        (
            Target::KillSwitchStateNew,
            format!("/R/Library/Application Support/{id}/killswitch.toml.new"),
        ),
        (
            Target::Copy,
            format!("/R/Library/PrivilegedHelperTools/{id}/openconnect"),
        ),
        (
            Target::CopyNew,
            format!("/R/Library/PrivilegedHelperTools/{id}/openconnect.new"),
        ),
        (
            Target::CopyOld,
            format!("/R/Library/PrivilegedHelperTools/{id}/openconnect.old"),
        ),
        (
            Target::CopyDir,
            format!("/R/Library/PrivilegedHelperTools/{id}"),
        ),
        (
            Target::Plist,
            format!("/R/Library/LaunchDaemons/{id}.helper.plist"),
        ),
        (
            Target::HelperBinary,
            format!("/R/Library/PrivilegedHelperTools/{id}.helper"),
        ),
        (
            Target::InstalledBy,
            format!("/R/Library/Application Support/{id}/installed-by.toml"),
        ),
        (
            Target::InstalledByNew,
            format!("/R/Library/Application Support/{id}/installed-by.toml.new"),
        ),
        (
            Target::DataDir,
            format!("/R/Library/Application Support/{id}"),
        ),
    ]
    .into_iter()
    .map(|(t, p)| (t, PathBuf::from(p)))
    .collect();
    assert_eq!(r.targets(), want);
    assert_eq!(RemovalPaths::label(), format!("{id}.helper"));
    let kinds: Vec<TargetKind> = Target::ORDER.iter().map(|t| t.kind()).collect();
    assert_eq!(
        kinds,
        [
            TargetKind::File,
            TargetKind::File,
            TargetKind::Entry,
            TargetKind::Entry,
            TargetKind::Entry,
            TargetKind::EmptyDir,
            TargetKind::File,
            TargetKind::File,
            TargetKind::File,
            TargetKind::File,
            TargetKind::EmptyDir,
        ]
    );
    // The plist step comes before the Helper binary step.
    let pos = |t| Target::ORDER.iter().position(|x| *x == t).unwrap();
    assert!(pos(Target::Plist) < pos(Target::HelperBinary));
    assert!(pos(Target::HelperBinary) < pos(Target::InstalledBy));
}

/// Round 2 F1 (class: the timer assumes a record write that failed): a copy found while the
/// `Reset` write is not confirmed supersedes the stored `missing_since`: the next `NoCopy`
/// starts a new window instead of judging the old one. Rows: a directory copy at +12 h and
/// +23 h, a peer copy at +12 h (same `Found::Copy`), a copy at +2 h of a 2 h old window.
#[test]
fn unconfirmed_reset_supersedes_the_stored_window() {
    // (copies found at these offsets, the NoCopy offset)
    let rows: [(&[u64], u64); 3] = [
        (&[12 * H, 23 * H], 25 * H),
        (&[12 * H], 25 * H),
        (&[2 * H], 24 * H),
    ];
    for (copies, gone) in rows {
        let mut t = Timer::default();
        for c in copies {
            assert_eq!(at(&mut t, Some(W0), *c, Found::Copy), Decision::Reset);
        }
        // The Reset write failed: the record still holds W0.
        assert_eq!(
            at(&mut t, Some(W0), gone, Found::NoCopy),
            Decision::Start(WallSecs(W0 + gone)),
            "{copies:?} {gone}"
        );
        // Still unwritten (the Start write failed too): no progress, never Remove.
        assert_eq!(
            at(&mut t, Some(W0), gone + 48 * H, Found::NoCopy),
            Decision::Start(WallSecs(W0 + gone + 48 * H))
        );
    }
    // Once a write is confirmed, the new window counts normally.
    let mut t = Timer::default();
    assert_eq!(at(&mut t, Some(W0), 12 * H, Found::Copy), Decision::Reset);
    t.record_written();
    assert_eq!(
        at(&mut t, None, 13 * H, Found::NoCopy),
        Decision::Start(WallSecs(W0 + 13 * H))
    );
    t.record_written();
    let w1 = W0 + 13 * H;
    assert_eq!(
        at(&mut t, Some(w1), 13 * H + 24 * H, Found::NoCopy),
        Decision::Remove
    );
}
