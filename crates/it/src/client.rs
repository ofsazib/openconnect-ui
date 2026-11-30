//! One connection to the Helper: connect, `Hello` + its `Hello{2}` ack, then requests and their
//! replies, or a `Subscribe` stream of events. Every exchange runs under a deadline.

use std::io;
use std::time::Duration;

use ocui_core::ipc::{
    FrameLen, IpcError, PROTOCOL_VERSION, Reply, Request, SocketPath, decode_reply,
    encode_zeroizing,
};
use ocui_core::redact::Zeroizing;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::{Instant, timeout, timeout_at};

/// The deadline of connect + `Hello` + ack.
pub const HANDSHAKE: Duration = Duration::from_secs(5);
/// The deadline of one request and its reply.
pub const COMMAND: Duration = Duration::from_secs(30);
/// The deadline of a wait for a Tunnel state (connect, exit, reconnect).
pub const STATE_WAIT: Duration = Duration::from_secs(60);

/// Why an exchange failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItError {
    /// Nothing listens on the socket.
    NotRunning,
    /// Another I/O error.
    Io(io::ErrorKind),
    /// The deadline passed.
    TimedOut,
    /// The Helper closed the connection.
    Closed,
    /// A reply that does not decode, or a wrong `Hello` ack.
    BadReply,
    /// The Helper refused with `Error{code}` (it then closes the connection).
    Protocol(IpcError),
}

/// One session with the Helper, after the `Hello` exchange.
#[derive(Debug)]
pub struct Conn {
    stream: UnixStream,
}

impl Conn {
    /// Connects to `socket` and exchanges `Hello`, within [`HANDSHAKE`].
    ///
    /// # Errors
    /// [`ItError`]: `NotRunning` (no socket or nobody listening), `Protocol` (a refused
    /// `Hello`, e.g. an older Helper's `UnsupportedVersion`), `BadReply`, `TimedOut`, `Io`, `Closed`.
    pub async fn open(socket: &SocketPath) -> Result<Self, ItError> {
        timeout(HANDSHAKE, async {
            let stream =
                UnixStream::connect(socket.as_path())
                    .await
                    .map_err(|e| match e.kind() {
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                            ItError::NotRunning
                        }
                        kind => ItError::Io(kind),
                    })?;
            let mut conn = Self { stream };
            conn.send(&Request::Hello {
                protocol_version: PROTOCOL_VERSION,
            })
            .await?;
            match conn.read().await? {
                Reply::Hello { protocol_version } if protocol_version == PROTOCOL_VERSION => {
                    Ok(conn)
                }
                Reply::Error { code } => Err(ItError::Protocol(code)),
                _ => Err(ItError::BadReply),
            }
        })
        .await
        .map_err(|_| ItError::TimedOut)?
    }

    /// Sends `request` and reads one reply, within `deadline`. An `Error{code}` reply is
    /// `Err(Protocol(code))`; every other reply is returned as it is.
    ///
    /// # Errors
    /// As [`Conn::open`].
    pub async fn request_within(
        &mut self,
        request: &Request,
        deadline: Duration,
    ) -> Result<Reply, ItError> {
        timeout(deadline, async {
            self.send(request).await?;
            match self.read().await? {
                Reply::Error { code } => Err(ItError::Protocol(code)),
                reply => Ok(reply),
            }
        })
        .await
        .map_err(|_| ItError::TimedOut)?
    }

    /// [`Conn::request_within`] with [`COMMAND`].
    ///
    /// # Errors
    /// As [`Conn::open`].
    pub async fn request(&mut self, request: &Request) -> Result<Reply, ItError> {
        self.request_within(request, COMMAND).await
    }

    async fn send(&mut self, request: &Request) -> Result<(), ItError> {
        // Zeroized on drop: a `Connect` frame holds the password or the Session cookie.
        let frame = encode_zeroizing(request).map_err(|_| ItError::BadReply)?;
        self.stream
            .write_all(&frame)
            .await
            .map_err(|e| ItError::Io(e.kind()))
    }

    async fn read(&mut self) -> Result<Reply, ItError> {
        let mut header = [0u8; 4];
        self.read_exact(&mut header).await?;
        let len = FrameLen::from_header(header).map_err(|_| ItError::BadReply)?;
        // Zeroized on drop: a `CookieIssued` body holds a Session cookie.
        let mut body = Zeroizing::new(len.buffer());
        self.read_exact(&mut body).await?;
        decode_reply(&body).map_err(|_| ItError::BadReply)
    }

    async fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), ItError> {
        match self.stream.read_exact(buf).await {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Err(ItError::Closed),
            Err(e) => Err(ItError::Io(e.kind())),
        }
    }
}

/// A `Subscribe` stream: `StateChanged` (the current state first) and `CookieIssued` events.
#[derive(Debug)]
pub struct Events {
    conn: Conn,
}

impl Events {
    /// Opens a connection and sends `Subscribe`.
    ///
    /// # Errors
    /// As [`Conn::open`].
    pub async fn subscribe(socket: &SocketPath) -> Result<Self, ItError> {
        let mut conn = Conn::open(socket).await?;
        timeout(COMMAND, conn.send(&Request::Subscribe {}))
            .await
            .map_err(|_| ItError::TimedOut)??;
        Ok(Self { conn })
    }

    /// The next event, or `Err(TimedOut)` once `until` has passed.
    ///
    /// # Errors
    /// As [`Conn::open`]; an `Error{code}` event (e.g. `Lagged`) is `Err(Protocol(code))`.
    pub async fn next_until(&mut self, until: Instant) -> Result<Reply, ItError> {
        match timeout_at(until, self.conn.read()).await {
            Err(_) => Err(ItError::TimedOut),
            Ok(Ok(Reply::Error { code })) => Err(ItError::Protocol(code)),
            Ok(result) => result,
        }
    }

    /// Reads events until `pred` accepts one and returns it, within `deadline` (one deadline
    /// for the whole wait). Events `pred` rejects are passed to `seen` first.
    ///
    /// # Errors
    /// As [`Events::next_until`].
    pub async fn wait_for(
        &mut self,
        deadline: Duration,
        mut seen: impl FnMut(&Reply),
        mut pred: impl FnMut(&Reply) -> bool,
    ) -> Result<Reply, ItError> {
        let until = Instant::now() + deadline;
        loop {
            let reply = self.next_until(until).await?;
            if pred(&reply) {
                return Ok(reply);
            }
            seen(&reply);
        }
    }
}
