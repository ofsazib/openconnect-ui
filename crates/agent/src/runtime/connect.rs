//! The user's Connect and Disconnect, run on the tokio runtime (task 009).
//!
//! [`connect_task`]: takes the password from its [`PasswordSource`] (`Keychain`: reads it with
//! `CredentialStore::get` in `spawn_blocking`; `Typed`: the password prompt's, task 012, no
//! Keychain read); builds
//! and encodes the whole `Connect { profile, secret: Password }` frame **before** the socket is
//! opened; queues the keeper's `UserConnect`; writes the frame. Outcomes (closed table):
//!
//! | step result | outcome |
//! | --- | --- |
//! | `get` → `NotFound` | `NoPassword` (the controller opens the password prompt, task 012), no frame |
//! | `get` → `Locked` / `AccessDenied` | `Notice(KeychainLocked / KeychainDenied)`, no frame |
//! | `get` → any other error, or the blocking task failed | `Notice(KeychainError)`, no frame |
//! | encode error | `Failed`, no frame |
//! | reply `Connecting` | `Sent` |
//! | reply `Refused{AlreadyConnected}` | `AlreadyConnected` |
//! | reply `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` | `Notice(OpenconnectUnavailable / SpawnFailed)` |
//! | any other reply, any `ClientError` | `Failed` |
//!
//! Each task sends its click's result exactly once, through a [`ClickResult`]: `send` consumes
//! it, and dropping it unsent (the task panicked or was cancelled) sends `Failed` /
//! `DisconnectDone`, so the menu's pending click (Guard 3) always gets its own result.
//!
//! The password lives in the `Password`, the `Request` and the zeroizing frame buffer, each
//! dropped when the task returns; log lines carry the Profile id and the outcome kind only.

use std::sync::Arc;

use ocui_core::credentials::{CredentialError, CredentialStore, Password};
use ocui_core::ipc::{
    ProfileWire, Reply, Request, Secret, SocketPath, TunnelError, WirePassword, encode_zeroizing,
};
use ocui_core::profile::Profile;
use ocui_core::ui_model::{ClickId, ConnectOutcome, Notice};

use super::cookies::{KeeperMsg, KeeperSender};
use super::helper_client::{self, ClientError};
use super::{UiMsg, UiSink, spawn_blocking_traced};

/// The outcome of a password read error (closed table in the module docs).
const fn outcome_of_read(e: CredentialError) -> ConnectOutcome {
    match e {
        CredentialError::NotFound => ConnectOutcome::NoPassword,
        CredentialError::Locked => ConnectOutcome::Notice(Notice::KeychainLocked),
        CredentialError::AccessDenied => ConnectOutcome::Notice(Notice::KeychainDenied),
        CredentialError::InvalidInput(_)
        | CredentialError::InvalidCookie(_)
        | CredentialError::Other(_) => ConnectOutcome::Notice(Notice::KeychainError),
    }
}

/// Where a user Connect's password comes from (closed list). `Debug` prints no secret.
pub enum PasswordSource {
    /// Read it from the credential store (a menu click).
    Keychain(Arc<dyn CredentialStore>),
    /// The password typed in the password prompt (task 012).
    Typed(Password),
}

impl std::fmt::Debug for PasswordSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Keychain(_) => f.write_str("Keychain"),
            Self::Typed(_) => f.write_str("Typed([REDACTED])"),
        }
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
        ConnectOutcome::NoPassword => "no_saved_password",
        ConnectOutcome::Notice(Notice::KeychainLocked) => "keychain_locked",
        ConnectOutcome::Notice(Notice::KeychainDenied) => "keychain_denied",
        ConnectOutcome::Notice(Notice::KeychainError) => "keychain_error",
        ConnectOutcome::Notice(Notice::OpenconnectUnavailable) => "openconnect_unavailable",
        ConnectOutcome::Notice(Notice::SpawnFailed) => "spawn_failed",
        ConnectOutcome::Failed => "failed",
    }
}

/// What a click's task sends back (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultKind {
    /// A user Connect: [`UiMsg::ConnectOutcome`].
    Connect,
    /// A Disconnect: [`UiMsg::DisconnectDone`].
    Disconnect,
}

/// The one result message of a click: [`ClickResult::send`] sends it; dropping it unsent sends
/// `ConnectOutcome(click, Failed)` or `DisconnectDone(click)`.
pub struct ClickResult {
    sink: Arc<dyn UiSink>,
    click: ClickId,
    kind: ResultKind,
    sent: bool,
}

impl ClickResult {
    /// The result of click `click`, sent to `sink`.
    #[must_use]
    pub fn new(sink: Arc<dyn UiSink>, click: ClickId, kind: ResultKind) -> Self {
        Self {
            sink,
            click,
            kind,
            sent: false,
        }
    }

    fn message(&self, outcome: ConnectOutcome) -> UiMsg {
        match self.kind {
            ResultKind::Connect => UiMsg::ConnectOutcome(self.click, outcome),
            ResultKind::Disconnect => UiMsg::DisconnectDone(self.click),
        }
    }

    /// Sends the result (`outcome` is used by a Connect result only).
    pub fn send(mut self, outcome: ConnectOutcome) {
        self.sent = true;
        let _ = self.sink.send(self.message(outcome));
    }
}

impl Drop for ClickResult {
    fn drop(&mut self) {
        if !self.sent {
            let _ = self.sink.send(self.message(ConnectOutcome::Failed));
        }
    }
}

