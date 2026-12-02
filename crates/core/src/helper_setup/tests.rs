//! Task 029 HS-*: the install model, the check mapping and the `osascript` outcome mapping.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::*;

const APP: Version = Version {
    major: 0,
    minor: 1,
    patch: 0,
};
const OLD: Version = Version {
    major: 0,
    minor: 0,
    patch: 9,
};

fn outdated() -> HelperHealth {
    HelperHealth::Outdated {
        helper: Some(OLD),
        app: APP,
    }
}

fn healths() -> [HelperHealth; 6] {
    [
        HelperHealth::Checking,
        HelperHealth::Missing,
        outdated(),
        HelperHealth::Outdated {
            helper: None,
            app: APP,
        },
        HelperHealth::Ok(APP),
        HelperHealth::NotResponding,
    ]
}

fn at(h: HelperHealth) -> HelperSetup {
    let mut s = HelperSetup::new();
    s.on_check(h);
    s
}

#[test]
fn check_mapping() {
    assert_eq!(check_health(Ok(APP), APP), HelperHealth::Ok(APP));
    assert_eq!(check_health(Ok(OLD), APP), outdated());
    assert_eq!(
        check_health(Err(CheckError::UnsupportedVersion), APP),
        HelperHealth::Outdated {
            helper: None,
            app: APP
        }
    );
    assert_eq!(
        check_health(Err(CheckError::NotRunning), APP),
        HelperHealth::Missing
    );
    assert_eq!(
        check_health(Err(CheckError::Other), APP),
        HelperHealth::NotResponding
    );
}

#[test]
fn request_table() {
    use HelperOp::{Install, Remove, Update};
    for h in healths() {
        for op in [Install, Update, Remove] {
            let allowed = matches!(
                (h, op),
                (HelperHealth::Missing | HelperHealth::NotResponding, Install)
                    | (HelperHealth::Outdated { .. }, Update)
                    | (
                        HelperHealth::Ok(_)
                            | HelperHealth::Outdated { .. }
                            | HelperHealth::NotResponding,
                        Remove
                    )
            );
            let mut s = at(h);
            let got = s.request(op);
            assert_eq!(got, allowed.then_some(SetupEffect::Run(op)), "{h:?} {op:?}");
            assert_eq!(s.running(), allowed.then_some(op));
            // While an op runs, every request is ignored.
            if allowed {
                for second in [Install, Update, Remove] {
                    assert_eq!(s.request(second), None, "{h:?} running {op:?}, {second:?}");
                    assert_eq!(s.running(), Some(op));
                }
            }
        }
    }
}

#[test]
fn state_install_to_ok() {
    let mut s = at(HelperHealth::Missing);
    assert!(s.blocks_connect());
    assert_eq!(s.tray_action(), Some(("Install Helper…", true)));
    assert_eq!(
        s.request(HelperOp::Install),
        Some(SetupEffect::Run(HelperOp::Install))
    );
    assert_eq!(s.tray_action(), Some(("Installing…", false)));
    assert_eq!(
        s.on_done(HelperOp::Install, InstallOutcome::Done),
        vec![SetupEffect::Check, SetupEffect::Nudge]
    );
    s.on_check(HelperHealth::Ok(APP));
    assert_eq!(s.tray_action(), None);
    assert!(!s.blocks_connect());
}

#[test]
fn state_update_and_remove() {
    let mut s = at(HelperHealth::Ok(APP));
    s.on_check(outdated());
    assert_eq!(s.tray_action(), Some(("Update Helper…", true)));
    assert!(s.request(HelperOp::Update).is_some());
    s.on_done(HelperOp::Update, InstallOutcome::Done);
    s.on_check(HelperHealth::Ok(APP));
    assert_eq!(s.health(), HelperHealth::Ok(APP));
    assert!(s.request(HelperOp::Remove).is_some());
    assert_eq!(s.tray_action(), Some(("Removing…", false)));
    assert!(s.blocks_connect());
    s.on_done(HelperOp::Remove, InstallOutcome::Done);
    s.on_check(HelperHealth::Missing);
    assert_eq!(s.tray_action(), Some(("Install Helper…", true)));
}

