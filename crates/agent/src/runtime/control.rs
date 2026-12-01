//! The Agent's control socket (task 036): the `ocui` command-line companion's way into the
//! Agent, served on the Agent's tokio runtime.
//!
//! [`bind`] prepares `<data dir>/agent.sock` ([`ocui_core::control::CONTROL_SOCKET_NAME`]): the
//! data directory through `profiles::ensure_private_dir` (a real directory, mode 0700; a symlink
//! is refused), a path of at most [`MAX_SOCKET_PATH`] bytes, then the stale-socket rule (closed
//! list over `symlink_metadata`): absent → bind; a socket nobody accepts on → removed and bound;
//! a socket that accepts (another Agent serves it), a symlink, any other file type or an inspect
//! error → [`BindRefusal`], nothing bound or removed. The bound socket gets mode 0600; its
//! `(dev, ino)` is kept in the [`BoundSocket`], whose [`BoundSocket::remove_if_ours`] removes the
//! path only while it still names that socket.
//!
//! [`serve`] accepts connections ([`serve_on`] over an [`Acceptor`]). An accept error pauses the
//! loop by `ocui_core::control::accept`'s schedule (10 ms doubling to 1 s; the next accept only
//! after the pause; a success resets it) and is logged as `control_accept_failed` with its errno
//! (or its error kind when it has none) only when it is the first of that errno or kind since the
//! last success, for at most 8 of them; the first success after errors logs
//! `control_accept_recovered` with their count. Each accepted connection, in this order (every
//! refusal writes `Error { error }` within the write deadline and closes; nothing reaches the
//! controller):
//!
//! 1. at most [`MAX_CLIENTS`] (4) connections at once: one more → `TooManyClients`;
//! 2. the peer's uid ([`PeerSource::uid`], `getpeereid`) before any read: an error or a uid other
//!    than the Agent's → `PeerRejected`;
//! 3. a team-id build only ([`ControlSignature::Enforced`]): the peer's audit token, verified on
//!    the blocking pool within [`SIGNATURE_CHECK_TIMEOUT`] (2 s); only `Ok` passes (an error, a
//!    timeout or a panic → `PeerRejected`), and the token is read again before each frame (a
//!    changed or unreadable token → `PeerRejected`);
//! 4. frames, each within the frame deadline (5 s; header and body): the session's closed table
//!    (`ocui_core::control::session`); a deadline passing → `ReadTimeout`; a zero length →
//!    `Malformed`; a length above 64 KiB → `FrameTooLarge` (no body read); end of file → closed
//!    with no reply;
//! 5. `Activate { what }` (task 037) passes the [`ActivateGate`]: while it is open the command
//!    goes to the main thread as [`UiMsg::Activate`] and is answered `Activated {}` here, on the
//!    runtime, as soon as the sink took it (the main thread may be inside a modal). Once the
//!    controller closed the gate (a Quit was chosen: the Disconnect-and-Quit wait or the exit),
//!    or when the sink is gone, nothing is forwarded and the connection closes with no reply
//!    (`control_activate_dropped reason=quitting|sink_gone`), so the second launch retries.
//!    Every other command goes to the main
//!    thread as [`UiMsg::Control`]; the controller's replies come
//!    back through the [`Router`] and are written, each within the write deadline, until the
//!    final one. A frame or end of file from the client before then ends the connection (a frame
//!    gets `UnexpectedMessage`) and sends [`UiMsg::ControlGone`].
//!
//! Log lines carry the connection's ticket, the reply or refusal kind and the peer check kind;
//! never a Profile name, a host or a frame.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ocui_core::control::accept::{AcceptBackoff, AcceptErrorKey};
use ocui_core::control::session::{ControlSession, SessionStep};
use ocui_core::control::{
    CONTROL_SOCKET_NAME, ControlCommand, ControlError, ControlReply, MAX_SOCKET_PATH,
};
use ocui_core::ipc::{
    FrameLen, HEADER_LEN, IpcError, PeerPolicy, SIGNATURE_CHECK_TIMEOUT, SignatureFailure, encode,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

use super::{UiMsg, UiSink};

/// How many control connections are open at most.
pub const MAX_CLIENTS: usize = 4;

/// The deadline of each client frame until the command is read, and of each reply's write.
pub const FRAME_DEADLINE: Duration = Duration::from_secs(5);

/// How many replies wait per connection (a command has at most two).
const REPLY_QUEUE: usize = 4;

/// One control connection's id, as the controller sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ControlTicket(u64);

impl ControlTicket {
    /// A ticket with this number (the [`Router`] makes them; tests make their own).
    #[must_use]
    pub const fn new(n: u64) -> Self {
        Self(n)
    }

    /// The number, for logs.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Where the controller sends a connection's replies.
pub trait ControlReplies: Send + Sync {
    /// Queues `reply` for `ticket`; `false` when that connection is gone or its queue is full
    /// (the reply is dropped and logged `control_reply_dropped`). Never blocks.
    fn send(&self, ticket: ControlTicket, reply: ControlReply) -> bool;
}

/// The connections waiting for the controller's replies.
#[derive(Default)]
pub struct Router {
    next: AtomicU64,
    waiting: Mutex<HashMap<ControlTicket, mpsc::Sender<ControlReply>>>,
}

impl Router {
    /// An empty router.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn register(&self) -> (ControlTicket, mpsc::Receiver<ControlReply>) {
        let ticket = ControlTicket(self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let (tx, rx) = mpsc::channel(REPLY_QUEUE);
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(ticket, tx);
        (ticket, rx)
    }

    fn remove(&self, ticket: ControlTicket) {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&ticket);
    }
}

impl ControlReplies for Router {
    fn send(&self, ticket: ControlTicket, reply: ControlReply) -> bool {
        let kind = reply.kind();
        let sent = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&ticket)
            .is_some_and(|tx| tx.try_send(reply).is_ok());
        if !sent {
            tracing::info!(event = "control_reply_dropped", ticket = ticket.0, kind);
        }
        sent
    }
}

