//! The XPC Mach service's server side (task 030.01, ADR 0012), over the platform's libxpc
//! wrappers.
//!
//! Per peer connection: the listener sets the code-signing requirement of the
//! [`XpcPeerCheck`] (if any) before the connection is resumed; then every event goes through
//! [`on_event`] on the dispatch queue: [`gate`] checks the message's own sender euid and its
//! envelope; a delivered frame is `try_send`-ed into a bounded channel
//! ([`XPC_INBOUND_QUEUE`]) read by that connection's tokio task, [`serve_connection`]; a refused
//! event, or a full channel, cancels the connection and drops its sender, so nothing after it is
//! served. [`serve_connection`] runs the protocol's [`ServerSession`]. This is the Helper's only
//! listener in every build (task 030.02).
//!
//! An accepted `Hello` (sent after the gate's peer checks) bumps the self-check's
//! [`PeerSeen`](crate::self_check::PeerSeen) count, and the connection counts as open until its
//! task ends (task 029.01); the count can only reset the self-removal timer.

use std::ffi::CString;
use std::sync::{Mutex, PoisonError};

use ocui_core::ipc::{
    FrameTransport, GateAction, GateRefusal, Inbound, IpcError, LinkEvent, MachServiceName,
    PeerPolicy, Reply, ServerSession, Step, decode_request, encode_zeroizing, gate, split_frame,
};
use ocui_core::killswitch::KillSwitchStatus;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::{self, error::TrySendError};
use tokio::time::timeout;

use super::Settings;
use crate::platform::xpc::{ListenOn, Listener, NewPeer, XpcConnection};
use crate::tunnel::{CookieIssued, StreamEvent, Subscription, TunnelHandle};

/// How many delivered frames wait per connection for its task; one more cancels the connection.
pub const XPC_INBOUND_QUEUE: usize = 16;

/// How many new connections wait for the serve loop; one more is cancelled.
pub const NEW_PEERS: usize = 16;

/// The code-signing check libxpc runs on every message of a connection (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XpcPeerCheck {
    /// No requirement: the per-message uid check only (dev builds).
    UidOnly,
    /// This requirement text, set on each accepted connection before it is resumed.
    Requirement(CString),
}

impl XpcPeerCheck {
    /// The requirement text, when there is one.
    #[must_use]
    pub fn requirement(&self) -> Option<CString> {
        match self {
            Self::UidOnly => None,
            Self::Requirement(text) => Some(text.clone()),
        }
    }
}

/// What the Helper serves on XPC: the service name and the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XpcPlan {
    /// The Mach service name.
    pub name: MachServiceName,
    /// The code-signing check.
    pub check: XpcPeerCheck,
}

/// One accepted connection and the receiver its handler feeds.
pub type NewConnection = (XpcConnection, mpsc::Receiver<LinkEvent>);

/// The sender slot of one connection's handler: `None` once the connection was refused, closed
/// or overflowed.
pub type InboundSlot = Mutex<Option<mpsc::Sender<LinkEvent>>>;

/// Handles one event of a peer connection on the dispatch queue; never blocks (closed list by
/// [`gate`]'s action): `Deliver` → `try_send` the frame (no sender left → dropped; a full or
/// closed channel → `inbound_full` logged, sender dropped, `cancel`); `Refuse` → logged with ids
/// and kinds only, sender dropped, `cancel`; `Closed` → sender dropped.
pub fn on_event(cancel: &dyn Fn(), slot: &InboundSlot, policy: PeerPolicy, inbound: Inbound<'_>) {
    let mut sender = slot.lock().unwrap_or_else(PoisonError::into_inner);
    match gate(policy, inbound) {
        GateAction::Deliver(frame) => {
            let Some(tx) = sender.as_ref() else {
                return;
            };
            match tx.try_send(LinkEvent::Frame(frame)) {
                Ok(()) => {}
                Err(TrySendError::Full(_) | TrySendError::Closed(_)) => {
                    tracing::warn!(event = "inbound_full", peer_uid = policy.allowed_uid);
                    *sender = None;
                    cancel();
                }
            }
        }
        GateAction::Refuse(refusal) => {
            log_refusal(refusal);
            *sender = None;
            cancel();
        }
        GateAction::Closed(kind) => {
            tracing::debug!(event = "xpc_closed", kind = kind.kind());
            *sender = None;
        }
    }
}