#[test]
fn cancel_changes_nothing() {
    let mut s = at(HelperHealth::Missing);
    s.request(HelperOp::Install);
    assert_eq!(
        s.on_done(HelperOp::Install, InstallOutcome::Cancelled),
        vec![]
    );
    assert_eq!(s.health(), HelperHealth::Missing);
    assert_eq!(s.running(), None);
    assert_eq!(s.failure_text(), None);
    assert_eq!(s.tray_action(), Some(("Install Helper…", true)));
}

#[test]
fn failure_note_texts_and_clearing() {
    let mut s = at(HelperHealth::Missing);
    s.request(HelperOp::Install);
    assert_eq!(
        s.on_done(HelperOp::Install, InstallOutcome::Failed(FailCode(3))),
        vec![SetupEffect::Check]
    );
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Helper install failed (exit 3)")
    );
    // The next request clears it.
    s.request(HelperOp::Install);
    assert_eq!(s.failure_text(), None);
    s.on_done(
        HelperOp::Install,
        InstallOutcome::Refused(Refusal::NotBundled),
    );
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Helper install failed (exit -1)")
    );
    // A healthy check clears it.
    s.on_check(HelperHealth::Ok(APP));
    assert_eq!(s.failure_text(), None);
    s.request(HelperOp::Remove);
    s.on_done(HelperOp::Remove, InstallOutcome::Failed(FailCode(1)));
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Helper removal failed (exit 1)")
    );
    s.on_check(outdated());
    s.request(HelperOp::Update);
    s.on_done(HelperOp::Update, InstallOutcome::Failed(FailCode(2)));
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Helper install failed (exit 2)")
    );
}

#[test]
fn stale_done_is_ignored() {
    let mut s = at(outdated());
    s.request(HelperOp::Update);
    assert_eq!(s.on_done(HelperOp::Install, InstallOutcome::Done), vec![]);
    assert_eq!(s.running(), Some(HelperOp::Update));
    let mut idle = at(HelperHealth::Missing);
    assert_eq!(
        idle.on_done(HelperOp::Install, InstallOutcome::Done),
        vec![]
    );
}

#[test]
fn check_while_running_keeps_the_op() {
    let mut s = at(HelperHealth::Missing);
    s.request(HelperOp::Install);
    s.on_check(HelperHealth::Ok(APP));
    assert_eq!(s.health(), HelperHealth::Ok(APP));
    assert_eq!(s.running(), Some(HelperOp::Install));
    assert_eq!(s.tray_action(), Some(("Installing…", false)));
    assert!(s.blocks_connect());
}

#[test]
fn blocks_connect_closed_list() {
    for h in healths() {
        let blocked = matches!(h, HelperHealth::Missing | HelperHealth::Outdated { .. });
        assert_eq!(at(h).blocks_connect(), blocked, "{h:?}");
    }
}

#[test]
fn settings_row_per_health() {
    let rows = [
        (HelperHealth::Checking, "Checking…", None, false),
        (
            HelperHealth::Missing,
            "Not installed",
            Some((HelperOp::Install, "Install…")),
            false,
        ),
        (
            outdated(),
            "Outdated (0.0.9, app 0.1.0)",
            Some((HelperOp::Update, "Update…")),
            true,
        ),
        (
            HelperHealth::Outdated {
                helper: None,
                app: APP,
            },
            "Outdated (unknown, app 0.1.0)",
            Some((HelperOp::Update, "Update…")),
            true,
        ),
        (
            HelperHealth::Ok(APP),
            "Installed, version 0.1.0",
            None,
            true,
        ),
        (
            HelperHealth::NotResponding,
            "Not responding",
            Some((HelperOp::Install, "Install…")),
            true,
        ),
    ];
    for (h, status, install, remove) in rows {
        let row = at(h).row();
        assert_eq!(row.status, status);
        assert_eq!(row.install, install, "{h:?}");
        assert_eq!(row.remove, remove, "{h:?}");
        assert!(row.enabled);
        assert_eq!(row.note, None);
    }
    for (h, op, text) in [
        (HelperHealth::Missing, HelperOp::Install, "Installing…"),
        (outdated(), HelperOp::Update, "Updating…"),
        (HelperHealth::Ok(APP), HelperOp::Remove, "Removing…"),
    ] {
        let mut s = at(h);
        s.request(op);
        let row = s.row();
        assert_eq!(row.status, text);
        assert!(!row.enabled);
    }
}

