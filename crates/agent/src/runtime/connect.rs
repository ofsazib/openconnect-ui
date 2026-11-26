//! The user's Connect and Disconnect, run on the tokio runtime (task 009).
//!
//! [`connect_task`]: reads the password with `CredentialStore::get` in `spawn_blocking`; builds
//! and encodes the whole `Connect { profile, secret: Password }` frame **before** the socket is
//! opened; queues the keeper's `UserConnect`; writes the frame. Outcomes (closed table):
//!
//! | step result | outcome |
//! | --- | --- |
//! | `get` → `NotFound` | `Notice(NoSavedPassword)`, no frame |
//! | `get` → `Locked` / `AccessDenied` | `Notice(KeychainLocked / KeychainDenied)`, no frame |
//! | `get` → any other error, or the blocking task failed | `Notice(KeychainError)`, no frame |
//! | encode error | `Failed`, no frame |
//! | reply `Connecting` | `Sent` |
//! | reply `Refused{AlreadyConnected}` | `AlreadyConnected` |
//! | reply `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` | `Notice(OpenconnectUnavailable / SpawnFailed)` |
//! | any other reply, any `ClientError` | `Failed` |
//!
//! The password lives in the `Password`, the `Request` and the zeroizing frame buffer, each
//! dropped when the task returns; log lines carry the Profile id and the outcome kind only.

use std::sync::Arc;

use ocui_core::credentials::{CredentialError, CredentialStore};
use ocui_core::ipc::{
    ProfileWire, Reply, Request, Secret, SocketPath, TunnelError, WirePassword, encode_zeroizing,
};
use ocui_core::profile::{Profile, ProfileId};
use ocui_core::ui_model::{ConnectOutcome, Notice};

use super::cookies::{KeeperMsg, KeeperSender};
use super::helper_client::{self, ClientError};
use super::{UiMsg, UiSink, spawn_blocking_traced};

/// The notice of a password read error (closed table in the module docs).
const fn notice_of(id: ProfileId, e: CredentialError) -> Notice {
    match e {
        CredentialError::NotFound => Notice::NoSavedPassword(id),
        CredentialError::Locked => Notice::KeychainLocked,
        CredentialError::AccessDenied => Notice::KeychainDenied,
        CredentialError::InvalidInput(_)
        | CredentialError::InvalidCookie(_)
        | CredentialError::Other(_) => Notice::KeychainError,
    }
}

/// The outcome of a `Connect` reply (closed table in the module docs).
const fn outcome_of(reply: &Result<Reply, ClientError>) -> ConnectOutcome {
    match reply {
        Ok(Reply::Connecting { .. }) => ConnectOutcome::Sent,
        Ok(Reply::Refused {
            error: TunnelError::AlreadyConnected,
        }) => ConnectOutcome::AlreadyConnected,
        Ok(Reply::Refused {
            error: TunnelError::OpenconnectUnavailable { .. },
        }) => ConnectOutcome::Notice(Notice::OpenconnectUnavailable),
        Ok(Reply::Refused {
            error: TunnelError::SpawnFailed,
        }) => ConnectOutcome::Notice(Notice::SpawnFailed),
        _ => ConnectOutcome::Failed,
    }
}

const fn outcome_kind(o: ConnectOutcome) -> &'static str {
    match o {
        ConnectOutcome::Sent => "sent",
        ConnectOutcome::AlreadyConnected => "already_connected",
        ConnectOutcome::Notice(Notice::NoSavedPassword(_)) => "no_saved_password",
        ConnectOutcome::Notice(Notice::KeychainLocked) => "keychain_locked",
        ConnectOutcome::Notice(Notice::KeychainDenied) => "keychain_denied",
        ConnectOutcome::Notice(Notice::KeychainError) => "keychain_error",
        ConnectOutcome::Notice(Notice::OpenconnectUnavailable) => "openconnect_unavailable",
        ConnectOutcome::Notice(Notice::SpawnFailed) => "spawn_failed",
        ConnectOutcome::Failed => "failed",
    }
}

/// Runs a user Connect of `profile` and sends its [`UiMsg::ConnectOutcome`].
pub async fn connect_task(
    socket: SocketPath,
    profile: Profile,
    store: Arc<dyn CredentialStore>,
    keeper: KeeperSender,
    sink: Arc<dyn UiSink>,
) {
    let id = profile.id();
    let outcome = connect(&socket, profile, store, &keeper).await;
    tracing::info!(event = "connect_outcome", profile_id = %id, outcome = outcome_kind(outcome));
    let _ = sink.send(UiMsg::ConnectOutcome(id, outcome));
}

async fn connect(
    socket: &SocketPath,
    profile: Profile,
    store: Arc<dyn CredentialStore>,
    keeper: &KeeperSender,
) -> ConnectOutcome {
    let id = profile.id();
    let username = profile.fields().username().clone();
    let password = match spawn_blocking_traced(move || store.get(id, &username)).await {
        Ok(Ok(p)) => p,
        Ok(Err(e)) => return ConnectOutcome::Notice(notice_of(id, e)),
        Err(_) => return ConnectOutcome::Notice(Notice::KeychainError),
    };
    let request = Request::Connect {
        profile: ProfileWire::new(profile),
        secret: Secret::Password(WirePassword::from(password)),
    };
    let Ok(frame) = encode_zeroizing(&request) else {
        return ConnectOutcome::Failed;
    };
    drop(request);
    let _ = keeper.send(KeeperMsg::UserConnect { profile_id: id });
    tracing::info!(event = "connect_sent", profile_id = %id);
    let reply = helper_client::command_frame(socket, &frame).await;
    if let Err(e) = &reply {
        tracing::warn!(event = "connect_failed", profile_id = %id, error = e.kind());
    }
    outcome_of(&reply)
}

/// Sends `Disconnect {}` and then [`UiMsg::DisconnectDone`], whatever the reply (the stream
/// reports the state).
pub async fn disconnect_task(socket: SocketPath, sink: Arc<dyn UiSink>) {
    let reply = helper_client::command(&socket, &Request::Disconnect {}).await;
    let kind = match &reply {
        Ok(Reply::Disconnected { .. }) => "disconnected",
        Ok(Reply::Refused {
            error: TunnelError::NotConnected,
        }) => "not_connected",
        Ok(_) => "unexpected_reply",
        Err(e) => e.kind(),
    };
    tracing::info!(event = "disconnect_outcome", outcome = kind);
    let _ = sink.send(UiMsg::DisconnectDone);
}