/// Why the control socket was not bound (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindRefusal {
    /// No usable home directory.
    NoHome,
    /// The data directory could not be prepared (a symlink, not a directory, or an I/O error).
    Dir(io::ErrorKind),
    /// The socket path is longer than [`MAX_SOCKET_PATH`] bytes.
    PathTooLong,
    /// The path is a symlink.
    Symlink,
    /// The path is a file of another type.
    NotASocket,
    /// A socket at the path accepts: another Agent serves it.
    LiveSocket,
    /// The path could not be inspected or probed.
    Inspect(io::ErrorKind),
    /// The stale socket could not be removed.
    Remove(io::ErrorKind),
    /// The bind, `chmod` or stat of the new socket failed.
    Bind(io::ErrorKind),
}

impl BindRefusal {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NoHome => "no_home",
            Self::Dir(_) => "dir",
            Self::PathTooLong => "path_too_long",
            Self::Symlink => "symlink",
            Self::NotASocket => "not_a_socket",
            Self::LiveSocket => "live_socket",
            Self::Inspect(_) => "inspect",
            Self::Remove(_) => "remove",
            Self::Bind(_) => "bind",
        }
    }
}

/// The socket this Agent bound: its path and the `(dev, ino)` it had.
#[derive(Debug)]
pub struct BoundSocket {
    path: PathBuf,
    dev: u64,
    ino: u64,
    removed: bool,
}

impl BoundSocket {
    /// The path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Removes the path when it is still the socket this Agent bound (a socket with the same
    /// `(dev, ino)`); a path replaced by another file is left alone. Runs at most once; `true`
    /// when it removed the file.
    pub fn remove_if_ours(&mut self) -> bool {
        if self.removed {
            return false;
        }
        self.removed = true;
        let ours = fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.file_type().is_socket() && m.dev() == self.dev && m.ino() == self.ino);
        if !ours {
            tracing::info!(event = "control_socket_left", reason = "replaced");
            return false;
        }
        match fs::remove_file(&self.path) {
            Ok(()) => {
                tracing::info!(event = "control_socket_removed");
                true
            }
            Err(e) => {
                tracing::warn!(event = "control_socket_remove_failed", kind = ?e.kind());
                false
            }
        }
    }
}