/// Logs one refusal: ids and kinds only, never frame bytes or a pid.
fn log_refusal(refusal: GateRefusal) {
    match refusal {
        GateRefusal::PeerUid { euid } => {
            tracing::warn!(
                event = "peer_rejected",
                check = refusal.check(),
                peer_uid = euid
            );
        }
        GateRefusal::Envelope(kind) => {
            tracing::warn!(event = "envelope_refused", kind = kind.kind());
        }
        GateRefusal::PeerRequirement | GateRefusal::UnknownError => {
            tracing::warn!(event = "peer_rejected", check = refusal.check());
        }
    }
}

/// Starts the XPC listener of `plan`: each accepted connection gets [`on_event`] as its handler
/// and is handed to `peers` (full → that connection is cancelled, logged `new_peer_dropped`);
/// each listener error kind goes to `errors` (`try_send`).
#[must_use]
pub fn start_listener(
    on: &ListenOn<'_>,
    check: &XpcPeerCheck,
    policy: PeerPolicy,
    peers: mpsc::Sender<NewConnection>,
    errors: mpsc::Sender<ocui_core::ipc::XpcErrorKind>,
) -> Listener {
    Listener::start(
        on,
        check.requirement(),
        move |peer: NewPeer| {
            let (tx, rx) = mpsc::channel(XPC_INBOUND_QUEUE);
            let slot: InboundSlot = Mutex::new(Some(tx));
            let conn =
                peer.serve(move |c, inbound| on_event(&|| c.cancel(), &slot, policy, inbound));
            if peers.try_send((conn, rx)).is_err() {
                tracing::warn!(event = "new_peer_dropped");
            }
        },
        move |kind| {
            let _ = errors.try_send(kind);
        },
    )
}

/// Serves one XPC connection: frames from `inbound` through a [`ServerSession`] (split by
/// [`split_frame`], then decoded), replies sent on `link`. A frame error, an `Error` reply that
/// closes, or the session closing → `link.cancel()` after the reply. No frame within
/// `settings.read_timeout` while not subscribed → cancelled (`closed_without_frame`). The channel
/// ending (the handler refused or the peer left) ends the task. `Subscribe` turns it into
/// [`serve_xpc_subscriber`].
pub async fn serve_connection<T: FrameTransport>(
    link: T,
    mut inbound: mpsc::Receiver<LinkEvent>,
    settings: Settings,
    tunnel: TunnelHandle,
) {
    let peer_uid = settings.policy.allowed_uid;
    let mut session = ServerSession::new(settings.version);
    // Task 029.01: counted open from its accepted `Hello` until this task ends.
    let mut seen: Option<crate::self_check::OpenPeer> = None;
    loop {
        let frame = match timeout(settings.read_timeout, inbound.recv()).await {
            Err(_) => {
                tracing::info!(event = "closed_without_frame", peer_uid);
                link.cancel();
                return;
            }
            Ok(Some(LinkEvent::Frame(frame))) => frame,
            Ok(Some(_) | None) => {
                tracing::info!(event = "peer_left", peer_uid);
                return;
            }
        };
        let input = split_frame(&frame).and_then(decode_request);
        drop(frame);
        let (reply, close) = match session.handle(input) {
            Step::Reply { reply, close } => (reply, close),
            Step::Subscribe => {
                match tunnel.subscribe().await {
                    Some(Ok(subscription)) => {
                        serve_xpc_subscriber(&link, &mut inbound, session, subscription, peer_uid)
                            .await;
                    }
                    Some(Err(code)) => {
                        let reply = Reply::Error { code };
                        log_reply(peer_uid, &reply);
                        send(&link, &reply);
                    }
                    None => tracing::warn!(event = "tunnel_gone", peer_uid),
                }
                link.cancel();
                return;
            }
            Step::Tunnel(cmd) => {
                let Some(reply) = tunnel.call(cmd).await else {
                    tracing::warn!(event = "tunnel_gone", peer_uid);
                    link.cancel();
                    return;
                };
                (reply, false)
            }
        };
        log_reply(peer_uid, &reply);
        if !send(&link, &reply) || close {
            link.cancel();
            return;
        }
        if matches!(reply, Reply::Hello { .. }) && seen.is_none() {
            seen = Some(settings.peers.hello_accepted());
        }
    }
}

