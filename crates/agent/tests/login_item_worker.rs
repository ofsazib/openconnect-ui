//! Task 021 T19, T20, T32: the login-item worker thread against a fake login item.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

#[path = "support/login_fake.rs"]
#[allow(dead_code, reason = "this binary uses a part of the fake")]
mod login_fake;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent::runtime::login_item_worker::{LOGIN_ITEM_THREAD, LoginItemWorker};
use agent::runtime::{UiMsg, UiSink};
use login_fake::FakeLoginItem;
use ocui_core::login_item::{
    AppLocation, LoginItemError, LoginItemJob, LoginItemRequest, LoginItemResult, LoginItemStatus,
    WindowEpoch,
};

const WAIT: Duration = Duration::from_secs(10);

struct ChanSink(Mutex<Sender<UiMsg>>);

impl UiSink for ChanSink {
    fn send(&self, msg: UiMsg) -> bool {
        self.0.lock().unwrap().send(msg).is_ok()
    }
}

fn worker(fake: &Arc<FakeLoginItem>) -> (LoginItemWorker, Receiver<UiMsg>) {
    let (tx, rx) = mpsc::channel();
    let w = LoginItemWorker::spawn(fake.clone(), Arc::new(ChanSink(Mutex::new(tx)))).unwrap();
    (w, rx)
}

fn result(rx: &Receiver<UiMsg>) -> LoginItemResult {
    match rx.recv_timeout(WAIT).expect("no result within 10 s") {
        UiMsg::LoginItemDone(r) => r,
        other => panic!("unexpected {other:?}"),
    }
}

fn req(epoch: WindowEpoch, job: LoginItemJob) -> LoginItemRequest {
    LoginItemRequest { epoch, job }
}

/// T19: every call runs on the worker thread, never the sender's; each result comes back as
/// `LoginItemDone`; `OpenLoginItems` sends none.
#[test]
fn calls_run_on_the_worker_thread() {
    let fake = FakeLoginItem::new(0);
    let (w, rx) = worker(&fake);
    let e = WindowEpoch::next();
    for job in [
        LoginItemJob::Read,
        LoginItemJob::Register,
        LoginItemJob::OpenLoginItems,
        LoginItemJob::Unregister,
    ] {
        assert!(w.send(req(e, job)));
    }
    let r = result(&rx);
    assert_eq!(
        (r.job, r.status),
        (LoginItemJob::Read, Ok(LoginItemStatus::NotRegistered))
    );
    let r = result(&rx);
    assert_eq!(
        (r.job, r.call, r.status),
        (LoginItemJob::Register, Ok(()), Ok(LoginItemStatus::Enabled))
    );
    let r = result(&rx);
    assert_eq!(
        (r.job, r.status),
        (LoginItemJob::Unregister, Ok(LoginItemStatus::NotRegistered))
    );
    assert!(w.finish());
    assert!(rx.try_recv().is_err(), "no result for OpenLoginItems");
    let calls = fake.calls();
    assert_eq!(
        fake.names(),
        [
            "status",
            "register",
            "status",
            "open",
            "unregister",
            "status"
        ]
    );
    for c in calls {
        assert_eq!(c.thread.as_deref(), Some(LOGIN_ITEM_THREAD), "{c:?}");
    }
}

/// T20: a second request sent while the first call is held runs only after it: two calls never
/// overlap.
#[test]
fn calls_are_serialized() {
    let fake = FakeLoginItem::gated(0);
    let (w, rx) = worker(&fake);
    let e = WindowEpoch::next();
    assert!(w.send(req(e, LoginItemJob::Register)));
    fake.wait_entered(1);
    assert!(w.send(req(e, LoginItemJob::Unregister)));
    assert!(w.send(req(e, LoginItemJob::Read)));
    // The first call is still held on the one worker thread: nothing else has started.
    assert_eq!(fake.names(), ["register"]);
    fake.open_gate();
    assert_eq!(result(&rx).job, LoginItemJob::Register);
    assert_eq!(result(&rx).job, LoginItemJob::Unregister);
    let last = result(&rx);
    assert_eq!(
        last.status,
        Ok(LoginItemStatus::NotRegistered),
        "the final status wins"
    );
    assert!(w.finish());
    assert_eq!(
        fake.names(),
        ["register", "status", "unregister", "status", "status"]
    );
    assert_eq!(fake.max_running(), 1);
}

/// T32 (task 021.01 AC4): the log line carries the job, the status tag, the location tag and
/// the error code only.
#[test]
fn log_line_carries_job_and_codes_only() {
    let logs = ocui_test_support::capture_logs();
    let fake = FakeLoginItem::new(0);
    fake.fail_register(LoginItemError::LaunchDeniedByUser);
    let (w, rx) = worker(&fake);
    let e = WindowEpoch::next();
    assert!(w.send(req(e, LoginItemJob::Register)));
    assert!(w.send(req(e, LoginItemJob::Register)));
    let failed = result(&rx);
    assert_eq!(failed.call, Err(LoginItemError::LaunchDeniedByUser));
    assert_eq!(failed.location, AppLocation::Applications);
    result(&rx);
    fake.set_location(AppLocation::Elsewhere);
    assert!(w.send(req(e, LoginItemJob::Read)));
    assert_eq!(result(&rx).location, AppLocation::Elsewhere);
    assert!(w.finish());
    let text = logs.text();
    assert!(
        text.contains(
            "event=\"login_item\" job=\"register\" status=\"not_registered\" location=\"applications\" error=11"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "event=\"login_item\" job=\"register\" status=\"enabled\" location=\"applications\""
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "event=\"login_item\" job=\"read\" status=\"enabled\" location=\"elsewhere\""
        ),
        "{text}"
    );
    assert!(!text.contains('/'), "{text}");
    assert!(!text.contains("Users"), "{text}");
}