/// The stale-socket rule (module docs) for `path`.
fn prepare(path: &Path) -> Result<(), BindRefusal> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(BindRefusal::Inspect(e.kind())),
    };
    if meta.file_type().is_symlink() {
        return Err(BindRefusal::Symlink);
    }
    if !meta.file_type().is_socket() {
        return Err(BindRefusal::NotASocket);
    }
    match std::os::unix::net::UnixStream::connect(path) {
        Ok(_) => Err(BindRefusal::LiveSocket),
        Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
            fs::remove_file(path).map_err(|e| BindRefusal::Remove(e.kind()))?;
            tracing::info!(event = "stale_control_socket_removed");
            Ok(())
        }
        Err(e) => Err(BindRefusal::Inspect(e.kind())),
    }
}

/// Prepares `dir` and binds `dir/agent.sock` (module docs).
///
/// # Errors
/// The [`BindRefusal`]; nothing is bound then.
pub fn bind(dir: &Path) -> Result<(std::os::unix::net::UnixListener, BoundSocket), BindRefusal> {
    crate::profiles::ensure_private_dir(dir).map_err(|e| BindRefusal::Dir(e.kind()))?;
    let path = dir.join(CONTROL_SOCKET_NAME);
    if path.as_os_str().len() > MAX_SOCKET_PATH {
        return Err(BindRefusal::PathTooLong);
    }
    prepare(&path)?;
    let listener =
        std::os::unix::net::UnixListener::bind(&path).map_err(|e| BindRefusal::Bind(e.kind()))?;
    let done = fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .and_then(|()| fs::symlink_metadata(&path));
    let meta = match done {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_file(&path);
            return Err(BindRefusal::Bind(e.kind()));
        }
    };
    Ok((
        listener,
        BoundSocket {
            path,
            dev: meta.dev(),
            ino: meta.ino(),
            removed: false,
        },
    ))
}

/// A peer's audit token (`audit_token_t`, 8 words).
pub type Token = [u32; 8];

/// How the server reads who is on the other end of a connection.
pub trait PeerSource: Send + Sync {
    /// The peer's effective uid.
    ///
    /// # Errors
    /// When it can't be read.
    fn uid(&self, stream: &UnixStream) -> io::Result<u32>;

    /// The peer's audit token (team-id builds only).
    ///
    /// # Errors
    /// When it can't be read.
    fn token(&self, stream: &UnixStream) -> io::Result<Token>;
}

/// Checks a peer's code signature from its audit token. Blocking: it runs on the blocking pool.
pub trait ControlVerifier: Send + Sync {
    /// `Ok` when the token's code satisfies this build's `ocui` requirement.
    ///
    /// # Errors
    /// The failure kind otherwise.
    fn verify(&self, token: &Token) -> Result<(), SignatureFailure>;
}

/// The signature check after the uid check (closed list).
#[derive(Clone)]
pub enum ControlSignature {
    /// A dev build (empty team id): none.
    Disabled,
    /// A team-id build: every peer is verified.
    Enforced(Arc<dyn ControlVerifier>),
}

/// Whether `Activate` is still answered (task 037, review r1 F1): open from the start, closed
/// by the controller once a Quit is chosen and never opened again. The check and the forward
/// happen under one lock, and [`ActivateGate::close`] takes the same lock, so every `Activate`
/// is either forwarded before the close or refused after it.
#[derive(Debug, Default)]
pub struct ActivateGate {
    closed: Mutex<bool>,
}

