//! A test-local Helper for the menu tests (task 009): speaks the v2 protocol on a temp socket,
//! records every frame it receives (raw bytes and kind), serves `Subscribe` with a configured
//! first state and later published events, and answers `Connect` / `Disconnect` from a script.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ocui_core::ipc::{Reply, Request, Teardown, TunnelState, decode_request, encode};

const WAIT: Duration = Duration::from_secs(10);

/// One received frame.
#[derive(Clone, Debug)]
pub struct Recorded {
    /// The request's `type`, or `invalid`.
    pub kind: &'static str,
    /// The whole frame body.
    pub raw: Vec<u8>,
}

/// What the fake answers to the next `Connect` or `Disconnect`.
pub enum Script {
    /// This reply.
    Reply(Reply),
    /// Close the connection without a reply.
    Close,
}

#[derive(Default)]
struct Shared {
    frames: Mutex<Vec<Recorded>>,
    frame_cv: Condvar,
    subscribers: Mutex<Vec<UnixStream>>,
    initial: Mutex<Option<TunnelState>>,
    replies: Mutex<VecDeque<Script>>,
    hold: Mutex<bool>,
    hold_cv: Condvar,
    /// Task 023.01: connections that found `hold` set (counted before they wait).
    held: Mutex<usize>,
    held_cv: Condvar,
    reply_hold: Mutex<bool>,
    reply_cv: Condvar,
    /// Task 029: the `Pong` version (`None`: the agent crate's version).
    version: Mutex<Option<ocui_core::ipc::Version>>,
    /// Task 029: refuse every `Hello` with `UnsupportedVersion`.
    refuse_hello: Mutex<bool>,
}

/// The fake Helper; it serves until the test process ends.
pub struct FakeHelper {
    _dir: Option<tempfile::TempDir>,
    path: PathBuf,
    shared: Arc<Shared>,
}

fn read_frame(s: &mut UnixStream) -> Option<Vec<u8>> {
    let mut header = [0u8; 4];
    s.read_exact(&mut header).ok()?;
    let mut body = vec![0u8; usize::try_from(u32::from_be_bytes(header)).ok()?];
    s.read_exact(&mut body).ok()?;
    Some(body)
}

const fn kind(r: &Request) -> &'static str {
    match r {
        Request::Hello { .. } => "Hello",
        Request::Ping {} => "Ping",
        Request::Connect { .. } => "Connect",
        Request::Disconnect {} => "Disconnect",
        Request::Status {} => "Status",
        Request::Subscribe {} => "Subscribe",
        Request::ProbeFingerprint { .. } => "ProbeFingerprint",
        Request::Suspend {} => "Suspend",
        Request::Kick {} => "Kick",
        Request::ProvideOtp { .. } => "ProvideOtp",
        Request::KillSwitchOff {} => "KillSwitchOff",
    }
}

impl FakeHelper {
    /// A fake on a fresh temp socket whose `Subscribe` streams start with `initial` (`None`: it
    /// stays silent).
    pub fn start(initial: Option<TunnelState>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("helper.sock");
        let shared = Self::listen(&path, initial);
        Self {
            _dir: Some(dir),
            path,
            shared,
        }
    }

    /// As [`FakeHelper::start`], at `path` (its directory must exist).
    pub fn start_at(path: &Path, initial: Option<TunnelState>) -> Self {
        Self {
            _dir: None,
            path: path.to_owned(),
            shared: Self::listen(path, initial),
        }
    }

