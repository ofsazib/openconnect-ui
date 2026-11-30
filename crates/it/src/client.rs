//! One connection to the Helper over its XPC Mach service (task 030.02; the Agent library's
//! `HelperEndpoint` and `Link`): open, `Hello` + its `Hello{2}` ack, then requests and their
//! replies, or a `Subscribe` stream of events. Every exchange runs under a deadline.

use std::io;
use std::time::Duration;

use agent::runtime::helper_client::ClientError;
use agent::runtime::link::{HelperEndpoint, Link};
use ocui_core::ipc::{IpcError, PROTOCOL_VERSION, Reply, Request, encode_zeroizing};
use tokio::time::{Instant, timeout, timeout_at};

/// The installed Helper's endpoint, reached as the Agent reaches it (task 030.02): its XPC Mach
/// service `<bundle id>.helper` with the privileged (system-domain) lookup of
/// `HelperEndpoint::from_cli` given no flag.
#[must_use]
pub fn helper_endpoint() -> HelperEndpoint {
    HelperEndpoint::from_cli(&<agent::cli::Cli as clap::Parser>::parse_from(["agent"]))
}

/// The deadline of connect + `Hello` + ack.
pub const HANDSHAKE: Duration = Duration::from_secs(5);
/// The deadline of one request and its reply.
pub const COMMAND: Duration = Duration::from_secs(30);
/// The deadline of a wait for a Tunnel state (connect, exit, reconnect).
pub const STATE_WAIT: Duration = Duration::from_secs(60);

/// Why an exchange failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItError {
    /// No Helper answered on the Mach service.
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

/// The `ItError` of a link's `ClientError` (one-to-one, closed list).
#[must_use]
pub fn it_error(e: ClientError) -> ItError {
    match e {
        ClientError::NotRunning => ItError::NotRunning,
        ClientError::Io(kind) => ItError::Io(kind),
        ClientError::TimedOut => ItError::TimedOut,
        ClientError::Closed => ItError::Closed,
        ClientError::Refused(code) => ItError::Protocol(code),
        ClientError::BadReply => ItError::BadReply,
    }
}

/// One session with the Helper, after the `Hello` exchange.
#[derive(Debug)]
pub struct Conn {
    link: Link,
}

impl Conn {
    /// Opens a connection on `endpoint` and exchanges `Hello`, within [`HANDSHAKE`].
    ///
    /// # Errors
    /// [`ItError`]: `NotRunning` (no Helper answered), `Protocol` (a refused `Hello`, e.g. an
    /// older Helper's `UnsupportedVersion`), `BadReply`, `TimedOut`, `Io`, `Closed`.
    pub async fn open(endpoint: &HelperEndpoint) -> Result<Self, ItError> {
        let link = endpoint.open().map_err(it_error)?;
        Self::over(link).await
    }

    /// The `Hello` exchange on an open `link`, within [`HANDSHAKE`].
    ///
    /// # Errors
    /// As [`Conn::open`].
    pub async fn over(link: Link) -> Result<Self, ItError> {
        timeout(HANDSHAKE, async {
            let mut conn = Self { link };
            conn.send(&Request::Hello {
                protocol_version: PROTOCOL_VERSION,
            })?;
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
            self.send(request)?;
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

    fn send(&self, request: &Request) -> Result<(), ItError> {
        // Zeroized on drop: a `Connect` frame holds the password or the Session cookie.
        let frame = encode_zeroizing(request).map_err(|_| ItError::BadReply)?;
        self.link.send(&frame).map_err(it_error)
    }

    async fn read(&mut self) -> Result<Reply, ItError> {
        self.link.recv().await.map_err(it_error)
    }
}

/// A `Subscribe` stream: `StateChanged` (the current state first) and `CookieIssued` events.
#[derive(Debug)]
pub struct Events {
    conn: Conn,
}

impl Events {
    /// Opens a connection on `endpoint` and sends `Subscribe`.
    ///
    /// # Errors
    /// As [`Conn::open`].
    pub async fn subscribe(endpoint: &HelperEndpoint) -> Result<Self, ItError> {
        let conn = Conn::open(endpoint).await?;
        conn.send(&Request::Subscribe {})?;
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

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed unwrap is a failed test"
    )]

    use super::*;

    /// T2c (task 030.02): the `make it` client reaches the production Mach service.
    #[test]
    fn endpoint_is_the_production_service() {
        assert_eq!(
            format!("{:?}", helper_endpoint()),
            format!("HelperEndpoint({})", ocui_core::ipc::MACH_SERVICE_NAME)
        );
    }

    /// T2a (task 030.02): each `ClientError` maps to its `ItError` (closed list).
    #[test]
    fn client_errors_map_one_to_one() {
        let rows = [
            (ClientError::NotRunning, ItError::NotRunning),
            (
                ClientError::Io(io::ErrorKind::BrokenPipe),
                ItError::Io(io::ErrorKind::BrokenPipe),
            ),
            (ClientError::TimedOut, ItError::TimedOut),
            (ClientError::Closed, ItError::Closed),
            (
                ClientError::Refused(IpcError::PeerRejected),
                ItError::Protocol(IpcError::PeerRejected),
            ),
            (ClientError::BadReply, ItError::BadReply),
        ];
        for (from, want) in rows {
            assert_eq!(it_error(from), want);
        }
    }
}
