//! One connection: the peer check, then frames through `ServerSession` until it closes.

use ocui_core::ipc::{
    FrameLen, IpcError, Reply, ServerSession, SignatureFailure, Step, decode_request,
    encode_zeroizing,
};
use ocui_core::redact::Zeroizing;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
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
/// frame read before `Subscribe` succeeds is handled only when the peer's audit token, read again
/// then, equals the verified one ([`PeerBinding::recheck`]); otherwise the peer gets
/// `Error{PeerRejected}` and the connection closes. A frame not read in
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
                        let halves = subscriber::split(stream, peer, settings.read_timeout);
                        serve_subscriber(halves, session, subscription, &settings, peer_uid).await;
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

/// Logs a signature refusal (kind, and status when it has one; never a pid or a path).
fn log_rejection(failure: SignatureFailure, peer_uid: u32) {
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
}

/// Logs a signature refusal and sends `Error{PeerRejected}` within the read timeout.
async fn reject_signature(
    stream: &mut UnixStream,
    failure: SignatureFailure,
    settings: &Settings,
    peer_uid: u32,
) {
    log_rejection(failure, peer_uid);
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

mod subscriber {
    //! A subscribed connection's two halves. [`split`] consumes the `UnixStream` and is the only
    //! way to build them. [`Reader`] holds the read half in a private field and implements only
    //! `AsyncRead` (plus the auto traits): no `AsRef`, `AsFd`, `AsRawFd`, `Deref` or write trait,
    //! so code outside this module that holds a `Reader` has no handle to the socket that can
    //! write. [`Writer`] holds the write half in a private field; its one write,
    //! [`Writer::write`], re-checks the peer first. `serve_subscriber` gets only these two, so
    //! every write it makes goes through [`Writer::write`]. The `const _` assertions below fail
    //! the build if either type gains one of the named traits (`assert_no_socket_handle!`); they
    //! check only those names. An inherent accessor, an impl on `&Reader` / `&Writer` (such as
    //! `From<&Reader> for BorrowedFd`) or any other way back to the socket written inside this
    //! module is not caught by them, only in review (task 030 Known limit 11).

    use std::io;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::Duration;

    use ocui_core::ipc::{IpcError, Reply};
    use tokio::io::{AsyncRead, ReadBuf};
    use tokio::net::UnixStream;
    use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
    use tokio::time::timeout;

    use super::{Peer, log_rejection, log_reply, send};
    use crate::platform::codesign::peer_audit_token;

    /// Splits a subscribed connection's `stream` into its [`Reader`] and its [`Writer`].
    pub(super) fn split(
        stream: UnixStream,
        peer: Peer,
        read_timeout: Duration,
    ) -> (Reader, Writer) {
        let (read, write) = stream.into_split();
        (
            Reader { half: read },
            Writer {
                half: write,
                peer,
                read_timeout,
            },
        )
    }

    /// The read side of a subscribed connection: reads only.
    pub(super) struct Reader {
        half: OwnedReadHalf,
    }

    impl AsyncRead for Reader {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Pin::new(&mut self.half).poll_read(cx, buf)
        }
    }

    /// The only writer of a subscribed connection.
    pub(super) struct Writer {
        half: OwnedWriteHalf,
        peer: Peer,
        read_timeout: Duration,
    }

    impl Writer {
        /// Re-checks the peer ([`super::PeerBinding::recheck`]), then writes `reply` within the
        /// read timeout and logs it. `false` when `reply` was not written: the re-check refused
        /// (logged; `Error{PeerRejected}` is written instead), or the write failed or ran past
        /// the timeout.
        pub(super) async fn write(&mut self, reply: &Reply) -> bool {
            let uid = self.peer.uid;
            if let Err(failure) = self
                .peer
                .binding
                .recheck(|| peer_audit_token(self.half.as_ref()))
            {
                log_rejection(failure, uid);
                let rejected = Reply::Error {
                    code: IpcError::PeerRejected,
                };
                let _ = timeout(self.read_timeout, send(&mut self.half, &rejected)).await;
                return false;
            }
            if matches!(
                timeout(self.read_timeout, send(&mut self.half, reply)).await,
                Ok(true)
            ) {
                log_reply(uid, reply);
                true
            } else {
                tracing::info!(event = "subscriber_write_failed", peer_uid = uid);
                false
            }
        }
    }

    /// Fails the build when `$ty` implements `$tr` (two impls of `NotImpl<_>` make the call
    /// ambiguous; with one, `_` is `()`).
    macro_rules! assert_not_impl {
        ($ty:ty: $($tr:path),+ $(,)?) => {
            const _: fn() = || {
                trait NotImpl<A> {
                    fn check() {}
                }
                impl<T: ?Sized> NotImpl<()> for T {}
                $({
                    struct Has;
                    impl<T: ?Sized + $tr> NotImpl<Has> for T {}
                })+
                <$ty as NotImpl<_>>::check();
            };
        };
    }

    /// The traits neither half may implement: each one would hand a handle to the socket to code
    /// outside this module. Only these names are checked (task 030 Known limit 11).
    macro_rules! assert_no_socket_handle {
        ($ty:ty) => {
            assert_not_impl!($ty:
                AsRef<UnixStream>,
                AsRef<OwnedReadHalf>,
                AsRef<OwnedWriteHalf>,
                AsRef<std::os::unix::net::UnixStream>,
                AsRef<std::os::fd::OwnedFd>,
                AsMut<UnixStream>,
                AsMut<OwnedReadHalf>,
                AsMut<OwnedWriteHalf>,
                AsMut<std::os::unix::net::UnixStream>,
                AsMut<std::os::fd::OwnedFd>,
                std::borrow::Borrow<UnixStream>,
                std::borrow::Borrow<OwnedReadHalf>,
                std::borrow::Borrow<OwnedWriteHalf>,
                std::borrow::Borrow<std::os::unix::net::UnixStream>,
                std::borrow::Borrow<std::os::fd::OwnedFd>,
                std::borrow::BorrowMut<UnixStream>,
                std::borrow::BorrowMut<OwnedReadHalf>,
                std::borrow::BorrowMut<OwnedWriteHalf>,
                std::borrow::BorrowMut<std::os::unix::net::UnixStream>,
                std::borrow::BorrowMut<std::os::fd::OwnedFd>,
                Into<UnixStream>,
                Into<OwnedReadHalf>,
                Into<OwnedWriteHalf>,
                Into<std::os::unix::net::UnixStream>,
                Into<std::os::fd::OwnedFd>,
                std::os::fd::AsFd,
                std::os::fd::AsRawFd,
                std::os::fd::IntoRawFd,
                std::ops::Deref,
                tokio::io::AsyncWrite,
                std::io::Write,
            );
        };
    }

    assert_no_socket_handle!(Reader);
    assert_no_socket_handle!(Writer);
}