/// What [`ActivateGate::forward`] did (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forwarded {
    /// The gate is open and the sink took the message: answer `Activated {}`.
    Sent,
    /// The gate is closed (a Quit was chosen): nothing was sent.
    Quitting,
    /// The gate is open but the sink is gone.
    SinkGone,
}

impl ActivateGate {
    /// An open gate.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Closes the gate for good.
    pub fn close(&self) {
        *self.closed.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    /// `true` once [`ActivateGate::close`] ran.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        *self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `send` (the sink's non-blocking send) only while the gate is open, under the gate's
    /// lock.
    pub fn forward(&self, send: impl FnOnce() -> bool) -> Forwarded {
        let closed = self.closed.lock().unwrap_or_else(PoisonError::into_inner);
        if *closed {
            Forwarded::Quitting
        } else if send() {
            Forwarded::Sent
        } else {
            Forwarded::SinkGone
        }
    }
}

/// What [`serve`] needs.
pub struct ServerConfig {
    /// The only uid allowed (the Agent's own).
    pub policy: PeerPolicy,
    /// The signature check.
    pub signature: ControlSignature,
    /// Where uids and tokens come from.
    pub peers: Arc<dyn PeerSource>,
    /// The deadline of each client frame and of each reply's write ([`FRAME_DEADLINE`] in the
    /// app; tests shorten it).
    pub deadline: Duration,
    /// Whether `Activate` is answered (the controller's gate in the app; tests make their own).
    pub activate: Arc<ActivateGate>,
}

/// The production [`PeerSource`]: `getpeereid` and `LOCAL_PEERTOKEN`.
pub struct OsPeers;

impl PeerSource for OsPeers {
    fn uid(&self, stream: &UnixStream) -> io::Result<u32> {
        stream.peer_cred().map(|c| c.uid())
    }

    fn token(&self, stream: &UnixStream) -> io::Result<Token> {
        crate::platform::peer_audit_token(stream)
    }
}

/// Where [`serve_on`] takes its connections from: the bound listener in the app, a scripted
/// fake in tests.
pub trait Acceptor: Send {
    /// The next accepted connection, or the accept error.
    fn next_stream(&mut self) -> impl Future<Output = io::Result<UnixStream>> + Send;
}

impl Acceptor for tokio::net::UnixListener {
    async fn next_stream(&mut self) -> io::Result<UnixStream> {
        self.accept().await.map(|(s, _)| s)
    }
}

/// Serves `listener` until the runtime stops (module docs).
pub async fn serve(
    listener: std::os::unix::net::UnixListener,
    config: ServerConfig,
    sink: Arc<dyn UiSink>,
    router: Arc<Router>,
) {
    let listener = match listener
        .set_nonblocking(true)
        .and_then(|()| tokio::net::UnixListener::from_std(listener))
    {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!(event = "control_socket_unavailable", kind = "listen", error = ?e.kind());
            return;
        }
    };
    serve_on(listener, config, sink, router).await;
}

/// Serves the connections `acceptor` yields until the runtime stops (module docs).
pub async fn serve_on<A: Acceptor>(
    mut acceptor: A,
    config: ServerConfig,
    sink: Arc<dyn UiSink>,
    router: Arc<Router>,
) {
    if matches!(config.signature, ControlSignature::Disabled) {
        tracing::info!(
            event = "control_signature_check_disabled",
            reason = "dev build"
        );
    }
    let config = Arc::new(config);
    let permits = Arc::new(Semaphore::new(MAX_CLIENTS));
    let mut backoff = AcceptBackoff::new();
    loop {
        let stream = match acceptor.next_stream().await {
            Ok(s) => s,
            Err(e) => {
                let pause = backoff.on_error(&e);
                match pause.log {
                    Some(AcceptErrorKey::Os(errno)) => {
                        tracing::warn!(event = "control_accept_failed", errno);
                    }
                    Some(AcceptErrorKey::Kind(kind)) => {
                        tracing::warn!(event = "control_accept_failed", kind = ?kind);
                    }
                    None => {}
                }
                tokio::time::sleep(pause.delay).await;
                continue;
            }
        };
        if let Some(errors) = backoff.on_success() {
            tracing::info!(event = "control_accept_recovered", errors);
        }
        let config = Arc::clone(&config);
        let sink = Arc::clone(&sink);
        let router = Arc::clone(&router);
        if let Ok(permit) = Arc::clone(&permits).try_acquire_owned() {
            super::spawn_traced(
                &tokio::runtime::Handle::current(),
                connection(stream, permit, config, sink, router),
            );
        } else {
            tracing::warn!(event = "control_refused", reason = "too_many_clients");
            super::spawn_traced(&tokio::runtime::Handle::current(), async move {
                let mut stream = stream;
                write_reply(
                    &mut stream,
                    &error(ControlError::TooManyClients),
                    config.deadline,
                )
                .await;
            });
        }
    }
}

