//! One connection: the peer check, then frames through `ServerSession` until it closes.

use ocui_core::ipc::{
    FrameLen, IpcError, Reply, ServerSession, SignatureFailure, Step, TunnelState, decode_request,
    encode_zeroizing,
};
use ocui_core::redact::Zeroizing;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::timeout;

use super::Settings;
use super::signature::{PeerBinding, check_signature};
use crate::platform::codesign::peer_audit_token;
use ocui_core::killswitch::KillSwitchStatus;

use crate::tunnel::{CookieIssued, StreamEvent, Subscription, TunnelHandle};

/// Serves one connection. A peer of another UID, or one the signature check refuses
/// (`settings.signature`, run after the uid check), gets `Error{PeerRejected}` before anything is
/// read; a peer whose credentials can't be read is closed without a reply. In a team-id build each
/// frame, once read, is handled only when the peer's audit token, read again then, equals the
/// verified one ([`PeerBinding::recheck`]); otherwise the peer gets `Error{PeerRejected}` and the
/// connection closes. A frame not read in
/// full within `settings.read_timeout`, or EOF, closes the connection without a reply. Each frame
/// body is held in a buffer zeroized when dropped (after decoding). `Connect`, `Disconnect`,
/// `Status`, `ProbeFingerprint` (task 013) and `ProvideOtp` (task 018) go to the Tunnel actor; its reply is sent and the connection stays open. `Subscribe`
/// turns the connection into an event stream ([`serve_subscriber`]), or gets
/// `Error { TooManySubscribers }` and closes.
pub async fn handle(mut stream: UnixStream, settings: Settings, tunnel: TunnelHandle) {
    let peer_uid = match stream.peer_cred() {
        Ok(cred) => cred.uid(),
        Err(e) => {
            tracing::warn!(event = "peer_cred_failed", kind = ?e.kind());
            return;
        }
    };
    if let Err(code) = settings.policy.check(peer_uid) {
        tracing::warn!(event = "peer_rejected", check = "uid", peer_uid);
        send(&mut stream, &Reply::Error { code }).await;
        return;
    }
    let binding = match check_signature(&settings.signature, || peer_audit_token(&stream)).await {
        Ok(binding) => binding,
        Err(failure) => {
            reject_signature(&mut stream, failure, &settings, peer_uid).await;
            return;
        }
    };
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
        let Some(input) = read_body(&mut stream, header, &settings, peer_uid).await else {
            return;
        };
        if let Err(failure) = binding.recheck(|| peer_audit_token(&stream)) {
            drop(input);
            reject_signature(&mut stream, failure, &settings, peer_uid).await;
            return;
        }
        let (reply, close) = match session.handle(input) {
            Step::Reply { reply, close } => (reply, close),
            Step::Subscribe => {
                match tunnel.subscribe().await {
                    Some(Ok(subscription)) => {
                        let peer = Peer {
                            uid: peer_uid,
                            binding,
                        };
                        serve_subscriber(stream, session, subscription, &settings, peer).await;
                    }
                    Some(Err(code)) => {
                        log_reply(peer_uid, &Reply::Error { code });
                        send(&mut stream, &Reply::Error { code }).await;
                    }
                    None => tracing::warn!(event = "tunnel_gone", peer_uid),
                }
                return;
            }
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

/// Logs a signature refusal (kind, and status when it has one; never a pid or a path) and sends
/// `Error{PeerRejected}` within the read timeout.
async fn reject_signature(
    stream: &mut UnixStream,
    failure: SignatureFailure,
    settings: &Settings,
    peer_uid: u32,
) {
    if let Some(status) = failure.status() {
        tracing::warn!(
            event = "peer_rejected",
            check = "signature",
            kind = failure.kind(),
            status,
            peer_uid
        );
    } else {
        tracing::warn!(
            event = "peer_rejected",
            check = "signature",
            kind = failure.kind(),
            peer_uid
        );
    }
    let reply = Reply::Error {
        code: IpcError::PeerRejected,
    };
    let _ = timeout(settings.read_timeout, send(stream, &reply)).await;
}

/// A subscribed peer: its uid and what the signature check bound the connection to.
#[derive(Clone, Copy)]
struct Peer {
    uid: u32,
    binding: PeerBinding,
}

/// Re-checks a subscribed peer before a write: `true` when it may be written to; otherwise the
/// refusal is logged and sent and the caller closes the connection.
async fn subscriber_still_bound(stream: &mut UnixStream, peer: Peer, settings: &Settings) -> bool {
    match peer.binding.recheck(|| peer_audit_token(&*stream)) {
        Ok(()) => true,
        Err(failure) => {
            reject_signature(stream, failure, settings, peer.uid).await;
            false
        }
    }
}

/// Reads the body the 4-byte `header` announces (within `settings.read_timeout`) and decodes it;
/// `None` when the connection closed or timed out mid-frame.
async fn read_body(
    stream: &mut UnixStream,
    header: [u8; 4],
    settings: &Settings,
    peer_uid: u32,
) -> Option<Result<ocui_core::ipc::Request, IpcError>> {
    match FrameLen::from_header(header) {
        Ok(len) => {
            let mut body = Zeroizing::new(len.buffer());
            if !matches!(
                timeout(settings.read_timeout, stream.read_exact(&mut body)).await,
                Ok(Ok(_))
            ) {
                tracing::info!(event = "closed_mid_frame", peer_uid);
                return None;
            }
            Some(decode_request(&body))
        }
        Err(code) => Some(Err(code)),
    }
}

/// Serves a subscribed connection: `StateChanged` with the subscription's first state and,
/// when it is not `Inactive`, `KillSwitchChanged` with its first kill-switch status (task 032),
/// then one
/// per published state, one `OtpRequested` per code request (task 018) and one
/// `KillSwitchChanged` per kill-switch change (task 032), in order, and one
/// `CookieIssued` per Session cookie the actor queued for
/// it (task 008). Each write has `settings.read_timeout` as its deadline; a write
/// past it closes the connection without a reply. A subscriber more than `SUBSCRIBER_QUEUE` events
/// behind gets `Error { Lagged }` and is closed. Any byte the peer sends starts a frame read
/// (header rest and body within the read timeout) that goes through `session` (state
/// `Subscribed`): the reply is its `Error`, then the connection closes. EOF, or the Tunnel actor
/// stopping, closes it without a reply. The receiver drops on return, freeing the slot. In a
/// team-id build the peer is re-checked ([`PeerBinding::recheck`]) before each write and before a
/// frame it sent is handled; a refused re-check sends `Error{PeerRejected}` and closes.
async fn serve_subscriber(
    mut stream: UnixStream,
    mut session: ServerSession,
    subscription: Subscription,
    settings: &Settings,
    peer: Peer,
) {
    let peer_uid = peer.uid;
    let Subscription {
        first,
        first_kill_switch,
        mut events,
        cookies,
    } = subscription;
    let mut cookies = Some(cookies);
    tracing::info!(event = "subscribed", peer_uid, state = first.kind());
    if !subscriber_still_bound(&mut stream, peer, settings).await
        || !send_event(&mut stream, first, settings, peer_uid).await
    {
        return;
    }
    // Task 032: the first kill-switch status follows only when the switch is on (an Agent
    // starts, and restarts after a lost link, at `Inactive`).
    if first_kill_switch != KillSwitchStatus::Inactive
        && !send_reply(
            &mut stream,
            &Reply::KillSwitchChanged {
                kill_switch: first_kill_switch,
            },
            settings,
            peer_uid,
        )
        .await
    {
        return;
    }
    loop {
        let mut byte = [0u8; 1];
        tokio::select! {
            event = events.recv() => match event {
                Ok(StreamEvent::State(state)) => {
                    if !subscriber_still_bound(&mut stream, peer, settings).await
                        || !send_event(&mut stream, state, settings, peer_uid).await
                    {
                        return;
                    }
                }
                Ok(StreamEvent::KillSwitch(kill_switch)) => {
                    let reply = Reply::KillSwitchChanged { kill_switch };
                    if !send_reply(&mut stream, &reply, settings, peer_uid).await {
                        return;
                    }
                }
                Ok(StreamEvent::OtpRequested { profile_id, label }) => {
                    if !subscriber_still_bound(&mut stream, peer, settings).await {
                        return;
                    }
                    let reply = Reply::OtpRequested { profile_id, label };
                    if !matches!(
                        timeout(settings.read_timeout, send(&mut stream, &reply)).await,
                        Ok(true)
                    ) {
                        tracing::info!(event = "subscriber_write_failed", peer_uid);
                        return;
                    }
                    log_reply(peer_uid, &reply);
                }
                Err(RecvError::Lagged(_)) => {
                    if !subscriber_still_bound(&mut stream, peer, settings).await {
                        return;
                    }
                    let reply = Reply::Error { code: IpcError::Lagged };
                    log_reply(peer_uid, &reply);
                    let _ = timeout(settings.read_timeout, send(&mut stream, &reply)).await;
                    return;
                }
                Err(RecvError::Closed) => {
                    tracing::info!(event = "subscriber_closed_by_helper", peer_uid);
                    return;
                }
            },
            cookie = recv_cookie(&mut cookies) => match cookie {
                Some(issued) => {
                    if !subscriber_still_bound(&mut stream, peer, settings).await
                        || !send_cookie(&mut stream, issued, settings, peer_uid).await
                    {
                        return;
                    }
                }
                None => cookies = None,
            },
            read = stream.read(&mut byte) => {
                if let Ok(1) = read {
                    let mut header = [byte[0], 0, 0, 0];
                    if !matches!(
                        timeout(settings.read_timeout, stream.read_exact(&mut header[1..])).await,
                        Ok(Ok(_))
                    ) {
                        tracing::info!(event = "closed_mid_frame", peer_uid);
                        return;
                    }
                    let Some(input) = read_body(&mut stream, header, settings, peer_uid).await
                    else {
                        return;
                    };
                    if !subscriber_still_bound(&mut stream, peer, settings).await {
                        return;
                    }
                    if let Step::Reply { reply, .. } = session.handle(input) {
                        log_reply(peer_uid, &reply);
                        let _ = timeout(settings.read_timeout, send(&mut stream, &reply)).await;
                    }
                    return;
                }
                tracing::info!(event = "subscriber_left", peer_uid);
                return;
            }
        }
    }
}

async fn recv_cookie(
    cookies: &mut Option<tokio::sync::mpsc::Receiver<CookieIssued>>,
) -> Option<CookieIssued> {
    match cookies {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Writes one `CookieIssued` within the read timeout; `false` when it was not written. The cookie
/// is dropped (zeroized) on return, and the frame buffer with it.
async fn send_cookie(
    stream: &mut UnixStream,
    issued: CookieIssued,
    settings: &Settings,
    peer_uid: u32,
) -> bool {
    let CookieIssued { profile_id, cookie } = issued;
    let reply = Reply::CookieIssued { profile_id, cookie };
    if matches!(
        timeout(settings.read_timeout, send(stream, &reply)).await,
        Ok(true)
    ) {
        tracing::debug!(event = "cookie_sent", peer_uid, profile_id = %profile_id);
        true
    } else {
        tracing::info!(event = "subscriber_write_failed", peer_uid);
        false
    }
}

/// Writes one `StateChanged` within the read timeout; `false` when it was not written.
async fn send_event(
    stream: &mut UnixStream,
    state: TunnelState,
    settings: &Settings,
    peer_uid: u32,
) -> bool {
    let kind = state.kind();
    let reply = Reply::StateChanged { state };
    if matches!(
        timeout(settings.read_timeout, send(stream, &reply)).await,
        Ok(true)
    ) {
        tracing::debug!(event = "state_sent", peer_uid, state = kind);
        true
    } else {
        tracing::info!(event = "subscriber_write_failed", peer_uid);
        false
    }
}

/// Writes one stream event within the read timeout and logs it; `false` when it was not written.
async fn send_reply(
    stream: &mut UnixStream,
    reply: &Reply,
    settings: &Settings,
    peer_uid: u32,
) -> bool {
    if matches!(
        timeout(settings.read_timeout, send(stream, reply)).await,
        Ok(true)
    ) {
        log_reply(peer_uid, reply);
        true
    } else {
        tracing::info!(event = "subscriber_write_failed", peer_uid);
        false
    }
}

/// Writes one reply frame from a buffer zeroized on drop; `false` when it could not be written.
async fn send(stream: &mut UnixStream, reply: &Reply) -> bool {
    let Ok(frame) = encode_zeroizing(reply) else {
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
        Reply::Status { state, kill_switch } => {
            tracing::info!(event = "status", peer_uid, state = state.kind(), kill_switch = ?kill_switch);
        }
        Reply::KillSwitchCleared {} => tracing::info!(event = "kill_switch_cleared", peer_uid),
        Reply::KillSwitchChanged { kill_switch } => {
            tracing::debug!(event = "kill_switch_sent", peer_uid, kill_switch = ?kill_switch);
        }
        Reply::StateChanged { state } => {
            tracing::debug!(event = "state_sent", peer_uid, state = state.kind());
        }
        Reply::Refused { error } => {
            tracing::warn!(event = "tunnel_refused", peer_uid, error = ?error);
        }
        Reply::Error { code } => tracing::warn!(event = "refused", peer_uid, code = ?code),
        Reply::OtpRequested { profile_id, .. } => {
            tracing::debug!(event = "otp_request_sent", peer_uid, profile_id = %profile_id);
        }
        Reply::Suspended { how } => tracing::info!(event = "suspended", peer_uid, how = ?how),
        Reply::Kicked {} => tracing::info!(event = "kicked", peer_uid),
        Reply::CookieIssued { profile_id, .. } => {
            tracing::debug!(event = "cookie_sent", peer_uid, profile_id = %profile_id);
        }
        Reply::Fingerprint { .. } => tracing::info!(event = "fingerprint_sent", peer_uid),
        Reply::ProbeFailed { reason } => {
            tracing::warn!(event = "probe_failed", peer_uid, reason = reason.kind());
        }
    }
}