/// Runs a user Connect of `profile` and sends its [`UiMsg::ConnectOutcome`] through `result`.
pub async fn connect_task(
    socket: SocketPath,
    profile: Profile,
    source: PasswordSource,
    keeper: KeeperSender,
    result: ClickResult,
) {
    let id = profile.id();
    let outcome = connect(&socket, profile, source, &keeper).await;
    tracing::info!(event = "connect_outcome", profile_id = %id, outcome = outcome_kind(outcome));
    result.send(outcome);
}

async fn connect(
    socket: &SocketPath,
    profile: Profile,
    source: PasswordSource,
    keeper: &KeeperSender,
) -> ConnectOutcome {
    let id = profile.id();
    let password = match source {
        PasswordSource::Typed(p) => p,
        PasswordSource::Keychain(store) => {
            let username = profile.fields().username().clone();
            match spawn_blocking_traced(move || store.get(id, &username)).await {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => return outcome_of_read(e),
                Err(_) => return ConnectOutcome::Notice(Notice::KeychainError),
            }
        }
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

/// Sends `Disconnect {}` and then [`UiMsg::DisconnectDone`] through `result`, whatever the reply
/// (the stream reports the state).
pub async fn disconnect_task(socket: SocketPath, result: ClickResult) {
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
    result.send(ConnectOutcome::Failed);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use ocui_core::ipc::TunnelState;
    use ocui_core::ui_model::{Effect, MenuId, ProfileEntry, UiModel};

    use super::*;

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";

    #[derive(Default)]
    struct Recorder(Mutex<Vec<UiMsg>>);

    impl UiSink for Recorder {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().unwrap().push(msg);
            true
        }
    }

    /// A click id the way the controller gets one: from a model's `Connect` effect.
    fn click() -> ClickId {
        let t = Instant::now();
        let id = ocui_core::profile::ProfileId::parse(P1).unwrap();
        let name = ocui_core::profile::ProfileName::try_from("Work").unwrap();
        let mut m = UiModel::new(vec![ProfileEntry { id, name }], false, t);
        m.on_state(TunnelState::Idle {}, t, 0);
        match m.on_click(MenuId::Profile(id), t).as_slice() {
            [Effect::Connect(_, c)] => *c,
            other => panic!("not one Connect: {other:?}"),
        }
    }

    /// T30 (task 012): `NotFound` is `NoPassword` (the prompt opens); the other read errors keep
    /// their notices; a typed source's `Debug` hides the password.
    #[test]
    fn read_errors_and_typed_source() {
        use ocui_core::credentials::PasswordRule;
        use ocui_core::redact::SecretString;
        let rows = [
            (CredentialError::NotFound, ConnectOutcome::NoPassword),
            (
                CredentialError::Locked,
                ConnectOutcome::Notice(Notice::KeychainLocked),
            ),
            (
                CredentialError::AccessDenied,
                ConnectOutcome::Notice(Notice::KeychainDenied),
            ),
            (
                CredentialError::Other(-1),
                ConnectOutcome::Notice(Notice::KeychainError),
            ),
            (
                CredentialError::InvalidInput(PasswordRule::Empty),
                ConnectOutcome::Notice(Notice::KeychainError),
            ),
        ];
        for (e, want) in rows {
            assert_eq!(outcome_of_read(e), want, "{e:?}");
        }
        assert_eq!(
            outcome_kind(ConnectOutcome::NoPassword),
            "no_saved_password"
        );
        let typed = PasswordSource::Typed(
            Password::parse(SecretString::from("PLANTED-pw-012".to_owned())).unwrap(),
        );
        assert_eq!(format!("{typed:?}"), "Typed([REDACTED])");
        assert_eq!(format!("{typed:#?}"), "Typed([REDACTED])");
    }

    /// T56 (Guard 3): a click's result is sent exactly once: by `send`, or by drop when unsent
    /// (also when the task panics), as `Failed` / `DisconnectDone` with the click's id.
    type Row = (&'static str, ResultKind, fn(ClickResult), UiMsg);

    #[test]
    fn click_result_sent_exactly_once() {
        let c = click();
        let rows: Vec<Row> = vec![
            (
                "connect send",
                ResultKind::Connect,
                |r| r.send(ConnectOutcome::Sent),
                UiMsg::ConnectOutcome(c, ConnectOutcome::Sent),
            ),
            (
                "connect drop",
                ResultKind::Connect,
                drop,
                UiMsg::ConnectOutcome(c, ConnectOutcome::Failed),
            ),
            (
                "disconnect send",
                ResultKind::Disconnect,
                |r| r.send(ConnectOutcome::Failed),
                UiMsg::DisconnectDone(c),
            ),
            (
                "disconnect drop",
                ResultKind::Disconnect,
                drop,
                UiMsg::DisconnectDone(c),
            ),
        ];
        for (name, kind, end, want) in rows {
            let sink = Arc::new(Recorder::default());
            end(ClickResult::new(sink.clone(), c, kind));
            assert_eq!(*sink.0.lock().unwrap(), [want], "{name}");
        }
        // A task that panics while it holds the result still sends it.
        let sink = Arc::new(Recorder::default());
        let result = ClickResult::new(sink.clone(), c, ResultKind::Connect);
        let joined = std::thread::spawn(move || {
            let _held = result;
            panic!("planted panic in a Connect task");
        })
        .join();
        assert!(joined.is_err());
        assert_eq!(
            *sink.0.lock().unwrap(),
            [UiMsg::ConnectOutcome(c, ConnectOutcome::Failed)]
        );
    }
}