/// Reads the body the 4-byte `header` announces (within `settings.read_timeout`) and decodes it;
/// `None` when the connection closed or timed out mid-frame.
async fn read_body(
    stream: &mut (impl AsyncRead + Unpin),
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
/// then one per published state, one `OtpRequested` per code request (task 018) and one
/// `KillSwitchChanged` per kill-switch change (task 032), in order, and one `CookieIssued` per
/// Session cookie the actor queued for it (task 008). It holds only the connection's
/// [`subscriber::Reader`] and [`subscriber::Writer`], so every write goes through
/// [`subscriber::Writer::write`]: in a team-id build it re-checks the peer
/// ([`PeerBinding::recheck`]) first, and a refused re-check writes `Error{PeerRejected}` instead
/// and closes. Each write has `settings.read_timeout` as its deadline; a write past it closes the
/// connection without a reply. A subscriber more than `SUBSCRIBER_QUEUE` events behind gets
/// `Error { Lagged }` and is closed. Any byte the peer sends starts a frame read (header rest and
/// body within the read timeout) that goes through `session` (state `Subscribed`) with no re-check
/// before it: in that state the session answers every frame with an `Error` and serves nothing;
/// that reply goes through [`subscriber::Writer::write`] (re-checked), then the connection closes.
/// EOF, or the Tunnel actor stopping, closes it without a reply. The receiver drops on return,
/// freeing the slot.
async fn serve_subscriber(
    (mut reader, mut writer): (subscriber::Reader, subscriber::Writer),
    mut session: ServerSession,
    subscription: Subscription,
    settings: &Settings,
    peer_uid: u32,
) {
    let Subscription {
        first,
        first_kill_switch,
        mut events,
        cookies,
    } = subscription;
    let mut cookies = Some(cookies);
    tracing::info!(event = "subscribed", peer_uid, state = first.kind());
    if !writer.write(&Reply::StateChanged { state: first }).await {
        return;
    }
    // Task 032: the first kill-switch status follows only when the switch is on (an Agent
    // starts, and restarts after a lost link, at `Inactive`).
    if first_kill_switch != KillSwitchStatus::Inactive
        && !writer
            .write(&Reply::KillSwitchChanged {
                kill_switch: first_kill_switch,
            })
            .await
    {
        return;
    }
    loop {
        let mut byte = [0u8; 1];
        tokio::select! {
            event = events.recv() => {
                let (reply, close) = match event {
                    Ok(StreamEvent::State(state)) => (Reply::StateChanged { state }, false),
                    Ok(StreamEvent::KillSwitch(kill_switch)) => {
                        (Reply::KillSwitchChanged { kill_switch }, false)
                    }
                    Ok(StreamEvent::OtpRequested { profile_id, label }) => {
                        (Reply::OtpRequested { profile_id, label }, false)
                    }
                    Err(RecvError::Lagged(_)) => (Reply::Error { code: IpcError::Lagged }, true),
                    Err(RecvError::Closed) => {
                        tracing::info!(event = "subscriber_closed_by_helper", peer_uid);
                        return;
                    }
                };
                if !writer.write(&reply).await || close {
                    return;
                }
            },
            cookie = recv_cookie(&mut cookies) => match cookie {
                // The reply, and the cookie in it, is dropped (zeroized) after the write.
                Some(CookieIssued { profile_id, cookie }) => {
                    if !writer.write(&Reply::CookieIssued { profile_id, cookie }).await {
                        return;
                    }
                }
                None => cookies = None,
            },
            read = reader.read(&mut byte) => {
                if let Ok(1) = read {
                    let mut header = [byte[0], 0, 0, 0];
                    if !matches!(
                        timeout(settings.read_timeout, reader.read_exact(&mut header[1..])).await,
                        Ok(Ok(_))
                    ) {
                        tracing::info!(event = "closed_mid_frame", peer_uid);
                        return;
                    }
                    let Some(input) = read_body(&mut reader, header, settings, peer_uid).await
                    else {
                        return;
                    };
                    if let Step::Reply { reply, .. } = session.handle(input) {
                        let _ = writer.write(&reply).await;
                    }
                    return;
                }
                tracing::info!(event = "subscriber_left", peer_uid);
                return;
            }
        }
    }
}

pub(super) async fn recv_cookie(
    cookies: &mut Option<tokio::sync::mpsc::Receiver<CookieIssued>>,
) -> Option<CookieIssued> {
    match cookies {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Writes one reply frame from a buffer zeroized on drop; `false` when it could not be written.
async fn send(stream: &mut (impl AsyncWrite + Unpin), reply: &Reply) -> bool {
    let Ok(frame) = encode_zeroizing(reply) else {
        tracing::error!(event = "encode_failed");
        return false;
    };
    stream.write_all(&frame).await.is_ok()
}

/// Logs one sent reply (ids and kinds only).
pub(super) fn log_reply(peer_uid: u32, reply: &Reply) {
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
