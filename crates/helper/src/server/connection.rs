//! One connection: the peer check, then frames through `ServerSession` until it closes.

use ocui_core::ipc::{FrameLen, Reply, ServerSession, decode_request, encode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

use super::Settings;

/// Serves one connection. A peer of another UID gets `Error{PeerRejected}` before anything is
/// read; a peer whose credentials can't be read is closed without a reply. A frame not read in
/// full within `settings.read_timeout`, or EOF, closes the connection without a reply.
pub async fn handle(mut stream: UnixStream, settings: Settings) {
    let peer_uid = match stream.peer_cred() {
        Ok(cred) => cred.uid(),
        Err(e) => {
            tracing::warn!(event = "peer_cred_failed", kind = ?e.kind());
            return;
        }
    };
    if let Err(code) = settings.policy.check(peer_uid) {
        tracing::warn!(event = "peer_rejected", peer_uid);
        send(&mut stream, &Reply::Error { code }).await;
        return;
    }
    let mut session = ServerSession::new(settings.version);
    loop {
        let mut header = [0u8; 4];
        if !matches!(
            timeout(settings.read_timeout, stream.read_exact(&mut header)).await,
            Ok(Ok(_))
        ) {
            tracing::info!(event = "closed_without_frame", peer_uid);
            return;
        }
        let input = match FrameLen::from_header(header) {
            Ok(len) => {
                let mut body = len.buffer();
                if !matches!(
                    timeout(settings.read_timeout, stream.read_exact(&mut body)).await,
                    Ok(Ok(_))
                ) {
                    tracing::info!(event = "closed_mid_frame", peer_uid);
                    return;
                }
                decode_request(&body)
            }
            Err(code) => Err(code),
        };
        let step = session.handle(input);
        log_reply(peer_uid, &step.reply);
        if !send(&mut stream, &step.reply).await || step.close {
            return;
        }
    }
}

/// Writes one reply frame; `false` when it could not be written.
async fn send(stream: &mut UnixStream, reply: &Reply) -> bool {
    let Ok(frame) = encode(reply) else {
        tracing::error!(event = "encode_failed");
        return false;
    };
    stream.write_all(&frame).await.is_ok()
}

fn log_reply(peer_uid: u32, reply: &Reply) {
    match reply {
        Reply::Hello { .. } => tracing::info!(event = "hello_accepted", peer_uid),
        Reply::Pong { .. } => tracing::info!(event = "pong", peer_uid),
        Reply::Error { code } => tracing::warn!(event = "refused", peer_uid, code = ?code),
    }
}
