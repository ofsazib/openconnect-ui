//! The Agent's Helper client: `--ping-helper`'s `Hello` + `Ping`, one-shot commands, and the
//! long-lived `Subscribe` stream with reconnect and backoff.
//!
//! Every connection opens through `connect`, which in debug builds panics on the main thread
//! (the Helper connection is never touched there), from a [`HelperEndpoint`] (task 030.01: the
//! XPC Mach service; [`Link::recv`] maps the connection's events, `Interrupted` and `Invalid`
//! included, to [`ClientError`]s).
//!
//! [`subscribe_loop`]: one attempt = connect + `Hello` + ack + `Subscribe` + the first
//! `StateChanged`, all within its first-event deadline (one timeout around the whole sequence);
//! after the first event, reads have no deadline. Stream outcomes (closed table):
//!
//! | reply / condition | keeper | message to the UI | reconnect |
//! | --- | --- | --- | --- |
//! | `StateChanged{state}` | `keeper_msg` when `Some` | `State(state)` | no |
//! | `CookieIssued` | `Issued` | none | no |
//! | `OtpRequested` (task 018) | — | `OtpRequested{profile_id, label}` | no |
//! | `KillSwitchChanged{kill_switch}` (task 032) | — | `KillSwitch(kill_switch)` | no |
//! | `Error{Lagged}`, `Error{TooManySubscribers}` | — | none | yes, after backoff |
//! | any other reply (`Error` with another code, `Hello`, `Pong`, `Connecting`, `Disconnected`, `Status`, `Refused`, `Fingerprint`, `ProbeFailed`, `Suspended`, `Kicked`, `KillSwitchCleared`) | — | `HelperDown` | yes, after backoff |
//! | a decode error, an ack other than `Hello{2}`, the connection ending (`XPC_ERROR_CONNECTION_INTERRUPTED` / `_INVALID`, EOF), an I/O error, a connect failure, the deadline | — | `HelperDown` | yes, after backoff |
//!
//! `HelperDown` is sent once per outage (not again until a `StateChanged` was delivered). Each
//! reconnect waits [`backoff`] of the attempt count, which resets to 0 after a delivered
//! `StateChanged`; so a dropped subscription waits at least 1 s before the next attempt.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ocui_core::ipc::{
    ClientSession, ClientStep, IpcError, PROTOCOL_VERSION, Reply, Request, SessionFailure, Version,
    encode_zeroizing,
};
use tokio::time::timeout;

use super::cookies::{KeeperSender, keeper_msg};
use super::link::{HelperEndpoint, Link};
use super::{UiMsg, UiSink};

/// The deadline of connect + `Hello` + ack.
pub const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(5);
/// The deadline of a one-shot command (session, one request, one reply).
pub const COMMAND_DEADLINE: Duration = Duration::from_secs(30);
/// The deadline of a subscription attempt up to its first `StateChanged`.
pub const FIRST_EVENT_DEADLINE: Duration = Duration::from_secs(5);

/// Why a client exchange failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    /// No Helper answered: the Mach service is not available (the connection was invalid before
    /// any reply), or the test socket is absent or dead.
    #[error("the Helper is not running")]
    NotRunning,
    /// Another I/O error.
    #[error("I/O error ({0:?})")]
    Io(io::ErrorKind),
    /// The exchange did not finish within the deadline.
    #[error("the Helper did not answer in time")]
    TimedOut,
    /// The Helper closed the connection before answering (an interrupted or ended connection).
    #[error("the Helper closed the connection")]
    Closed,
    /// The Helper refused with this code.
    #[error("the Helper refused the request ({0:?})")]
    Refused(IpcError),
    /// The reply was malformed or out of order.
    #[error("the Helper sent a malformed or unexpected reply")]
    BadReply,
}

impl ClientError {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::Io(_) => "io",
            Self::TimedOut => "timed_out",
            Self::Closed => "closed",
            Self::Refused(_) => "refused",
            Self::BadReply => "bad_reply",
        }
    }
}

