//! The Agent's link to the Helper (task 030.01, ADR 0012): [`HelperEndpoint`], the only value
//! [`helper_client`](super::helper_client) connects through, and [`Link`], one open connection.
//!
//! [`HelperEndpoint`]'s one private field is a `Transport`, a private closed enum whose only
//! variant outside the `test-connector` feature is `Xpc`, holding the libxpc
//! `crate::platform::XpcConnector`: however and wherever a shipped build makes a
//! [`HelperEndpoint`], it holds that connector (G7, by construction; `tests/build_config.rs`
//! parses both types). The same test pins this file's shipped code (closed lists: its `use`s,
//! its item names, its `impl` blocks and every method in them, compared as parsed syntax; the
//! `Connector` trait's body, `LINK_QUEUE`'s value and `Link`'s fields are not compared), so
//! [`HelperEndpoint::open`] and [`HelperEndpoint::name`] dispatch only to that connector; a
//! change here changes the pinned copy in the test too. [`HelperEndpoint::from_cli`] builds it
//! on the Helper's Mach service (`XPC_CONNECTION_MACH_SERVICE_PRIVILEGED`, the system-domain
//! `LaunchDaemon`) or, in debug builds, on `--test-mach-service` (a per-user lookup);
//! [`HelperEndpoint::production`] and [`HelperEndpoint::test_service`] are the same two
//! endpoints for the `ocui` CLI (task 036; it calls the second only for its debug-only
//! `--test-mach-service`). The
//! `test-connector` feature (not default, named by no other feature, enabled only by the Agent's
//! own `[dev-dependencies]` self-entry; `tests/build_config.rs` checks all three) adds the `Test`
//! variant, [`HelperEndpoint::new`] and a socket connector for the tests' fake Helpers.

use std::sync::Arc;

use ocui_core::ipc::{
    FrameTransport, IpcError, LinkEvent, MachServiceName, Reply, decode_reply, split_frame,
};
use tokio::sync::mpsc;

use super::helper_client::ClientError;

/// How many events wait per Agent connection: a subscription's queue plus a few replies; one
/// more cancels the connection.
pub const LINK_QUEUE: usize = ocui_core::ipc::SUBSCRIBER_QUEUE + 4;

/// Opens connections to the Helper.
pub trait Connector: Send + Sync {
    /// Opens one connection.
    ///
    /// # Errors
    /// The [`ClientError`] of a connection that could not be opened.
    fn open(&self) -> Result<Link, ClientError>;

    /// What the connector reaches (the Mach service name), for messages.
    fn name(&self) -> String;
}

/// Where the Agent reaches the Helper. Clones share the connector.
#[derive(Clone)]
pub struct HelperEndpoint(Transport);

/// What a [`HelperEndpoint`] holds (closed list): outside the `test-connector` feature only the
/// libxpc connector.
#[derive(Clone)]
enum Transport {
    /// The Helper's XPC Mach service.
    Xpc(std::sync::Arc<crate::platform::XpcConnector>),
    /// Test only (`test-connector` feature): any connector (the tests' fake Helpers).
    #[cfg(feature = "test-connector")]
    Test(Arc<dyn Connector>),
}

impl Transport {
    fn connector(&self) -> &dyn Connector {
        match self {
            Self::Xpc(c) => c.as_ref(),
            #[cfg(feature = "test-connector")]
            Self::Test(c) => c.as_ref(),
        }
    }
}

impl std::fmt::Debug for HelperEndpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HelperEndpoint(")?;
        f.write_str(&self.0.connector().name())?;
        f.write_str(")")
    }
}

impl HelperEndpoint {
    /// The endpoint of the parsed flags: XPC on the Helper's Mach service with a privileged
    /// (system-domain) lookup, or in debug builds on `--test-mach-service` with a per-user lookup.
    #[must_use]
    pub fn from_cli(cli: &crate::cli::Cli) -> Self {
        let (service, privileged) = match cli.test_mach_service() {
            Some(name) => (name.clone(), false),
            None => (MachServiceName::production(), true),
        };
        Self(Transport::Xpc(Arc::new(
            crate::platform::XpcConnector::new(service, privileged),
        )))
    }

    /// The production endpoint, as [`HelperEndpoint::from_cli`] builds it without
    /// `--test-mach-service`: XPC on the Helper's Mach service with a privileged lookup (the `ocui`
    /// CLI's Helper link, task 036).
    #[must_use]
    pub fn production() -> Self {
        let service = MachServiceName::production();
        Self(Transport::Xpc(Arc::new(
            crate::platform::XpcConnector::new(service, true),
        )))
    }

