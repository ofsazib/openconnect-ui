//! Task 036.01: the control socket's accept loop (`runtime::control::serve_on`) backs off after
//! accept errors, logs each errno once per window and serves the next connection within 1 s of
//! the errors ending. A fake acceptor scripts the errors; tokio's clock is paused, so the gaps
//! between accept calls are exact.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent::runtime::control::{
    Acceptor, ControlSignature, OsPeers, Router, ServerConfig, serve_on,
};
use agent::runtime::{UiMsg, UiSink};
use ocui_core::control::{ControlReply, decode_reply};
use ocui_core::ipc::PeerPolicy;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::Notify;
use tokio::time::Instant;

const EMFILE: i32 = nix::libc::EMFILE;
const ENFILE: i32 = nix::libc::ENFILE;
const ECONNABORTED: i32 = nix::libc::ECONNABORTED;

/// What the fake acceptor returns next.
enum Step {
    Err(i32),
    /// An error without an OS error number (`io::ErrorKind::Other`).
    ErrNoErrno,
    Stream(UnixStream),
    /// Errors (`EMFILE`) until this much time has passed since the first call.
    ErrorsFor(Duration),
}

/// What one accept call returned, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Err,
    Ok,
}

#[derive(Default)]
struct Record {
    calls: Vec<(Instant, Call)>,
}

struct FakeAcceptor {
    script: VecDeque<Step>,
    record: Arc<Mutex<Record>>,
    done: Arc<Notify>,
    start: Option<Instant>,
}

impl Acceptor for FakeAcceptor {
    async fn next_stream(&mut self) -> io::Result<UnixStream> {
        let now = Instant::now();
        let start = *self.start.get_or_insert(now);
        loop {
            match self.script.front_mut() {
                Some(Step::ErrorsFor(d)) if now.duration_since(start) < *d => {
                    self.record.lock().unwrap().calls.push((now, Call::Err));
                    return Err(io::Error::from_raw_os_error(EMFILE));
                }
                Some(Step::ErrorsFor(_)) => {
                    self.script.pop_front();
                }
                Some(Step::Err(_)) => {
                    let Some(Step::Err(n)) = self.script.pop_front() else {
                        unreachable!()
                    };
                    self.record.lock().unwrap().calls.push((now, Call::Err));
                    return Err(io::Error::from_raw_os_error(n));
                }
                Some(Step::ErrNoErrno) => {
                    self.script.pop_front();
                    self.record.lock().unwrap().calls.push((now, Call::Err));
                    return Err(io::Error::other("no errno"));
                }
                Some(Step::Stream(_)) => {
                    let Some(Step::Stream(s)) = self.script.pop_front() else {
                        unreachable!()
                    };
                    self.record.lock().unwrap().calls.push((now, Call::Ok));
                    return Ok(s);
                }
                None => {
                    self.done.notify_one();
                    return std::future::pending().await;
                }
            }
        }
    }
}

struct NullSink;

impl UiSink for NullSink {
    fn send(&self, _msg: UiMsg) -> bool {
        true
    }
}

/// Runs the loop over `script` until the script is used up; returns the calls.
async fn run(script: Vec<Step>) -> Vec<(Instant, Call)> {
    let record = Arc::new(Mutex::new(Record::default()));
    let done = Arc::new(Notify::new());
    let acceptor = FakeAcceptor {
        script: script.into(),
        record: Arc::clone(&record),
        done: Arc::clone(&done),
        start: None,
    };
    let config = ServerConfig {
        policy: PeerPolicy {
            allowed_uid: nix::unistd::geteuid().as_raw(),
        },
        signature: ControlSignature::Disabled,
        peers: Arc::new(OsPeers),
        deadline: Duration::from_secs(5),
        activate: Arc::new(agent::runtime::control::ActivateGate::new()),
    };
    let task = tokio::spawn(serve_on(
        acceptor,
        config,
        Arc::new(NullSink),
        Arc::new(Router::new()),
    ));
    done.notified().await;
    task.abort();
    record.lock().unwrap().calls.clone()
}