/// The wait before reconnect attempt `attempt` (0-based): 1, 2, 4, 8, 16 s, then 30 s.
#[must_use]
pub const fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(match attempt {
        0 => 1,
        1 => 2,
        2 => 4,
        3 => 8,
        4 => 16,
        _ => 30,
    })
}

/// Waits between subscription attempts.
pub trait Sleeper: Send {
    /// Waits `d`; `false` stops the loop.
    fn sleep(&mut self, d: Duration) -> impl Future<Output = bool> + Send;
}

/// The production sleeper: `tokio::time::sleep` of the backoff scaled by `unit` per second,
/// ended early (`false`) when `shutdown` turns `true` or its sender is gone, and ended early
/// with `true` (the next attempt starts now) when `nudge` changes (task 029: after a Helper
/// install).
pub struct TokioSleeper {
    /// Set to `true` to stop the loop.
    pub shutdown: tokio::sync::watch::Receiver<bool>,
    /// The length of one backoff second (1 s in the app; tests shorten it).
    pub unit: Duration,
    /// A change ends the current wait (task 029); `None`: no nudge.
    pub nudge: Option<tokio::sync::watch::Receiver<u64>>,
}

impl Sleeper for TokioSleeper {
    fn sleep(&mut self, d: Duration) -> impl Future<Output = bool> + Send {
        let wait = self
            .unit
            .saturating_mul(u32::try_from(d.as_secs()).unwrap_or(u32::MAX));
        let shutdown = &mut self.shutdown;
        let nudge = self.nudge.as_mut();
        async move {
            if *shutdown.borrow() {
                return false;
            }
            let nudged = async move {
                match nudge {
                    Some(n) => {
                        // A sender gone never nudges: wait for the sleep instead.
                        if n.changed().await.is_err() {
                            std::future::pending::<()>().await;
                        }
                    }
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                () = tokio::time::sleep(wait) => !*shutdown.borrow(),
                _ = shutdown.changed() => false,
                () = nudged => !*shutdown.borrow(),
            }
        }
    }
}

/// Sends `Hello`, waits for the ack, sends `Ping` and returns the Helper's version, all within
/// `deadline`.
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn ping(helper: &HelperEndpoint, deadline: Duration) -> Result<Version, ClientError> {
    timeout(deadline, exchange(helper))
        .await
        .map_err(|_| ClientError::TimedOut)?
}

/// Opens a connection. The one place the Agent connects to the Helper; panics on the main thread
/// in debug builds.
#[allow(
    clippy::unused_async,
    reason = "kept async: every caller awaits it on a runtime worker"
)]
async fn connect(helper: &HelperEndpoint) -> Result<Link, ClientError> {
    crate::platform::debug_assert_off_main("helper connection");
    helper.open()
}

async fn exchange(helper: &HelperEndpoint) -> Result<Version, ClientError> {
    let mut stream = connect(helper).await?;
    let [hello, ping] = ClientSession::opening();
    let mut session = ClientSession::new();
    send(&mut stream, &hello).await?;
    let mut ping = Some(ping);
    loop {
        match session.on_reply(read_reply(&mut stream).await?) {
            ClientStep::AwaitPong => {
                if let Some(request) = ping.take() {
                    send(&mut stream, &request).await?;
                }
            }
            ClientStep::Done(version) => return Ok(version),
            ClientStep::Failed(SessionFailure::Refused(code)) => {
                return Err(ClientError::Refused(code));
            }
            ClientStep::Failed(SessionFailure::BadReply) => return Err(ClientError::BadReply),
        }
    }
}

/// Connect + `Hello` + ack (`Hello{2}`; an `Error{code}` → `Refused`, anything else →
/// `BadReply`).
async fn open_session(helper: &HelperEndpoint) -> Result<Link, ClientError> {
    let mut stream = connect(helper).await?;
    send(
        &mut stream,
        &Request::Hello {
            protocol_version: PROTOCOL_VERSION,
        },
    )
    .await?;
    match read_reply(&mut stream).await? {
        Reply::Hello { protocol_version } if protocol_version == PROTOCOL_VERSION => Ok(stream),
        Reply::Error { code } => Err(ClientError::Refused(code)),
        _ => Err(ClientError::BadReply),
    }
}