    fn listen(path: &Path, initial: Option<TunnelState>) -> Arc<Shared> {
        let listener = UnixListener::bind(path).unwrap();
        let shared = Arc::new(Shared::default());
        *shared.initial.lock().unwrap() = initial;
        let server = Arc::clone(&shared);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let shared = Arc::clone(&server);
                std::thread::spawn(move || serve(stream, &shared));
            }
        });
        shared
    }

    /// Task 029: answers `Ping` with `v` from now on.
    #[allow(dead_code, reason = "used by the Helper install tests only")]
    pub fn set_version(&self, v: ocui_core::ipc::Version) {
        *self.shared.version.lock().unwrap() = Some(v);
    }

    /// Task 029: refuses every `Hello` with `UnsupportedVersion` from now on.
    #[allow(dead_code, reason = "used by the Helper install tests only")]
    pub fn refuse_hello(&self) {
        *self.shared.refuse_hello.lock().unwrap() = true;
    }

    /// The socket path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The answer to the next `Connect`, `Disconnect`, `ProbeFingerprint` or `ProvideOtp`
    /// (default: `Connecting` / `Disconnected` / `ProbeFailed { Network }` /
    /// `Refused { NotAwaitingOtp }`).
    pub fn script(&self, s: Script) {
        self.shared.replies.lock().unwrap().push_back(s);
    }

    /// New connections wait before reading `Hello` until [`FakeHelper::release`].
    pub fn hold(&self) {
        *self.shared.hold.lock().unwrap() = true;
    }

    /// `Suspend` and `Kick` replies wait (after the frame is recorded) until
    /// [`FakeHelper::release_replies`] (task 014).
    #[allow(
        dead_code,
        reason = "used by reconnect_flow (task 014), not by menu_flow"
    )]
    pub fn hold_replies(&self) {
        *self.shared.reply_hold.lock().unwrap() = true;
    }

    /// Lets held `Suspend` / `Kick` replies go.
    #[allow(
        dead_code,
        reason = "used by reconnect_flow (task 014), not by menu_flow"
    )]
    pub fn release_replies(&self) {
        *self.shared.reply_hold.lock().unwrap() = false;
        self.shared.reply_cv.notify_all();
    }

    /// Waits until `n` connections in all found [`FakeHelper::hold`] set (each counted once,
    /// before it waits), 10 s at most (task 023.01).
    #[allow(dead_code, reason = "used by trusted_flow only")]
    pub fn wait_held(&self, n: usize) {
        let end = Instant::now() + WAIT;
        let mut held = self.shared.held.lock().unwrap();
        while *held < n {
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "no {n} held connection(s) within 10 s");
            held = self.shared.held_cv.wait_timeout(held, left).unwrap().0;
        }
    }

    /// Lets held connections go on.
    pub fn release(&self) {
        *self.shared.hold.lock().unwrap() = false;
        self.shared.hold_cv.notify_all();
    }

    /// Writes `reply` to every open `Subscribe` stream.
    pub fn publish(&self, reply: &Reply) {
        let frame = encode(reply).unwrap();
        for s in self.shared.subscribers.lock().unwrap().iter_mut() {
            let _ = s.write_all(&frame);
        }
    }

    /// Every frame received so far.
    pub fn frames(&self) -> Vec<Recorded> {
        self.shared.frames.lock().unwrap().clone()
    }

    /// The received frames of `kind`.
    pub fn of_kind(&self, kind: &str) -> Vec<Recorded> {
        self.frames()
            .into_iter()
            .filter(|f| f.kind == kind)
            .collect()
    }

    /// Waits until `n` frames of `kind` arrived (10 s at most) and returns them.
    pub fn wait_for(&self, kind: &str, n: usize) -> Vec<Recorded> {
        let end = Instant::now() + WAIT;
        let mut frames = self.shared.frames.lock().unwrap();
        loop {
            let got: Vec<_> = frames.iter().filter(|f| f.kind == kind).cloned().collect();
            if got.len() >= n {
                return got;
            }
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "no {n} {kind} frame(s) within 10 s");
            frames = self.shared.frame_cv.wait_timeout(frames, left).unwrap().0;
        }
    }

    /// Waits until `n` `Subscribe` streams are registered.
    pub fn wait_subscribers(&self, n: usize) {
        let end = Instant::now() + WAIT;
        while self.shared.subscribers.lock().unwrap().len() < n {
            assert!(Instant::now() < end, "no {n} subscriber(s) within 10 s");
            std::thread::yield_now();
        }
    }
}