const fn error(error: ControlError) -> ControlReply {
    ControlReply::Error { error }
}

/// Writes one reply within `deadline`; `false` when it could not.
async fn write_reply<W: AsyncWriteExt + Unpin>(
    out: &mut W,
    reply: &ControlReply,
    deadline: Duration,
) -> bool {
    let frame = match encode(reply) {
        Ok(f) => f,
        Err(_) => match encode(&error(ControlError::FrameTooLarge)) {
            Ok(f) => f,
            Err(_) => return false,
        },
    };
    matches!(
        tokio::time::timeout(deadline, out.write_all(&frame)).await,
        Ok(Ok(()))
    )
}

/// How reading one frame ended (closed list).
enum Read {
    /// A body.
    Body(Vec<u8>),
    /// The client closed (or the read failed): close with no reply.
    Eof,
    /// Refused by the frame rule.
    Refused(ControlError),
}

async fn read_frame(stream: &mut UnixStream) -> Read {
    let mut header = [0u8; HEADER_LEN];
    if stream.read_exact(&mut header).await.is_err() {
        return Read::Eof;
    }
    let len = match FrameLen::from_header(header) {
        Ok(l) => l,
        Err(IpcError::FrameTooLarge) => return Read::Refused(ControlError::FrameTooLarge),
        Err(_) => return Read::Refused(ControlError::Malformed),
    };
    let mut body = len.buffer();
    if stream.read_exact(&mut body).await.is_err() {
        return Read::Eof;
    }
    Read::Body(body)
}

/// Refuses the peer: `PeerRejected`, logged with the check's kind.
async fn reject(stream: &mut UnixStream, check: &'static str, deadline: Duration) {
    tracing::warn!(event = "control_peer_rejected", check);
    write_reply(stream, &error(ControlError::PeerRejected), deadline).await;
}

/// The team-id build's signature check of `token`, on the blocking pool within 2 s.
async fn verified(verifier: &Arc<dyn ControlVerifier>, token: Token) -> Result<(), &'static str> {
    let v = Arc::clone(verifier);
    let task = tokio::task::spawn_blocking(move || v.verify(&token));
    match tokio::time::timeout(SIGNATURE_CHECK_TIMEOUT, task).await {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(f))) => Err(f.kind()),
        Ok(Err(_)) => Err("verifier_failed"),
        Err(_) => Err("timeout"),
    }
}