    /// XPC on `service` with a per-user lookup, as [`HelperEndpoint::from_cli`] builds it with
    /// `--test-mach-service`. Its one caller is `ocui`'s `--test-mach-service`, a flag debug builds
    /// only have (task 036); it holds the libxpc connector like every shipped endpoint (G7).
    #[must_use]
    pub fn test_service(service: MachServiceName) -> Self {
        Self(Transport::Xpc(Arc::new(
            crate::platform::XpcConnector::new(service, false),
        )))
    }

    /// Opens one connection.
    ///
    /// # Errors
    /// The connector's [`ClientError`].
    pub fn open(&self) -> Result<Link, ClientError> {
        self.0.connector().open()
    }

    /// What the endpoint reaches, for messages.
    #[must_use]
    pub fn name(&self) -> String {
        self.0.connector().name()
    }
}

#[cfg(feature = "test-connector")]
impl HelperEndpoint {
    /// Test only (`test-connector` feature): an endpoint over any connector.
    #[must_use]
    pub fn new(connector: Arc<dyn Connector>) -> Self {
        Self(Transport::Test(connector))
    }

    /// Test only (`test-connector` feature): an endpoint over a Unix socket at `path` (the
    /// tests' fake Helpers).
    #[must_use]
    pub fn socket(path: ocui_core::ipc::SocketPath) -> Self {
        Self(Transport::Test(Arc::new(test_socket::SocketConnector {
            path,
        })))
    }
}

/// One open connection: the send side and the events of its handler. `Drop` cancels it.
pub struct Link {
    out: Box<dyn FrameTransport>,
    inbound: mpsc::Receiver<LinkEvent>,
    replied: bool,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Link(..)")
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.out.cancel();
    }
}

impl Link {
    /// A link over `out`, fed by `inbound`.
    #[must_use]
    pub fn new(out: Box<dyn FrameTransport>, inbound: mpsc::Receiver<LinkEvent>) -> Self {
        Link {
            out,
            inbound,
            replied: false,
        }
    }

    /// Sends one encoded frame.
    ///
    /// # Errors
    /// [`ClientError::Closed`] when the connection is cancelled.
    pub fn send(&self, frame: &[u8]) -> Result<(), ClientError> {
        self.out.send(frame).map_err(|_| ClientError::Closed)
    }

    /// The next reply (closed list): a frame → split and decoded (either failing →
    /// `BadReply`); `Invalid` before any reply → `NotRunning` (no Helper answered), after one →
    /// `Closed`; `Interrupted` or the handler's channel ending → `Closed`; `PeerRejected` →
    /// `Refused(PeerRejected)`.
    ///
    /// # Errors
    /// The [`ClientError`] above.
    pub async fn recv(&mut self) -> Result<Reply, ClientError> {
        match self.inbound.recv().await {
            Some(LinkEvent::Frame(frame)) => {
                self.replied = true;
                let body = split_frame(&frame).map_err(|_| ClientError::BadReply)?;
                decode_reply(body).map_err(|_| ClientError::BadReply)
            }
            Some(LinkEvent::Invalid) if !self.replied => Err(ClientError::NotRunning),
            Some(LinkEvent::Invalid | LinkEvent::Interrupted) | None => Err(ClientError::Closed),
            Some(LinkEvent::PeerRejected) => Err(ClientError::Refused(IpcError::PeerRejected)),
        }
    }
}

#[cfg(feature = "test-connector")]
pub mod test_socket {
    //! Test only (`test-connector` feature): a [`Connector`] over a Unix socket, for the tests'
    //! fake Helpers. A reader thread turns the socket's frames into [`LinkEvent::Frame`]s; EOF or
    //! an error ends the channel; a length prefix `FrameLen` refuses is handed on alone (it then
    //! fails to split: `BadReply`).

    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    use ocui_core::ipc::{FrameLen, FrameTransport, LinkClosed, LinkEvent, SocketPath};
    use ocui_core::redact::Zeroizing;
    use tokio::sync::mpsc;

    use super::{ClientError, Connector, LINK_QUEUE, Link};

    /// Connects to the socket at `path`.
    pub struct SocketConnector {
        pub(super) path: SocketPath,
    }

    struct SocketOut(UnixStream);

    impl FrameTransport for SocketOut {
        fn send(&self, frame: &[u8]) -> Result<(), LinkClosed> {
            (&self.0).write_all(frame).map_err(|_| LinkClosed)
        }

        fn cancel(&self) {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
        }
    }