/// Serves a subscribed XPC connection: `StateChanged`
/// with the first state, `KillSwitchChanged` with the first kill-switch status when it is not
/// `Inactive`, then each event in order and each queued `CookieIssued`. A subscriber more than
/// `SUBSCRIBER_QUEUE` events behind gets `Error{Lagged}`. Any frame the peer sends goes through
/// `session` (state `Subscribed`: an `Error` reply), and the stream ends. The channel ending ends
/// it; the subscription's receiver drops on return, freeing the slot. Sends have no deadline
/// (libxpc queues them; task 030.01 Known limit 7).
async fn serve_xpc_subscriber<T: FrameTransport>(
    link: &T,
    inbound: &mut mpsc::Receiver<LinkEvent>,
    mut session: ServerSession,
    subscription: Subscription,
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
    if !write(link, peer_uid, &Reply::StateChanged { state: first }) {
        return;
    }
    if first_kill_switch != KillSwitchStatus::Inactive
        && !write(
            link,
            peer_uid,
            &Reply::KillSwitchChanged {
                kill_switch: first_kill_switch,
            },
        )
    {
        return;
    }
    loop {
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
                if !write(link, peer_uid, &reply) || close {
                    return;
                }
            },
            cookie = recv_cookie(&mut cookies) => match cookie {
                Some(CookieIssued { profile_id, cookie }) => {
                    if !write(link, peer_uid, &Reply::CookieIssued { profile_id, cookie }) {
                        return;
                    }
                }
                None => cookies = None,
            },
            event = inbound.recv() => {
                if let Some(LinkEvent::Frame(frame)) = event {
                    let input = split_frame(&frame).and_then(decode_request);
                    drop(frame);
                    if let Step::Reply { reply, .. } = session.handle(input) {
                        let _ = write(link, peer_uid, &reply);
                    }
                    return;
                }
                tracing::info!(event = "subscriber_left", peer_uid);
                return;
            }
        }
    }
}

/// Sends and logs one reply; `false` when it was not sent.
fn write<T: FrameTransport>(link: &T, peer_uid: u32, reply: &Reply) -> bool {
    if send(link, reply) {
        log_reply(peer_uid, reply);
        true
    } else {
        tracing::info!(event = "subscriber_write_failed", peer_uid);
        false
    }
}

/// Encodes one reply into a buffer zeroized on drop and sends it; `false` when it could not be.
fn send<T: FrameTransport>(link: &T, reply: &Reply) -> bool {
    let Ok(frame) = encode_zeroizing(reply) else {
        tracing::error!(event = "encode_failed");
        return false;
    };
    link.send(&frame).is_ok()
}

/// The next queued Session cookie; never ready once the queue is gone (`None`).
async fn recv_cookie(
    cookies: &mut Option<tokio::sync::mpsc::Receiver<CookieIssued>>,
) -> Option<CookieIssued> {
    match cookies {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Logs one sent reply (ids and kinds only).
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

#[cfg(test)]
#[path = "xpc_tests.rs"]
mod tests;