#[test]
fn not_responding_has_no_tray_item() {
    assert_eq!(at(HelperHealth::NotResponding).tray_action(), None);
    assert_eq!(at(HelperHealth::Checking).tray_action(), None);
}

#[test]
fn cancel_maps_from_osascript_stderr() {
    assert_eq!(
        map_outcome(Some(1), b"0:52: execution error: User canceled. (-128)\n"),
        InstallOutcome::Cancelled
    );
}

#[test]
fn failure_maps_without_text() {
    let out = map_outcome(
        Some(1),
        b"0:9: execution error: rm: /Users/other/secret path: denied (3)\n",
    );
    assert_eq!(out, InstallOutcome::Failed(FailCode(3)));
    assert!(!format!("{out:?}").contains("/Users"));
    assert_eq!(map_outcome(Some(0), b"anything (5)"), InstallOutcome::Done);
    assert_eq!(
        map_outcome(Some(1), b"no number\n"),
        InstallOutcome::Failed(FailCode(1))
    );
    assert_eq!(map_outcome(None, b""), InstallOutcome::Failed(FailCode(-1)));
    assert_eq!(
        map_outcome(Some(1), b"x (-60005)\n\n  \n"),
        InstallOutcome::Failed(FailCode(-60005))
    );
    assert_eq!(
        map_outcome(Some(1), b"x (1a)"),
        InstallOutcome::Failed(FailCode(1))
    );
    assert_eq!(
        map_outcome(Some(1), b"x ()"),
        InstallOutcome::Failed(FailCode(1))
    );
    assert_eq!(
        map_outcome(Some(1), b"x (99999999999)"),
        InstallOutcome::Failed(FailCode(1))
    );
    // Only the trailing bytes are read.
    let mut big = vec![b'x'; 10 * 1024 * 1024];
    big.extend_from_slice(b"\nfailed (4)\n");
    assert_eq!(
        map_outcome(Some(1), &big),
        InstallOutcome::Failed(FailCode(4))
    );
}

struct Fake {
    script: Result<(), Refusal>,
    uid: Option<AllowedUid>,
    runs: Mutex<Vec<AdminArgv>>,
}

impl HelperInstaller for Fake {
    fn locate(&self, kind: ScriptKind) -> Result<CheckedScript, Refusal> {
        self.script?;
        let b = Path::new("/A.app");
        CheckedScript::new(
            kind,
            b,
            &PathBuf::from(format!(
                "/A.app/Contents/Resources/helper/{}",
                kind.file_name()
            )),
        )
    }
    fn uid(&self) -> Option<AllowedUid> {
        self.uid
    }
    fn run(&self, argv: &AdminArgv) -> InstallOutcome {
        self.runs.lock().unwrap().push(argv.clone());
        InstallOutcome::Done
    }
}

#[test]
fn run_op_refusals_never_run() {
    let refused = Fake {
        script: Err(Refusal::OutsideBundle),
        uid: AllowedUid::new(501),
        runs: Mutex::default(),
    };
    assert_eq!(
        run_op(&refused, HelperOp::Install),
        InstallOutcome::Refused(Refusal::OutsideBundle)
    );
    assert!(refused.runs.lock().unwrap().is_empty());
    let no_uid = Fake {
        script: Ok(()),
        uid: None,
        runs: Mutex::default(),
    };
    assert_eq!(
        run_op(&no_uid, HelperOp::Update),
        InstallOutcome::Refused(Refusal::BadUid)
    );
    assert!(no_uid.runs.lock().unwrap().is_empty());
    // Remove needs no uid.
    assert_eq!(run_op(&no_uid, HelperOp::Remove), InstallOutcome::Done);
    let runs = no_uid.runs.lock().unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].as_slice()[2].contains("uninstall.sh'\""));
}

