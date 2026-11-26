//! The Agent's Helper client: `Hello`, then `Ping`, over the Helper socket.

use std::io;
use std::time::Duration;

use ocui_core::ipc::{
    ClientSession, ClientStep, FrameLen, IpcError, Reply, SessionFailure, SocketPath, Version,
    decode_reply, encode_zeroizing,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

/// Why a ping failed (closed list).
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

async fn exchange(socket: &SocketPath) -> Result<Version, ClientError> {
    let mut stream = UnixStream::connect(socket.as_path())
        .await
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => ClientError::NotRunning,
            kind => ClientError::Io(kind),
        })?;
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

/// Writes one request from a frame buffer zeroized on drop (a `Connect` carries a password or
/// Session cookie). When the write fails (the Helper may have refused and closed before reading
/// it, e.g. `PeerRejected`), the refusal it sent first is read and returned instead.
async fn send(
    stream: &mut UnixStream,
    request: &ocui_core::ipc::Request,
) -> Result<(), ClientError> {
    let frame = encode_zeroizing(request).map_err(|_| ClientError::BadReply)?;
    let Err(write_error) = stream.write_all(&frame).await else {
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
