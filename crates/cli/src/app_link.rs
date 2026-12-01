//! `ocui`'s Agent port (task 036): one control-socket connection per command — `Hello`, the
//! request, then the Agent's replies up to the final one.
//!
//! [`SocketAgent`] classifies how the socket is reached by this closed table (first match; the
//! plan's F2 table), each outcome an [`AgentFailure`]:
//!
//! | # | outcome | failure |
//! | --- | --- | --- |
//! | 1 | `$HOME` unset, empty or relative | `HomeUnusable` |
//! | 2 | the socket path is longer than 103 bytes | `PathTooLong` |
//! | 3 | `lstat` → `NotFound` | `NotRunning` |
//! | 4 | `lstat` → not a socket (symlink, file, directory, fifo) or another error | `SocketInvalid` |
//! | 5 | `connect` → `ConnectionRefused` (a stale socket) | `NotRunning` |
//! | 6 | `connect` → any other error | `Unreachable` |
//! | 7 | the peer's uid is not the expected one (or can't be read) | `PeerRejected` |
//! | 8 | an `Error` reply, end of file, a bad frame or the deadline before the `Hello` reply | `Unreachable` |
//! | 9 | `Hello { version: 1 }` answered | the command runs |
//!
//! After `Hello`, a reply [`decode_reply`] refuses → `BadReply`; end of file before the final
//! reply → `Closed`. Only `NotRunning` lets `ocui disconnect` fall back to the Helper.

use std::future::Future;
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ocui_core::control::{
    CONTROL_PROTOCOL_VERSION, CONTROL_SOCKET_NAME, ControlReply, ControlRequest, MAX_SOCKET_PATH,
    decode_reply,
};
use ocui_core::ipc::{FrameLen, HEADER_LEN, encode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// How long the Agent has to answer `Hello`.
pub const HELLO_DEADLINE: Duration = Duration::from_secs(5);

/// Why the Agent could not answer (closed list; the module table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFailure {
    /// `$HOME` is unset, empty or relative.
    HomeUnusable,
    /// The socket path is longer than 103 bytes.
    PathTooLong,
    /// No Agent serves the socket (no file, or a stale socket).
    NotRunning,
    /// The path is not a socket.
    SocketInvalid,
    /// The connect failed another way, or the Agent refused before its `Hello`.
    Unreachable,
    /// The socket belongs to another user.
    PeerRejected,
    /// A reply after `Hello` was malformed.
    BadReply,
    /// The Agent closed the connection before the final reply.
    Closed,
}

/// The Agent calls `ocui` makes.
pub trait AgentPort: Send + Sync {
    /// Sends `request` after `Hello`; the final reply.
    fn request(
        &self,
        request: ControlRequest,
    ) -> impl Future<Output = Result<ControlReply, AgentFailure>> + Send;
}

/// The Agent's control socket.
#[derive(Debug, Clone)]
pub struct SocketAgent {
    path: Result<PathBuf, AgentFailure>,
    uid: u32,
    hello_deadline: Duration,
}

/// `<home>/Library/Application Support/<bundle id>/agent.sock` for a raw `$HOME` (rows 1–2).
///
/// # Errors
/// `HomeUnusable` or `PathTooLong`.
pub fn socket_path(home: Option<&std::ffi::OsStr>) -> Result<PathBuf, AgentFailure> {
    let home = home
        .map(Path::new)
        .filter(|h| h.is_absolute())
        .ok_or(AgentFailure::HomeUnusable)?;
    checked(
        home.join("Library/Application Support")
            .join(ocui_core::BUNDLE_ID)
            .join(CONTROL_SOCKET_NAME),
    )
}

fn checked(path: PathBuf) -> Result<PathBuf, AgentFailure> {
    if path.as_os_str().len() > MAX_SOCKET_PATH {
        Err(AgentFailure::PathTooLong)
    } else {
        Ok(path)
    }
}

impl SocketAgent {
    /// The Agent at `path` (or its failure) whose socket must belong to `uid`.
    #[must_use]
    pub fn new(path: Result<PathBuf, AgentFailure>, uid: u32, hello_deadline: Duration) -> Self {
        Self {
            path: path.and_then(checked),
            uid,
            hello_deadline,
        }
    }