    impl Connector for SocketConnector {
        fn open(&self) -> Result<Link, ClientError> {
            let stream = UnixStream::connect(self.path.as_path()).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
                    ClientError::NotRunning
                }
                kind => ClientError::Io(kind),
            })?;
            let reader = stream.try_clone().map_err(|e| ClientError::Io(e.kind()))?;
            let (tx, rx) = mpsc::channel(LINK_QUEUE);
            std::thread::spawn(move || read_loop(reader, &tx));
            Ok(Link::new(Box::new(SocketOut(stream)), rx))
        }

        fn name(&self) -> String {
            self.path.to_string()
        }
    }

    fn read_loop(mut reader: UnixStream, tx: &mpsc::Sender<LinkEvent>) {
        loop {
            let mut header = [0u8; 4];
            if reader.read_exact(&mut header).is_err() {
                return;
            }
            let Ok(len) = FrameLen::from_header(header) else {
                let _ = tx.blocking_send(LinkEvent::Frame(Zeroizing::new(header.to_vec())));
                return;
            };
            let mut frame = Zeroizing::new(Vec::with_capacity(4 + len.get()));
            frame.extend_from_slice(&header);
            frame.resize(4 + len.get(), 0);
            if reader.read_exact(&mut frame[4..]).is_err() {
                return;
            }
            if tx.blocking_send(LinkEvent::Frame(frame)).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Out;

    impl FrameTransport for Out {
        fn send(&self, _: &[u8]) -> Result<(), ocui_core::ipc::LinkClosed> {
            Ok(())
        }
        fn cancel(&self) {}
    }

    struct Named;

    impl Connector for Named {
        fn open(&self) -> Result<Link, ClientError> {
            Err(ClientError::NotRunning)
        }
        fn name(&self) -> String {
            "dev.example.helper".to_owned()
        }
    }

    /// An endpoint's `Debug` is `HelperEndpoint(<what it reaches>)`.
    #[test]
    fn endpoint_debug_names_its_connector() {
        let endpoint = HelperEndpoint::new(Arc::new(Named));
        assert_eq!(
            format!("{endpoint:?}"),
            "HelperEndpoint(dev.example.helper)"
        );
        assert_eq!(endpoint.name(), "dev.example.helper");
    }

    /// T24 (agent part): a link's `Debug` prints no frame.
    #[test]
    fn link_debug_hides_frame() {
        let (tx, rx) = mpsc::channel(1);
        tx.try_send(LinkEvent::Frame(ocui_core::redact::Zeroizing::new(
            b"PLANTED-SECRET-7f3a".to_vec(),
        )))
        .unwrap_or_else(|_| unreachable!());
        let link = Link::new(Box::new(Out), rx);
        assert_eq!(format!("{link:?}"), "Link(..)");
    }

    /// T39 (D14): each link event to its client result.
    #[tokio::test]
    async fn link_event_mapping_table() {
        let frame =
            |bytes: &[u8]| LinkEvent::Frame(ocui_core::redact::Zeroizing::new(bytes.to_vec()));
        let pong = ocui_core::ipc::encode(&Reply::Pong {
            helper_version: "0.1.0".parse().unwrap_or_else(|_| unreachable!()),
        })
        .unwrap_or_default();
        let rows: Vec<(Vec<LinkEvent>, Result<Reply, ClientError>)> = vec![
            (vec![LinkEvent::Invalid], Err(ClientError::NotRunning)),
            (vec![LinkEvent::Interrupted], Err(ClientError::Closed)),
            (
                vec![LinkEvent::PeerRejected],
                Err(ClientError::Refused(IpcError::PeerRejected)),
            ),
            (vec![], Err(ClientError::Closed)),
            (
                vec![frame(b"\0\0\0\x09not json!")],
                Err(ClientError::BadReply),
            ),
            (vec![frame(b"\0\0\0\x05ab")], Err(ClientError::BadReply)),
        ];
        for (events, want) in rows {
            let (tx, rx) = mpsc::channel(4);
            for e in events {
                tx.try_send(e).unwrap_or_else(|_| unreachable!());
            }
            drop(tx);
            let mut link = Link::new(Box::new(Out), rx);
            assert_eq!(link.recv().await, want);
        }
        // `Invalid` after a reply is `Closed`, not `NotRunning`.
        let (tx, rx) = mpsc::channel(4);
        tx.try_send(frame(&pong)).unwrap_or_else(|_| unreachable!());
        tx.try_send(LinkEvent::Invalid)
            .unwrap_or_else(|_| unreachable!());
        let mut link = Link::new(Box::new(Out), rx);
        assert!(matches!(link.recv().await, Ok(Reply::Pong { .. })));
        assert_eq!(link.recv().await, Err(ClientError::Closed));
    }
}