/// Task 029.01 HS `uninstall_allowed_table` (D1, D2): Uninstall is allowed in every health
/// while nothing runs, and refused while any op runs.
#[test]
fn uninstall_allowed_table() {
    for h in healths() {
        let mut s = at(h);
        assert!(s.allows(HelperOp::Uninstall), "{h:?}");
        assert!(s.row().uninstall_enabled, "{h:?}");
        assert_eq!(
            s.request(HelperOp::Uninstall),
            Some(SetupEffect::Run(HelperOp::Uninstall)),
            "{h:?}"
        );
        assert_eq!(s.running(), Some(HelperOp::Uninstall));
    }
    for running in [
        HelperOp::Install,
        HelperOp::Update,
        HelperOp::Remove,
        HelperOp::Uninstall,
    ] {
        for h in healths() {
            let mut s = at(h);
            // Put `running` in the slot whatever the table says for `h`.
            s.running = Some(running);
            assert!(!s.allows(HelperOp::Uninstall));
            assert_eq!(s.request(HelperOp::Uninstall), None);
            assert!(!s.row().uninstall_enabled);
            assert_eq!(s.running(), Some(running));
        }
    }
    assert_eq!(HelperOp::Uninstall.running_text(), "Uninstalling…");
    assert_eq!(HelperOp::Uninstall.kind(), "uninstall");
    assert_eq!(HelperOp::Uninstall.script(), ScriptKind::Uninstall);
    assert_eq!(HelperOp::Uninstall.to_string(), "uninstall");
}

/// Task 029.01 HS `uninstall_done_effects` (D1).
#[test]
fn uninstall_done_effects() {
    let run = || {
        let mut s = at(HelperHealth::Ok(APP));
        assert!(s.request(HelperOp::Uninstall).is_some());
        s
    };
    let mut s = run();
    assert_eq!(
        s.on_done(HelperOp::Uninstall, InstallOutcome::Done),
        [SetupEffect::FinishUninstall]
    );
    assert_eq!(s.running(), None);
    assert_eq!(s.failure_text(), None);
    let mut s = run();
    assert_eq!(
        s.on_done(HelperOp::Uninstall, InstallOutcome::Cancelled),
        []
    );
    assert_eq!(s.failure_text(), None);
    let mut s = run();
    assert_eq!(
        s.on_done(HelperOp::Uninstall, InstallOutcome::Failed(FailCode(3))),
        [SetupEffect::Check]
    );
    let mut s = run();
    assert_eq!(
        s.on_done(
            HelperOp::Uninstall,
            InstallOutcome::Refused(Refusal::NotBundled)
        ),
        []
    );
    // A stale Remove end while Uninstall runs changes nothing.
    let mut s = run();
    assert_eq!(s.on_done(HelperOp::Remove, InstallOutcome::Done), []);
    assert_eq!(s.running(), Some(HelperOp::Uninstall));
    // Remove's Done keeps its own effects.
    let mut s = at(HelperHealth::Ok(APP));
    assert!(s.request(HelperOp::Remove).is_some());
    assert_eq!(
        s.on_done(HelperOp::Remove, InstallOutcome::Done),
        [SetupEffect::Check, SetupEffect::Nudge]
    );
}

/// Task 029.01 HS `uninstall_failure_texts` (§13.4).
#[test]
fn uninstall_failure_texts() {
    let mut s = at(HelperHealth::Ok(APP));
    s.request(HelperOp::Uninstall);
    s.on_done(HelperOp::Uninstall, InstallOutcome::Failed(FailCode(3)));
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Uninstall failed (exit 3)")
    );
    assert_eq!(s.row().note.as_deref(), Some("Uninstall failed (exit 3)"));
    let mut s = at(HelperHealth::Ok(APP));
    s.request(HelperOp::Uninstall);
    s.on_done(
        HelperOp::Uninstall,
        InstallOutcome::Refused(Refusal::NotBundled),
    );
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Uninstall failed (exit -1)")
    );
    let mut s = at(HelperHealth::Ok(APP));
    s.request(HelperOp::Remove);
    s.on_done(HelperOp::Remove, InstallOutcome::Failed(FailCode(3)));
    assert_eq!(
        s.failure_text().as_deref(),
        Some("Helper removal failed (exit 3)")
    );
}

/// Task 029.01 (§13.8): while Uninstall runs the tray item shows `Uninstalling…` disabled.
#[test]
fn uninstall_running_tray_action() {
    let mut s = at(HelperHealth::Missing);
    s.request(HelperOp::Uninstall);
    assert_eq!(s.tray_action(), Some(("Uninstalling…", false)));
    assert_eq!(s.row().status, "Uninstalling…");
    assert!(!s.row().enabled);
    assert!(s.blocks_connect());
}
