//! Test-only: a scripted stand-in for the Helper on a Unix socket in a private temp directory
//! (`tempfile`: random name, mode 0700, removed on drop). It
//! accepts one connection, answers `Hello` with `Hello{2}`, then answers each later request with
//! the next scripted reply, and records each request's `type`. A `ProvideOtp` (task 018) is
//! refused with `Error{OutOfOrder}` and the connection closed: the make it gateway never asks for
//! a one-time code.

use std::sync::{Arc, Mutex};

use ocui_core::ipc::{
    FrameLen, PROTOCOL_VERSION, Reply, Request, SocketPath, decode_request, encode,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

/// A running fake; dropping it removes its socket directory.
pub struct FakeHelper {
    /// The socket to connect to.
    pub socket: SocketPath,
    /// The `type` of each request after `Hello`, in order.
    pub seen: Arc<Mutex<Vec<&'static str>>>,
    _dir: tempfile::TempDir,
}

fn kind(request: &Request) -> &'static str {
    match request {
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

/// Starts a fake that sends `replies` in order, one per request after `Hello`.
pub fn start(replies: Vec<Reply>) -> FakeHelper {
    let dir = tempfile::Builder::new()
        .prefix("ocui-it-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("h.sock");
    let socket = SocketPath::try_from(path.as_os_str()).unwrap();
    let listener = UnixListener::bind(&path).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut replies = replies.into_iter();
        loop {
            let mut header = [0u8; 4];
            if stream.read_exact(&mut header).await.is_err() {
                return;
            }
            let mut body = FrameLen::from_header(header).unwrap().buffer();
            stream.read_exact(&mut body).await.unwrap();
            let request = decode_request(&body).unwrap();
            let reply = if matches!(request, Request::Hello { .. }) {
                Reply::Hello {
                    protocol_version: PROTOCOL_VERSION,
                }
            } else if matches!(request, Request::ProvideOtp { .. }) {
                log.lock().unwrap().push(kind(&request));
                let refusal = Reply::Error {
                    code: ocui_core::ipc::IpcError::OutOfOrder,
                };
                let _ = stream.write_all(&encode(&refusal).unwrap()).await;
                return;
            } else {
                log.lock().unwrap().push(kind(&request));
                match replies.next() {
                    Some(r) => r,
                    None => return,
                }
            };
            stream.write_all(&encode(&reply).unwrap()).await.unwrap();
        }
    });
    FakeHelper {
        socket,
        seen,
        _dir: dir,
    }
}