    async fn connect(&self) -> Result<UnixStream, AgentFailure> {
        let path = self.path.clone()?;
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(AgentFailure::NotRunning),
            Err(_) => return Err(AgentFailure::SocketInvalid),
            Ok(m) if !m.file_type().is_socket() => return Err(AgentFailure::SocketInvalid),
            Ok(_) => {}
        }
        let stream = match UnixStream::connect(&path).await {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                return Err(AgentFailure::NotRunning);
            }
            Err(_) => return Err(AgentFailure::Unreachable),
        };
        match stream.peer_cred() {
            Ok(c) if c.uid() == self.uid => Ok(stream),
            _ => Err(AgentFailure::PeerRejected),
        }
    }

    async fn run(&self, request: ControlRequest) -> Result<ControlReply, AgentFailure> {
        let mut stream = self.connect().await?;
        send(
            &mut stream,
            &ControlRequest::Hello {
                version: CONTROL_PROTOCOL_VERSION,
            },
        )
        .await
        .map_err(|()| AgentFailure::Unreachable)?;
        let hello = tokio::time::timeout(self.hello_deadline, read_reply(&mut stream)).await;
        match hello {
            Ok(Ok(ControlReply::Hello { version })) if version == CONTROL_PROTOCOL_VERSION => {}
            _ => return Err(AgentFailure::Unreachable),
        }
        send(&mut stream, &request)
            .await
            .map_err(|()| AgentFailure::Closed)?;
        loop {
            let reply = read_reply(&mut stream).await?;
            if reply.is_final() {
                return Ok(reply);
            }
        }
    }
}

impl AgentPort for SocketAgent {
    async fn request(&self, request: ControlRequest) -> Result<ControlReply, AgentFailure> {
        self.run(request).await
    }
}

async fn send(stream: &mut UnixStream, request: &ControlRequest) -> Result<(), ()> {
    let frame = encode(request).map_err(|_| ())?;
    stream.write_all(&frame).await.map_err(|_| ())
}

/// One reply: end of file → `Closed`; a bad length or body → `BadReply`.
async fn read_reply(stream: &mut UnixStream) -> Result<ControlReply, AgentFailure> {
    let mut header = [0u8; HEADER_LEN];
    stream
        .read_exact(&mut header)
        .await
        .map_err(|_| AgentFailure::Closed)?;
    let len = FrameLen::from_header(header).map_err(|_| AgentFailure::BadReply)?;
    let mut body = len.buffer();
    stream
        .read_exact(&mut body)
        .await
        .map_err(|_| AgentFailure::Closed)?;
    decode_reply(&body).map_err(|_| AgentFailure::BadReply)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    /// Rows 1–2: `$HOME` rules and the path length.
    #[test]
    fn socket_path_rules() {
        assert_eq!(socket_path(None), Err(AgentFailure::HomeUnusable));
        assert_eq!(
            socket_path(Some("".as_ref())),
            Err(AgentFailure::HomeUnusable)
        );
        assert_eq!(
            socket_path(Some("rel/home".as_ref())),
            Err(AgentFailure::HomeUnusable)
        );
        let p = socket_path(Some("/Users/x".as_ref())).unwrap();
        assert_eq!(
            p,
            PathBuf::from(format!(
                "/Users/x/Library/Application Support/{}/agent.sock",
                ocui_core::BUNDLE_ID
            ))
        );
        let fixed = p.as_os_str().len() - "/Users/x".len();
        let fits = format!("/{}", "u".repeat(MAX_SOCKET_PATH - fixed - 1));
        assert_eq!(
            socket_path(Some(fits.as_ref())).unwrap().as_os_str().len(),
            MAX_SOCKET_PATH
        );
        let over = format!("/{}", "u".repeat(MAX_SOCKET_PATH - fixed));
        assert_eq!(
            socket_path(Some(over.as_ref())),
            Err(AgentFailure::PathTooLong)
        );
    }
}
