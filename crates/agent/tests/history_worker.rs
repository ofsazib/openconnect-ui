//! Task 027 T47–T49, T68: the history worker (its file jobs, its order, its logs).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use agent::runtime::history_worker::{HistoryDeps, HistoryJob, HistoryWorker};
use agent::runtime::{UiMsg, UiSink};
use ocui_core::history::{
    EndKind, HISTORY_FILE_NAME, MAX_AGE_SECS, ReadToken, SessionRecord, Tracker, TrackerEffect,
    decode, encode,
};
use ocui_core::login_item::WindowEpoch;
use ocui_core::profile::ProfileId;
use ocui_core::settings_model::{HistoryJob as TabJob, HistoryOutcome, HistoryRequest};
use ocui_core::traffic::{IfEntry, IfError, InterfaceTable, RawCounters};

const P: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const WALL: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(10);

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

/// A table whose `entries` waits until the test opens it.
#[derive(Default)]
struct HeldTable {
    open: Mutex<bool>,
    cv: Condvar,
}

impl HeldTable {
    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

impl InterfaceTable for HeldTable {
    fn entries(&self) -> Result<Vec<IfEntry>, IfError> {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.cv.wait(open).unwrap();
        }
        Ok(vec![IfEntry {
            name: "utun3".into(),
            addrs: vec!["10.8.0.5".parse().unwrap()],
            counters: Some(RawCounters { rx: 5, tx: 6 }),
        }])
    }
}

fn rec(ended_at: u64) -> SessionRecord {
    SessionRecord {
        profile_id: ProfileId::parse(P).unwrap(),
        started_at: ended_at.saturating_sub(5),
        ended_at,
        bytes_in: 1,
        bytes_out: 2,
        end: EndKind::Disconnected,
    }
}

fn worker(dir: &Path, table: Arc<dyn InterfaceTable>) -> (HistoryWorker, Receiver<UiMsg>) {
    let (tx, rx) = mpsc::channel();
    let w = HistoryWorker::spawn(
        HistoryDeps {
            table,
            zone: Arc::new(ocui_core::history::Utc),
            dir: Some(dir.to_owned()),
        },
        Arc::new(ChanSink(Mutex::new(tx))),
    )
    .unwrap();
    (w, rx)
}

fn file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(HISTORY_FILE_NAME)).unwrap()
}

fn records(dir: &Path) -> Vec<SessionRecord> {
    decode(file(dir).as_bytes()).unwrap().records
}

/// A read token, as only the tracker makes them.
fn token() -> (ReadToken, std::net::IpAddr) {
    let mut t = Tracker::new();
    let fx = t.on_state(
        &ocui_core::ipc::TunnelState::Connected {
            profile_id: ProfileId::parse(P).unwrap(),
            ip: "10.8.0.5".parse().unwrap(),
            since: WALL,
        },
        false,
        std::time::Instant::now(),
        WALL,
    );
    match fx[0] {
        TrackerEffect::Read(r) => (r.token, r.ip),
        TrackerEffect::Write(_) => panic!(),
    }
}

/// T47 (AC4 missing file): `Prune` creates a missing file (0600, the header only); it rewrites
/// a file with skipped lines and leaves a clean one alone.
#[test]
fn prune_creates_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let (w, _rx) = worker(dir.path(), Arc::new(HeldTable::default()));
    assert!(w.send(HistoryJob::Prune { wall: WALL }));
    assert!(w.finish());
    assert_eq!(file(dir.path()), "{\"version\":1}\n");
    let mode = std::fs::metadata(dir.path().join(HISTORY_FILE_NAME))
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(mode, 0o600);

    // A corrupt line and a 91-day-old record: rewritten without them.
    let old = rec(WALL - MAX_AGE_SECS - 86_400);
    let text = format!("{}garbage\n", encode(&[old, rec(WALL)]));
    std::fs::write(dir.path().join(HISTORY_FILE_NAME), &text).unwrap();
    let (w, _rx) = worker(dir.path(), Arc::new(HeldTable::default()));
    assert!(w.send(HistoryJob::Prune { wall: WALL }));
    assert!(w.finish());
    assert_eq!(file(dir.path()), encode(&[rec(WALL)]));
}