fn record(shared: &Shared, raw: Vec<u8>) -> Option<Request> {
    let decoded = decode_request(&raw).ok();
    let kind = decoded.as_ref().map_or("invalid", kind);
    shared.frames.lock().unwrap().push(Recorded { kind, raw });
    shared.frame_cv.notify_all();
    decoded
}

/// Task 029: refuses the `Hello` with `UnsupportedVersion` when set to; `true` when it did.
fn refused_hello(s: &mut UnixStream, shared: &Shared) -> bool {
    if !*shared.refuse_hello.lock().unwrap() {
        return false;
    }
    let _ = s.write_all(
        &encode(&Reply::Error {
            code: ocui_core::ipc::IpcError::UnsupportedVersion,
        })
        .unwrap(),
    );
    true
}

/// Task 029: the `Pong` with the set version (default: the agent crate's).
fn pong(shared: &Shared) -> Reply {
    let v = shared
        .version
        .lock()
        .unwrap()
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").parse().unwrap());
    Reply::Pong { helper_version: v }
}

fn serve(mut s: UnixStream, shared: &Shared) {
    {
        let mut held = shared.hold.lock().unwrap();
        if *held {
            *shared.held.lock().unwrap() += 1;
            shared.held_cv.notify_all();
        }
        while *held {
            held = shared.hold_cv.wait(held).unwrap();
        }
    }
    let Some(hello) = read_frame(&mut s) else {
        return;
    };
    record(shared, hello);
    if refused_hello(&mut s, shared) {
        return;
    }
    let _ = s.write_all(
        &encode(&Reply::Hello {
            protocol_version: 2,
        })
        .unwrap(),
    );
    let Some(raw) = read_frame(&mut s) else {
        return;
    };
    let reply = match record(shared, raw) {
        Some(Request::Subscribe {}) => {
            if let Some(state) = shared.initial.lock().unwrap().clone() {
                let _ = s.write_all(&encode(&Reply::StateChanged { state }).unwrap());
            }
            shared
                .subscribers
                .lock()
                .unwrap()
                .push(s.try_clone().unwrap());
            // Keep the stream open until the Agent closes it.
            let _ = read_frame(&mut s);
            return;
        }
        Some(Request::Connect { profile, .. }) => {
            let default = Reply::Connecting {
                profile_id: profile.profile().id(),
            };
            shared
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Script::Reply(default))
        }
        // Task 029: the Helper check's `Ping`.
        Some(Request::Ping {}) => Script::Reply(pong(shared)),
        // Task 013: no default pin; an unscripted probe gets `ProbeFailed { Network }`.
        Some(Request::ProbeFingerprint { .. }) => shared
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Script::Reply(Reply::ProbeFailed {
                reason: ocui_core::ipc::ProbeFailure::Network,
            })),
        Some(Request::Disconnect {}) => {
            shared
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Script::Reply(Reply::Disconnected {
                    how: Teardown::Clean,
                }))
        }
        // Task 018: an unscripted `ProvideOtp` is refused.
        Some(Request::ProvideOtp { .. }) => {
            shared
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Script::Reply(Reply::Refused {
                    error: ocui_core::ipc::TunnelError::NotAwaitingOtp,
                }))
        }
        Some(request @ (Request::Suspend {} | Request::Kick {} | Request::KillSwitchOff {})) => {
            let mut held = shared.reply_hold.lock().unwrap();
            while *held {
                held = shared.reply_cv.wait(held).unwrap();
            }
            drop(held);
            Script::Reply(match request {
                Request::Suspend {} => Reply::Suspended {
                    how: ocui_core::ipc::SuspendHow::Hangup,
                },
                // Task 032: `KillSwitchOff` is answered `KillSwitchCleared`.
                Request::KillSwitchOff {} => Reply::KillSwitchCleared {},
                _ => Reply::Kicked {},
            })
        }
        _ => Script::Close,
    };
    if let Script::Reply(r) = reply {
        let _ = s.write_all(&encode(&r).unwrap());
    }
}
