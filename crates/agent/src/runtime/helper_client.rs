//! The Agent's Helper client: `--ping-helper`'s `Hello` + `Ping`, one-shot commands, and the
//! long-lived `Subscribe` stream with reconnect and backoff.
//!
//! Every connection opens through `connect_stream`, which in debug builds panics on the main
//! thread (the socket is never touched there).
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
//! | a decode error, an ack other than `Hello{2}`, EOF, an I/O error, a connect failure, the deadline | — | `HelperDown` | yes, after backoff |
//!
//! `HelperDown` is sent once per outage (not again until a `StateChanged` was delivered). Each
//! reconnect waits [`backoff`] of the attempt count, which resets to 0 after a delivered
//! `StateChanged`; so a dropped subscription waits at least 1 s before the next attempt.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ocui_core::ipc::{
    ClientSession, ClientStep, FrameLen, IpcError, PROTOCOL_VERSION, Reply, Request,
    SessionFailure, SocketPath, Version, decode_reply, encode_zeroizing,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

use super::cookies::{KeeperSender, keeper_msg};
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
    /// Nothing listens on the socket (no file, or a dead socket).
    #[error("the Helper is not running")]
    NotRunning,
    /// Another I/O error.
    #[error("I/O error ({0:?})")]
    Io(io::ErrorKind),
    /// The exchange did not finish within the deadline.
    #[error("the Helper did not answer in time")]
    TimedOut,
    /// The Helper closed the connection before answering.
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
/// ended early (`false`) when `shutdown` turns `true` or its sender is gone.
pub struct TokioSleeper {
    /// Set to `true` to stop the loop.
    pub shutdown: tokio::sync::watch::Receiver<bool>,
    /// The length of one backoff second (1 s in the app; tests shorten it).
    pub unit: Duration,
}

impl Sleeper for TokioSleeper {
    fn sleep(&mut self, d: Duration) -> impl Future<Output = bool> + Send {
        let wait = self
            .unit
            .saturating_mul(u32::try_from(d.as_secs()).unwrap_or(u32::MAX));
        let shutdown = &mut self.shutdown;
        async move {
            if *shutdown.borrow() {
                return false;
            }
            tokio::select! {
                () = tokio::time::sleep(wait) => !*shutdown.borrow(),
                _ = shutdown.changed() => false,
            }
        }
    }
}

/// Sends `Hello`, waits for the ack, sends `Ping` and returns the Helper's version, all within
/// `deadline`.
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn ping(socket: &SocketPath, deadline: Duration) -> Result<Version, ClientError> {
    timeout(deadline, exchange(socket))
        .await
        .map_err(|_| ClientError::TimedOut)?
}

/// Opens the socket. The one place the Agent connects to the Helper; panics on the main thread
/// in debug builds.
async fn connect_stream(socket: &SocketPath) -> Result<UnixStream, ClientError> {
    crate::platform::debug_assert_off_main("helper socket");
    UnixStream::connect(socket.as_path())
        .await
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => ClientError::NotRunning,
            kind => ClientError::Io(kind),
        })
}

async fn exchange(socket: &SocketPath) -> Result<Version, ClientError> {
    let mut stream = connect_stream(socket).await?;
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
async fn open_session(socket: &SocketPath) -> Result<UnixStream, ClientError> {
    let mut stream = connect_stream(socket).await?;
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
pub async fn command(socket: &SocketPath, request: &Request) -> Result<Reply, ClientError> {
    let frame = encode_zeroizing(request).map_err(|_| ClientError::BadReply)?;
    command_frame(socket, &frame).await
}

/// As [`command`], with the request already encoded (a `Connect` is encoded before the socket is
/// opened, so a refusal writes nothing).
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn command_frame(socket: &SocketPath, frame: &[u8]) -> Result<Reply, ClientError> {
    command_frame_within(socket, frame, COMMAND_DEADLINE).await
}

/// As [`command_frame`], within `deadline` in place of [`COMMAND_DEADLINE`] (task 013's probe
/// waits longer).
///
/// # Errors
/// One [`ClientError`] per failure kind.
pub async fn command_frame_within(
    socket: &SocketPath,
    frame: &[u8],
    deadline: Duration,
) -> Result<Reply, ClientError> {
    let run = async {
        let mut stream = timeout(HANDSHAKE_DEADLINE, open_session(socket))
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
    socket: SocketPath,
    sink: Arc<dyn UiSink>,
    keeper: KeeperSender,
    mut sleeper: S,
    first_event_deadline: Duration,
) {
    let mut attempt = 0u32;
    let mut down_sent = false;
    loop {
        match subscription(&socket, sink.as_ref(), &keeper, first_event_deadline).await {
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
    socket: &SocketPath,
    sink: &dyn UiSink,
    keeper: &KeeperSender,
    deadline: Duration,
) -> End {
    let opening = async {
        let mut stream = open_session(socket).await?;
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

/// Writes one request from a frame buffer zeroized on drop (a `Connect` carries a password or
/// Session cookie).
async fn send(stream: &mut UnixStream, request: &Request) -> Result<(), ClientError> {
    let frame = encode_zeroizing(request).map_err(|_| ClientError::BadReply)?;
    send_frame(stream, &frame).await
}

/// Writes an encoded frame. When the write fails (the Helper may have refused and closed before
/// reading it, e.g. `PeerRejected`), the refusal it sent first is read and returned instead.
async fn send_frame(stream: &mut UnixStream, frame: &[u8]) -> Result<(), ClientError> {
    let Err(write_error) = stream.write_all(frame).await else {
        return Ok(());
    };
    match read_reply(stream).await {
        Ok(Reply::Error { code }) => Err(ClientError::Refused(code)),
        _ => Err(ClientError::Io(write_error.kind())),
    }
}

async fn read_reply(stream: &mut UnixStream) -> Result<Reply, ClientError> {
    let mut header = [0u8; 4];
    read_exact(stream, &mut header).await?;
    let len = FrameLen::from_header(header).map_err(|_| ClientError::BadReply)?;
    // Zeroized on drop: a `CookieIssued` body holds a Session cookie (task 008).
    let mut body = ocui_core::redact::Zeroizing::new(len.buffer());
    read_exact(stream, &mut body).await?;
    decode_reply(&body).map_err(|_| ClientError::BadReply)
}

async fn read_exact(stream: &mut UnixStream, buf: &mut [u8]) -> Result<(), ClientError> {
    match stream.read_exact(buf).await {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Err(ClientError::Closed),
        Err(e) => Err(ClientError::Io(e.kind())),
    }
}

#[cfg(test)]
#[path = "helper_client_tests.rs"]
mod tests;