/// T48 (AC4): `Append` adds the record last and prunes to 200 and 90 days.
#[test]
fn append_prunes_and_rewrites() {
    let dir = tempfile::tempdir().unwrap();
    let mut list: Vec<_> = (0..200).map(|i| rec(WALL - 1000 + i)).collect();
    list[5] = rec(WALL - MAX_AGE_SECS - 1);
    std::fs::write(dir.path().join(HISTORY_FILE_NAME), encode(&list)).unwrap();
    let (w, _rx) = worker(dir.path(), Arc::new(HeldTable::default()));
    assert!(w.send(HistoryJob::Append {
        record: rec(WALL),
        wall: WALL
    }));
    assert!(w.finish());
    let got = records(dir.path());
    assert_eq!(got.len(), 200);
    assert_eq!(*got.last().unwrap(), rec(WALL));
    assert!(!got.contains(&rec(WALL - MAX_AGE_SECS - 1)));
    assert_eq!(got[0], rec(WALL - 1000), "only the 91-day-old one went");

    // A file of another version: nothing is written.
    std::fs::write(dir.path().join(HISTORY_FILE_NAME), "{\"version\":2}\n").unwrap();
    let (w, _rx) = worker(dir.path(), Arc::new(HeldTable::default()));
    assert!(w.send(HistoryJob::Append {
        record: rec(WALL),
        wall: WALL
    }));
    assert!(w.finish());
    assert_eq!(file(dir.path()), "{\"version\":2}\n");
}

/// T45 / review r1 security F1 (needs permanent test): a first line outside the codec's closed
/// list refuses the file: neither `Prune` nor `Append` rewrites it, and the tab answers
/// `Failed`. The last row is a construct defined only here.
#[test]
fn unknown_headers_leave_the_file_untouched() {
    let v1 = serde_json::to_string(&rec(WALL)).unwrap();
    for header in [
        r#"{"version":2}"#,
        r#"{"version":2,"compat":1}"#,
        r#"{"version":"2"}"#,
        r#"{"version":4294967296}"#,
        r#"{"version":2.0}"#,
        r#"{"version":1,"x":1}"#,
        r#"{"schema":2}"#,
        r#"{"version":2"#,
        "garbage",
        r#"{"zz_test_header":1}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(HISTORY_FILE_NAME);
        // A skipped line too, so `Prune` would write if it read the file.
        let content = format!("{header}\n{v1}\nnot a record\n");
        std::fs::write(&path, &content).unwrap();
        let (w, rx) = worker(dir.path(), Arc::new(HeldTable::default()));
        assert!(w.send(HistoryJob::Prune { wall: WALL }));
        assert!(w.send(HistoryJob::Append {
            record: rec(WALL + 1),
            wall: WALL
        }));
        assert!(w.send(HistoryJob::Tab(HistoryRequest {
            epoch: WindowEpoch::next(),
            job: TabJob::Load
        })));
        assert!(w.finish());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content, "{header}");
        let UiMsg::HistoryDone(r) = rx.recv_timeout(WAIT).unwrap() else {
            panic!("{header}")
        };
        assert!(matches!(r.outcome, HistoryOutcome::Failed(_)), "{header}");
    }
}

/// T49 (concurrency, §4c single writer): jobs run in send order on one thread: a `Clear` queued
/// between two `Append`s, behind a held read, leaves only the second record.
#[test]
fn jobs_run_in_send_order() {
    let dir = tempfile::tempdir().unwrap();
    let table = Arc::new(HeldTable::default());
    let (w, rx) = worker(dir.path(), table.clone());
    let (tok, ip) = token();
    assert!(w.send(HistoryJob::Read { token: tok, ip }));
    assert!(w.send(HistoryJob::Append {
        record: rec(WALL - 10),
        wall: WALL
    }));
    let epoch = WindowEpoch::next();
    assert!(w.send(HistoryJob::Tab(HistoryRequest {
        epoch,
        job: TabJob::Clear
    })));
    assert!(w.send(HistoryJob::Append {
        record: rec(WALL),
        wall: WALL
    }));
    table.release();
    assert!(w.finish());
    assert_eq!(records(dir.path()), vec![rec(WALL)]);
    let msgs: Vec<UiMsg> = rx.try_iter().collect();
    assert!(matches!(
        &msgs[0],
        UiMsg::Counters { token, sample: Ok(Some(s)) } if *token == tok && s.counters == RawCounters { rx: 5, tx: 6 }
    ));
    assert!(matches!(
        &msgs[1],
        UiMsg::HistoryDone(r) if r.outcome == HistoryOutcome::Cleared && r.epoch == epoch
    ));
    let _ = WAIT;
}