fn gaps_ms(calls: &[(Instant, Call)]) -> Vec<u128> {
    calls
        .windows(2)
        .map(|w| w[1].0.duration_since(w[0].0).as_millis())
        .collect()
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

/// AC1, §13 line 1: a 10 s stream of `EMFILE` → one accept per backoff step (10 ms doubling to
/// 1 s, 16 calls in 10 s) and one log line.
#[tokio::test(start_paused = true)]
async fn emfile_stream_backs_off_to_one_second_with_one_log_line() {
    let logs = ocui_test_support::capture_logs();
    let calls = run(vec![Step::ErrorsFor(Duration::from_secs(10))]).await;
    assert!(calls.iter().all(|c| c.1 == Call::Err));
    assert_eq!(
        gaps_ms(&calls),
        [
            10, 20, 40, 80, 160, 320, 640, 1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000
        ]
    );
    assert_eq!(calls.len(), 16, "accept calls in 10 s");
    let text = logs.text();
    assert_eq!(count(&text, "control_accept_failed"), 1, "{text}");
    assert!(text.contains(&format!("errno={EMFILE}")), "{text}");
}

/// AC1 per kind: each errno, and the kind of an error without one, is logged once per window.
#[tokio::test(start_paused = true)]
async fn each_errno_is_logged_once_per_window() {
    let logs = ocui_test_support::capture_logs();
    let calls = run(vec![
        Step::Err(EMFILE),
        Step::Err(ENFILE),
        Step::Err(ECONNABORTED),
        Step::Err(EMFILE),
        Step::Err(ENFILE),
        Step::ErrNoErrno,
        Step::ErrNoErrno,
    ])
    .await;
    assert_eq!(gaps_ms(&calls), [10, 20, 40, 80, 160, 320]);
    let text = logs.text();
    assert_eq!(count(&text, "control_accept_failed"), 4, "{text}");
    assert_eq!(count(&text, "kind=Other\n"), 1, "{text}");
    for n in [EMFILE, ENFILE, ECONNABORTED] {
        assert_eq!(
            count(&text, &format!("errno={n}\n")),
            1,
            "errno {n}: {text}"
        );
    }
}

/// AC2, §13 line 2: after capped errors, the next connection is accepted and answered within
/// 1 s of the last error.
#[tokio::test(start_paused = true)]
async fn connection_after_capped_errors_is_served_within_one_second() {
    let logs = ocui_test_support::capture_logs();
    let (server, mut client) = UnixStream::pair().unwrap();
    let hello = br#"{"type":"Hello","version":1}"#;
    let mut frame = u32::try_from(hello.len()).unwrap().to_be_bytes().to_vec();
    frame.extend_from_slice(hello);
    client.write_all(&frame).await.unwrap();
    let mut script: Vec<Step> = (0..12).map(|_| Step::Err(EMFILE)).collect();
    script.push(Step::Stream(server));
    let calls = run(script).await;
    let last_error = calls[11];
    assert_eq!(last_error.1, Call::Err);
    assert_eq!(calls[12].1, Call::Ok);
    let to_accept = calls[12].0.duration_since(last_error.0);
    assert!(to_accept <= Duration::from_secs(1), "{to_accept:?}");
    assert_eq!(to_accept, Duration::from_secs(1), "the capped step");
    let mut h = [0u8; 4];
    client.read_exact(&mut h).await.unwrap();
    let mut body = vec![0u8; u32::from_be_bytes(h) as usize];
    client.read_exact(&mut body).await.unwrap();
    assert_eq!(
        decode_reply(&body).unwrap(),
        ControlReply::Hello { version: 1 }
    );
    let to_reply = Instant::now().duration_since(last_error.0);
    assert!(to_reply <= Duration::from_secs(1), "{to_reply:?}");
    let text = logs.text();
    assert_eq!(count(&text, "control_accept_recovered"), 1, "{text}");
    assert!(text.contains("errors=12"), "{text}");
}

/// §8, §13 line 3: error → success → error: the backoff starts again at 10 ms and the errno is
/// logged again (a new window).
#[tokio::test(start_paused = true)]
async fn success_resets_the_backoff() {
    let logs = ocui_test_support::capture_logs();
    let (server, _client) = UnixStream::pair().unwrap();
    let calls = run(vec![
        Step::Err(EMFILE),
        Step::Err(EMFILE),
        Step::Err(EMFILE),
        Step::Stream(server),
        Step::Err(EMFILE),
        Step::Err(EMFILE),
    ])
    .await;
    assert_eq!(gaps_ms(&calls), [10, 20, 40, 0, 10]);
    let text = logs.text();
    assert_eq!(count(&text, "control_accept_failed"), 2, "{text}");
    assert_eq!(count(&text, "control_accept_recovered"), 1, "{text}");
    assert!(text.contains("errors=3"), "{text}");
}
