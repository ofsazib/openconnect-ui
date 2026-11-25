//! One connection: the peer check, then frames through `ServerSession` until it closes.

use ocui_core::ipc::{FrameLen, Reply, ServerSession, Step, decode_request, encode};
use ocui_core::redact::Zeroizing;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

use super::Settings;
use crate::tunnel::TunnelHandle;

/// Serves one connection. A peer of another UID gets `Error{PeerRejected}` before anything is
/// read; a peer whose credentials can't be read is closed without a reply. A frame not read in
/// full within `settings.read_timeout`, or EOF, closes the connection without a reply. Each frame
/// body is held in a buffer zeroized when dropped (after decoding). `Connect`, `Disconnect` and
/// `Status` go to the Tunnel actor; its reply is sent and the connection stays open.
pub async fn handle(mut stream: UnixStream, settings: Settings, tunnel: TunnelHandle) {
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
                let mut body = Zeroizing::new(len.buffer());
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
        let (reply, close) = match session.handle(input) {
            Step::Reply { reply, close } => (reply, close),
            Step::Tunnel(cmd) => {
                let Some(reply) = tunnel.call(cmd).await else {
                    tracing::warn!(event = "tunnel_gone", peer_uid);
                    return;
                };
                (reply, false)
            }
        };
        log_reply(peer_uid, &reply);
        if !send(&mut stream, &reply).await || close {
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
        Reply::Connecting { profile_id } => {
            tracing::info!(event = "connecting", peer_uid, profile_id = %profile_id);
        }
        Reply::Disconnected { how } => tracing::info!(event = "disconnected", peer_uid, how = ?how),
        Reply::Status { state } => tracing::info!(event = "status", peer_uid, state = ?state),
        Reply::Refused { error } => {
            tracing::warn!(event = "tunnel_refused", peer_uid, error = ?error);
        }
        Reply::Error { code } => tracing::warn!(event = "refused", peer_uid, code = ?code),
    }
}