/// The `Tab` jobs: `Load` answers the records with their zone offsets; no directory answers
/// `Unavailable`; a bad file answers `Failed`.
#[test]
fn tab_jobs_answer() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(HISTORY_FILE_NAME), encode(&[rec(WALL)])).unwrap();
    let (w, rx) = worker(dir.path(), Arc::new(HeldTable::default()));
    let epoch = WindowEpoch::next();
    assert!(w.send(HistoryJob::Tab(HistoryRequest {
        epoch,
        job: TabJob::Load
    })));
    assert!(w.finish());
    let UiMsg::HistoryDone(r) = rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    assert_eq!(
        r.outcome,
        HistoryOutcome::Loaded {
            records: vec![(rec(WALL), 0)],
            skipped: 0
        }
    );

    std::fs::write(dir.path().join(HISTORY_FILE_NAME), "{\"version\":3}\n").unwrap();
    let (w, rx) = worker(dir.path(), Arc::new(HeldTable::default()));
    assert!(w.send(HistoryJob::Tab(HistoryRequest {
        epoch,
        job: TabJob::Load
    })));
    assert!(w.finish());
    let UiMsg::HistoryDone(r) = rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    assert!(matches!(r.outcome, HistoryOutcome::Failed(_)));

    let (tx, rx) = mpsc::channel();
    let w = HistoryWorker::spawn(HistoryDeps::none(), Arc::new(ChanSink(Mutex::new(tx)))).unwrap();
    assert!(w.send(HistoryJob::Prune { wall: WALL }));
    assert!(w.send(HistoryJob::Tab(HistoryRequest {
        epoch,
        job: TabJob::Clear
    })));
    assert!(w.finish());
    let UiMsg::HistoryDone(r) = rx.recv_timeout(WAIT).unwrap() else {
        panic!()
    };
    assert_eq!(r.outcome, HistoryOutcome::Unavailable);
}

/// T68 (no personal data in logs): the worker's lines carry no IP and no path.
#[test]
fn worker_logs_carry_no_ip_or_path() {
    let captured = ocui_test_support::capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let table = Arc::new(HeldTable::default());
    table.release();
    let (w, _rx) = worker(dir.path(), table);
    let (tok, ip) = token();
    assert!(w.send(HistoryJob::Read { token: tok, ip }));
    assert!(w.send(HistoryJob::Append {
        record: rec(WALL),
        wall: WALL
    }));
    assert!(w.finish());
    // A failed save: the directory is gone.
    let gone = dir.path().join("gone");
    let (tx, _rx2) = mpsc::channel();
    let w = HistoryWorker::spawn(
        HistoryDeps {
            table: Arc::new(HeldTable::default()),
            zone: Arc::new(ocui_core::history::Utc),
            dir: Some(gone.clone()),
        },
        Arc::new(ChanSink(Mutex::new(tx))),
    )
    .unwrap();
    assert!(w.send(HistoryJob::Append {
        record: rec(WALL),
        wall: WALL
    }));
    assert!(w.finish());
    let logs = captured.text();
    assert!(logs.contains("history_appended"), "{logs}");
    assert_eq!(logs.matches("history_appended").count(), 1, "{logs}");
    assert!(logs.contains("history_save_failed"), "{logs}");
    assert!(!logs.contains("10.8.0.5"), "{logs}");
    assert!(!logs.contains(dir.path().to_str().unwrap()), "{logs}");
    assert!(!format!("{:?}", HistoryJob::Read { token: tok, ip }).contains("10.8.0.5"));
}