/// One command: a session, `request`, one reply, within [`COMMAND_DEADLINE`].
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn command(helper: &HelperEndpoint, request: &Request) -> Result<Reply, ClientError> {
    let frame = encode_zeroizing(request).map_err(|_| ClientError::BadReply)?;
    command_frame(helper, &frame).await
}

/// As [`command`], with the request already encoded (a `Connect` is encoded before the
/// connection is opened, so a refusal sends nothing).
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn command_frame(helper: &HelperEndpoint, frame: &[u8]) -> Result<Reply, ClientError> {
    command_frame_within(helper, frame, COMMAND_DEADLINE).await
}

/// As [`command_frame`], within `deadline` in place of [`COMMAND_DEADLINE`] (task 013's probe
/// waits longer).
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn command_frame_within(
    helper: &HelperEndpoint,
    frame: &[u8],
    deadline: Duration,
) -> Result<Reply, ClientError> {
    let run = async {
        let mut stream = timeout(HANDSHAKE_DEADLINE, open_session(helper))
            .await
            .map_err(|_| ClientError::TimedOut)??;
        send_frame(&mut stream, frame).await?;
        read_reply(&mut stream).await
    };
    timeout(deadline, run)
        .await
        .map_err(|_| ClientError::TimedOut)?
}

/// How one subscription ended.
enum End {
    /// The UI receiver is gone: stop.
    SinkClosed,
    /// The connection is dropped.
    Dropped {
        /// A `StateChanged` was delivered on it.
        delivered: bool,
        /// Whether the UI is told `HelperDown`.
        down: bool,
    },
}

/// What one stream reply does (the module docs' table).
enum Step {
    State,
    Cookie,
    Otp,
    KillSwitch,
    Resubscribe,
    Down,
}

const fn step_of(reply: &Reply) -> Step {
    match reply {
        Reply::StateChanged { .. } => Step::State,
        Reply::CookieIssued { .. } => Step::Cookie,
        Reply::OtpRequested { .. } => Step::Otp,
        Reply::KillSwitchChanged { .. } => Step::KillSwitch,
        Reply::Error {
            code: IpcError::Lagged | IpcError::TooManySubscribers,
        } => Step::Resubscribe,
        Reply::Error { .. }
        | Reply::Hello { .. }
        | Reply::Pong { .. }
        | Reply::Connecting { .. }
        | Reply::Disconnected { .. }
        | Reply::Status { .. }
        | Reply::Refused { .. }
        | Reply::Fingerprint { .. }
        | Reply::ProbeFailed { .. }
        | Reply::Suspended { .. }
        | Reply::KillSwitchCleared {}
        | Reply::Kicked {} => Step::Down,
    }
}

/// Runs subscriptions until `sink` refuses or `sleeper` returns `false`; see the module docs.
pub async fn subscribe_loop<S: Sleeper>(
    helper: HelperEndpoint,
    sink: Arc<dyn UiSink>,
    keeper: KeeperSender,
    mut sleeper: S,
    first_event_deadline: Duration,
) {
    let mut attempt = 0u32;
    let mut down_sent = false;
    loop {
        match subscription(&helper, sink.as_ref(), &keeper, first_event_deadline).await {
            End::SinkClosed => return,
            End::Dropped { delivered, down } => {
                if delivered {
                    attempt = 0;
                    down_sent = false;
                }
                if down && !down_sent {
                    if !sink.send(UiMsg::HelperDown) {
                        return;
                    }
                    down_sent = true;
                }
                tracing::debug!(event = "helper_stream_dropped", down, attempt);
            }
        }
        if !sleeper.sleep(backoff(attempt)).await {
            return;
        }
        attempt = attempt.saturating_add(1);
    }
}