/// One connection (module docs, steps 2–5).
async fn connection(
    mut stream: UnixStream,
    _permit: OwnedSemaphorePermit,
    config: Arc<ServerConfig>,
    sink: Arc<dyn UiSink>,
    router: Arc<Router>,
) {
    let deadline = config.deadline;
    match config.peers.uid(&stream) {
        Ok(uid) if config.policy.check(uid).is_ok() => {}
        Ok(_) => return reject(&mut stream, "uid", deadline).await,
        Err(_) => return reject(&mut stream, "uid_unavailable", deadline).await,
    }
    let checked = match &config.signature {
        ControlSignature::Disabled => None,
        ControlSignature::Enforced(verifier) => {
            let Ok(token) = config.peers.token(&stream) else {
                return reject(&mut stream, "token_unavailable", deadline).await;
            };
            if let Err(kind) = verified(verifier, token).await {
                return reject(&mut stream, kind, deadline).await;
            }
            Some(token)
        }
    };
    let mut session = ControlSession::new();
    let command = loop {
        if let Some(token) = checked
            && !config.peers.token(&stream).is_ok_and(|t| t == token)
        {
            return reject(&mut stream, "peer_changed", deadline).await;
        }
        let step = match tokio::time::timeout(deadline, read_frame(&mut stream)).await {
            Err(_) => session.refuse(ControlError::ReadTimeout),
            Ok(Read::Eof) => return,
            Ok(Read::Refused(e)) => session.refuse(e),
            Ok(Read::Body(body)) => session.on_frame(&body),
        };
        match step {
            SessionStep::Reply(reply) => {
                if !write_reply(&mut stream, &reply, deadline).await {
                    return;
                }
            }
            SessionStep::Refuse(e) => {
                tracing::info!(event = "control_refused", reason = ?e);
                write_reply(&mut stream, &error(e), deadline).await;
                return;
            }
            SessionStep::Command(c) => break c,
        }
    };
    if let ControlCommand::Activate(what) = command {
        return activate(stream, what, deadline, &sink, &config.activate).await;
    }
    run_command(stream, command, deadline, &sink, &router).await;
}

/// `Activate { what }` (module docs, step 5): forwarded to the main thread, answered here.
async fn activate(
    mut stream: UnixStream,
    what: ocui_core::control::ActivateTarget,
    deadline: Duration,
    sink: &Arc<dyn UiSink>,
    gate: &ActivateGate,
) {
    tracing::info!(
        event = "control_command",
        command = "activate",
        what = what.kind()
    );
    match gate.forward(|| sink.send(UiMsg::Activate(what))) {
        Forwarded::Sent => {
            write_reply(&mut stream, &ControlReply::Activated {}, deadline).await;
        }
        Forwarded::Quitting => {
            tracing::info!(event = "control_activate_dropped", reason = "quitting");
        }
        Forwarded::SinkGone => {
            tracing::info!(event = "control_activate_dropped", reason = "sink_gone");
        }
    }
}

/// Hands `command` to the controller and writes its replies (module docs, step 5).
async fn run_command(
    stream: UnixStream,
    command: ControlCommand,
    deadline: Duration,
    sink: &Arc<dyn UiSink>,
    router: &Arc<Router>,
) {
    let (ticket, mut replies) = router.register();
    tracing::info!(
        event = "control_command",
        ticket = ticket.0,
        command = command_kind(&command)
    );
    if !sink.send(UiMsg::Control(ticket, command)) {
        router.remove(ticket);
        return;
    }
    let (mut rd, mut wr) = stream.into_split();
    let mut finished = false;
    loop {
        let mut byte = [0u8; 1];
        tokio::select! {
            reply = replies.recv() => {
                let Some(reply) = reply else { break };
                let last = reply.is_final();
                if !write_reply(&mut wr, &reply, deadline).await {
                    break;
                }
                if last {
                    finished = true;
                    break;
                }
            }
            read = rd.read(&mut byte) => {
                if matches!(read, Ok(n) if n > 0) {
                    write_reply(&mut wr, &error(ControlError::UnexpectedMessage), deadline).await;
                }
                break;
            }
        }
    }
    router.remove(ticket);
    if !finished {
        tracing::info!(event = "control_client_gone", ticket = ticket.0);
        let _ = sink.send(UiMsg::ControlGone(ticket));
    }
}

const fn command_kind(command: &ControlCommand) -> &'static str {
    match command {
        ControlCommand::List => "list",
        ControlCommand::Connect(_) => "connect",
        ControlCommand::Disconnect => "disconnect",
        ControlCommand::Activate(_) => "activate",
    }
}