async fn subscription(
    helper: &HelperEndpoint,
    sink: &dyn UiSink,
    keeper: &KeeperSender,
    deadline: Duration,
) -> End {
    let opening = async {
        let mut stream = open_session(helper).await?;
        send(&mut stream, &Request::Subscribe {}).await?;
        loop {
            let reply = read_reply(&mut stream).await?;
            if let Step::Cookie = step_of(&reply) {
                forward(keeper, &reply);
                continue;
            }
            return Ok::<_, ClientError>((stream, reply));
        }
    };
    let (mut stream, mut reply) = match timeout(deadline, opening).await {
        Ok(Ok(first)) => first,
        Ok(Err(e)) => {
            tracing::debug!(event = "helper_subscribe_failed", error = e.kind());
            return End::Dropped {
                delivered: false,
                down: true,
            };
        }
        Err(_) => {
            tracing::debug!(event = "helper_subscribe_failed", error = "timed_out");
            return End::Dropped {
                delivered: false,
                down: true,
            };
        }
    };
    let mut delivered = false;
    loop {
        match (step_of(&reply), &reply) {
            (Step::State, Reply::StateChanged { state }) => {
                forward(keeper, &reply);
                if !sink.send(UiMsg::State(state.clone())) {
                    return End::SinkClosed;
                }
                delivered = true;
            }
            (Step::Cookie, _) => forward(keeper, &reply),
            (Step::Otp, Reply::OtpRequested { profile_id, label }) => {
                let msg = UiMsg::OtpRequested {
                    profile_id: *profile_id,
                    label: label.clone(),
                };
                if !sink.send(msg) {
                    return End::SinkClosed;
                }
            }
            (Step::KillSwitch, Reply::KillSwitchChanged { kill_switch }) => {
                if !sink.send(UiMsg::KillSwitch(*kill_switch)) {
                    return End::SinkClosed;
                }
            }
            (Step::Resubscribe, _) => {
                return End::Dropped {
                    delivered,
                    down: false,
                };
            }
            // `Step::State` / `Step::Otp` / `Step::KillSwitch` are only given for a
            // `StateChanged` / an `OtpRequested` / a `KillSwitchChanged` (matched above).
            (Step::State | Step::Otp | Step::KillSwitch | Step::Down, _) => {
                return End::Dropped {
                    delivered,
                    down: true,
                };
            }
        }
        reply = match read_reply(&mut stream).await {
            Ok(r) => r,
            Err(_) => {
                return End::Dropped {
                    delivered,
                    down: true,
                };
            }
        };
    }
}

fn forward(keeper: &KeeperSender, reply: &Reply) {
    if let Some(msg) = keeper_msg(reply) {
        let _ = keeper.send(msg);
    }
}

/// Sends one request from a frame buffer zeroized on drop (a `Connect` carries a password or
/// Session cookie).
async fn send(stream: &mut Link, request: &Request) -> Result<(), ClientError> {
    let frame = encode_zeroizing(request).map_err(|_| ClientError::BadReply)?;
    send_frame(stream, &frame).await
}

/// Sends an encoded frame. When the send fails (the Helper may have refused and closed before
/// reading it, e.g. a socket `PeerRejected`), a refusal it sent first is read and returned
/// instead, or `NotRunning` when the connection was invalid before any reply.
async fn send_frame(stream: &mut Link, frame: &[u8]) -> Result<(), ClientError> {
    let Err(send_error) = stream.send(frame) else {
        return Ok(());
    };
    match stream.recv().await {
        Ok(Reply::Error { code }) => Err(ClientError::Refused(code)),
        // The connection was invalid before any reply: no Helper answered.
        Err(ClientError::NotRunning) => Err(ClientError::NotRunning),
        _ => Err(send_error),
    }
}

async fn read_reply(stream: &mut Link) -> Result<Reply, ClientError> {
    stream.recv().await
}

#[cfg(test)]
#[path = "helper_client_tests.rs"]
mod tests;
