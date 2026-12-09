//! The user's Connect and Disconnect, run on the tokio runtime (task 009).
//!
//! [`connect_task`]: takes the password from its [`PasswordSource`] (`Keychain`: reads it with
//! `CredentialStore::get` in `spawn_blocking`; `Typed`: the password prompt's, task 012, no
//! Keychain read); builds
//! and encodes the whole `Connect { profile, secret: Password }` frame **before** the Helper connection is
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
//! | reply `Refused{Busy}` (a fingerprint probe runs; task 013) | `Notice(HelperBusy)` |
//! | any other reply, any `ClientError` | `Failed` |
//!
//! Task 013: [`connect_task`] takes a [`PinnedProfile`] (a Profile with a stored Server
//! fingerprint, by construction), and [`connect_frame`] — which `connect_task` and the Reconnect
//! policy's `attempt_task` both call — builds the `Connect` frame from one, so their `Connect`
//! always carries the pin and openconnect gets `--servercert`. (`Request::Connect` itself stays a
//! public core variant; task 013 Known limit 14.)
//!
//! Each task sends its click's result exactly once, through a [`ClickResult`]: `send` consumes
//! it, and dropping it unsent (the task panicked or was cancelled) sends `Failed` /
//! `DisconnectDone`, so the menu's pending click (Guard 3) always gets its own result.
//!
//! The password lives in the `Password`, the `Request` and the zeroizing frame buffer, each
//! dropped when the task returns; log lines carry the Profile id and the outcome kind only.

use std::sync::Arc;

use crate::runtime::link::HelperEndpoint;
use ocui_core::credentials::{CredentialError, CredentialStore, Password};
use ocui_core::ipc::{
    IpcError, ProfileWire, Reply, Request, Secret, TunnelError, WirePassword, encode_zeroizing,
};
use ocui_core::profile::{PinnedProfile, ProfileId};
use ocui_core::redact::Zeroizing;
use ocui_core::ui_model::{ClickId, ConnectOutcome, Notice};

use super::cookies::{KeeperMsg, KeeperSender};
use super::helper_client::{self, ClientError};
use super::probe::ProbeOutcome;
use super::{UiMsg, UiSink, spawn_blocking_traced};

/// The outcome of a password read error (closed table in the module docs).
const fn outcome_of_read(e: CredentialError) -> ConnectOutcome {
    match e {
        CredentialError::NotFound => ConnectOutcome::NoPassword,
        CredentialError::Locked => ConnectOutcome::Notice(Notice::KeychainLocked),
        CredentialError::AccessDenied => ConnectOutcome::Notice(Notice::KeychainDenied),
        CredentialError::InvalidInput(_)
        | CredentialError::InvalidCookie(_)
        | CredentialError::InvalidTotp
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
pub(crate) const fn outcome_of(reply: &Result<Reply, ClientError>) -> ConnectOutcome {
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
        Ok(Reply::Refused {
            error: TunnelError::Busy,
        }) => ConnectOutcome::Notice(Notice::HelperBusy),
        Ok(Reply::Refused {
            error: TunnelError::KillSwitchFailed,
        }) => ConnectOutcome::Notice(Notice::KillSwitchFailed),
        _ => ConnectOutcome::Failed,
    }
}

/// The `Connect { profile, secret }` frame of a Profile with a stored pin (task 013): the frame
/// `connect_task` and `attempt_task` send. Once it is encoded, and before it is returned (so
/// before any caller writes it to the Helper), `sink` gets `UiMsg::ConnectBuilt` with the
/// Profile id and the frame's server (round 2, F1: the trust flow's presenter of a later
/// certificate `Exited`). The sink is the main thread's one FIFO queue, the one the Helper's
/// Tunnel states also reach it through, so that message is handled before any state of the
/// frame's Tunnel.
///
/// # Errors
/// The encode error (the frame is over the size limit); nothing is announced then.
pub fn connect_frame(
    profile: PinnedProfile,
    secret: Secret,
    sink: &dyn UiSink,
) -> Result<Zeroizing<Vec<u8>>, IpcError> {
    let profile = profile.into_profile();
    let built = UiMsg::ConnectBuilt {
        profile_id: profile.id(),
        server: profile.fields().server_url().clone(),
    };
    let request = Request::Connect {
        profile: ProfileWire::new(profile),
        secret,
    };
    let frame = encode_zeroizing(&request)?;
    let _ = sink.send(built);
    Ok(frame)
}

pub(crate) const fn outcome_kind(o: ConnectOutcome) -> &'static str {
    match o {
        ConnectOutcome::Sent => "sent",
        ConnectOutcome::AlreadyConnected => "already_connected",
        ConnectOutcome::NoPassword => "no_saved_password",
        ConnectOutcome::Notice(Notice::KeychainLocked) => "keychain_locked",
        ConnectOutcome::Notice(Notice::KeychainDenied) => "keychain_denied",
        ConnectOutcome::Notice(Notice::KeychainError) => "keychain_error",
        ConnectOutcome::Notice(Notice::OpenconnectUnavailable) => "openconnect_unavailable",
        ConnectOutcome::Notice(Notice::SpawnFailed) => "spawn_failed",
        ConnectOutcome::Notice(Notice::FingerprintUnavailable) => "fingerprint_unavailable",
        ConnectOutcome::Notice(Notice::PinNotSaved) => "pin_not_saved",
        ConnectOutcome::Notice(Notice::HelperBusy) => "helper_busy",
        ConnectOutcome::Notice(Notice::SignInFailed) => "sign_in_failed",
        ConnectOutcome::Notice(Notice::SignInTimedOut) => "sign_in_timed_out",
        ConnectOutcome::Notice(Notice::KillSwitchFailed) => "kill_switch_failed",
        ConnectOutcome::Failed => "failed",
        ConnectOutcome::AwaitingTrust => "awaiting_trust",
        ConnectOutcome::SignInCancelled => "sign_in_cancelled",
    }
}

/// What a click's task sends back (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultKind {
    /// A user Connect: [`UiMsg::ConnectOutcome`].
    Connect,
    /// A Disconnect: [`UiMsg::DisconnectDone`].
    Disconnect,
    /// A fingerprint probe (task 013): [`UiMsg::ProbeDone`].
    Probe,
}

/// The one result message of a click: [`ClickResult::send`] sends it; dropping it unsent sends
/// `ConnectOutcome(click, Failed)`, `DisconnectDone(click)` or `ProbeDone(click, Ended(Failed))`.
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

    /// The click this result belongs to.
    #[must_use]
    pub const fn click(&self) -> ClickId {
        self.click
    }

    fn message(&self, outcome: ConnectOutcome) -> UiMsg {
        match self.kind {
            ResultKind::Connect => UiMsg::ConnectOutcome(self.click, outcome),
            ResultKind::Disconnect => UiMsg::DisconnectDone(self.click),
            ResultKind::Probe => UiMsg::ProbeDone(self.click, ProbeOutcome::Ended(outcome)),
        }
    }

    /// Sends a probe's pin and the server it was probed from (task 013; a `Probe` result only —
    /// any other kind sends `Failed`).
    pub fn send_pin(
        mut self,
        id: ProfileId,
        server: ocui_core::profile::ServerUrl,
        pin: ocui_core::profile::Fingerprint,
    ) {
        self.sent = true;
        let msg = match self.kind {
            ResultKind::Probe => {
                UiMsg::ProbeDone(self.click, ProbeOutcome::Pin { id, server, pin })
            }
            ResultKind::Connect | ResultKind::Disconnect => self.message(ConnectOutcome::Failed),
        };
        let _ = self.sink.send(msg);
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
    helper: HelperEndpoint,
    profile: PinnedProfile,
    source: PasswordSource,
    keeper: KeeperSender,
    result: ClickResult,
) {
    let id = profile.profile().id();
    let sink = Arc::clone(&result.sink);
    let outcome = connect(&helper, profile, source, &keeper, &*sink).await;
    tracing::info!(event = "connect_outcome", profile_id = %id, outcome = outcome_kind(outcome));
    result.send(outcome);
}

async fn connect(
    helper: &HelperEndpoint,
    profile: PinnedProfile,
    source: PasswordSource,
    keeper: &KeeperSender,
    sink: &dyn UiSink,
) -> ConnectOutcome {
    let id = profile.profile().id();
    let password = match source {
        PasswordSource::Typed(p) => p,
        PasswordSource::Keychain(store) => {
            let username = profile.profile().fields().username().clone();
            match spawn_blocking_traced(move || store.get(id, &username)).await {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => return outcome_of_read(e),
                Err(_) => return ConnectOutcome::Notice(Notice::KeychainError),
            }
        }
    };
    let Ok(frame) = connect_frame(
        profile,
        Secret::Password(WirePassword::from(password)),
        sink,
    ) else {
        return ConnectOutcome::Failed;
    };
    let _ = keeper.send(KeeperMsg::UserConnect { profile_id: id });
    tracing::info!(event = "connect_sent", profile_id = %id);
    let reply = helper_client::command_frame(helper, &frame).await;
    if let Err(e) = &reply {
        tracing::warn!(event = "connect_failed", profile_id = %id, error = e.kind());
    }
    outcome_of(&reply)
}

/// Sends `KillSwitchOff {}` (task 032, the menu's `Turn Off Kill Switch`) and logs the result by
/// kind; the stream reports the kill switch's new status.
pub async fn kill_switch_off_task(helper: HelperEndpoint) {
    let reply = helper_client::command(&helper, &Request::KillSwitchOff {}).await;
    let kind = match &reply {
        Ok(Reply::KillSwitchCleared {}) => "cleared",
        Ok(Reply::Refused {
            error: TunnelError::KillSwitchFailed,
        }) => "kill_switch_failed",
        Ok(_) => "unexpected_reply",
        Err(e) => e.kind(),
    };
    tracing::info!(event = "kill_switch_off_outcome", outcome = kind);
}

/// Sends `Disconnect {}` and then [`UiMsg::DisconnectDone`] through `result`, whatever the reply
/// (the stream reports the state).
pub async fn disconnect_task(helper: HelperEndpoint, result: ClickResult) {
    let reply = helper_client::command(&helper, &Request::Disconnect {}).await;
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
        let mut m = UiModel::new(
            vec![ProfileEntry {
                id,
                name,
                auth: ocui_core::profile::Auth::Password,
                address: None,
            }],
            false,
            t,
        );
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
            (
                "probe drop (task 013)",
                ResultKind::Probe,
                drop,
                UiMsg::ProbeDone(c, ProbeOutcome::Ended(ConnectOutcome::Failed)),
            ),
            (
                "probe send",
                ResultKind::Probe,
                |r| r.send(ConnectOutcome::Notice(Notice::HelperBusy)),
                UiMsg::ProbeDone(
                    c,
                    ProbeOutcome::Ended(ConnectOutcome::Notice(Notice::HelperBusy)),
                ),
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

    const PIN: &str = "pin-sha256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

    fn pinned() -> PinnedProfile {
        let fields = ocui_core::profile::ProfileFields::parse(&ocui_core::profile::ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            server_fingerprint: Some(PIN.into()),
            ..ocui_core::profile::ProfileInput::default()
        })
        .unwrap();
        PinnedProfile::try_from(ocui_core::profile::Profile::new(
            ProfileId::parse(P1).unwrap(),
            fields,
        ))
        .unwrap()
    }

    /// Task 013 T61: the `Connect` frame carries the `PinnedProfile`'s pin.
    #[test]
    fn connect_frame_carries_the_pin() {
        let announced = Recorder::default();
        let frame = connect_frame(
            pinned(),
            Secret::Password(WirePassword::parse("pw".into()).unwrap()),
            &announced,
        )
        .unwrap();
        // Round 2 (F1): the frame is announced with its Profile id and server, once.
        assert_eq!(
            *announced.0.lock().unwrap(),
            [UiMsg::ConnectBuilt {
                profile_id: ProfileId::parse(P1).unwrap(),
                server: pinned().profile().fields().server_url().clone(),
            }]
        );
        match ocui_core::ipc::decode_request(&frame[4..]).unwrap() {
            Request::Connect { profile, .. } => assert_eq!(
                profile
                    .profile()
                    .fields()
                    .server_fingerprint()
                    .map(ocui_core::profile::Fingerprint::as_str),
                Some(PIN)
            ),
            other => panic!("{other:?}"),
        }
        // A pin-sending sibling `send_pin` of a non-probe result sends that kind's `Failed`.
        let c = click();
        let sink = Arc::new(Recorder::default());
        ClickResult::new(sink.clone(), c, ResultKind::Connect).send_pin(
            ProfileId::parse(P1).unwrap(),
            pinned().profile().fields().server_url().clone(),
            pinned().pin().clone(),
        );
        assert_eq!(
            *sink.0.lock().unwrap(),
            [UiMsg::ConnectOutcome(c, ConnectOutcome::Failed)]
        );
    }

    /// Task 013 T63 (F3): the `Connect` outcome table's `Busy` row, and its neighbours.
    #[test]
    fn outcome_table_busy_row() {
        let refused = |error| Ok(Reply::Refused { error });
        assert_eq!(
            outcome_of(&refused(TunnelError::Busy)),
            ConnectOutcome::Notice(Notice::HelperBusy)
        );
        assert_eq!(
            outcome_of(&refused(TunnelError::AlreadyConnected)),
            ConnectOutcome::AlreadyConnected
        );
        assert_eq!(
            outcome_of(&Ok(Reply::ProbeFailed {
                reason: ocui_core::ipc::ProbeFailure::Network
            })),
            ConnectOutcome::Failed
        );
        assert_eq!(
            outcome_kind(ConnectOutcome::AwaitingTrust),
            "awaiting_trust"
        );
        assert_eq!(
            outcome_kind(ConnectOutcome::Notice(Notice::HelperBusy)),
            "helper_busy"
        );
    }

    /// T38 (task 032): `Refused { KillSwitchFailed }` → the `KillSwitchFailed` notice, an error
    /// notice with its own text.
    #[test]
    fn kill_switch_failed_maps_to_its_notice() {
        let o = outcome_of(&Ok(Reply::Refused {
            error: TunnelError::KillSwitchFailed,
        }));
        assert_eq!(o, ConnectOutcome::Notice(Notice::KillSwitchFailed));
        assert_eq!(outcome_kind(o), "kill_switch_failed");
        assert!(Notice::KillSwitchFailed.is_error());
        assert_eq!(
            Notice::KillSwitchFailed.text(),
            "Error: kill switch could not be set up"
        );
    }

    /// T39 (task 032): the `Connect` frame carries the Profile's `kill_switch` and `allow_lan`.
    #[test]
    fn connect_frame_carries_kill_switch() {
        for (ks, lan) in [(true, true), (true, false), (false, false)] {
            let fields =
                ocui_core::profile::ProfileFields::parse(&ocui_core::profile::ProfileInput {
                    name: "Work".into(),
                    server_url: "vpn.example.com".into(),
                    username: "u".into(),
                    kill_switch: ks,
                    allow_lan: lan,
                    ..ocui_core::profile::ProfileInput::default()
                })
                .unwrap();
            let p =
                ocui_core::profile::Profile::new(ocui_core::profile::ProfileId::new_v4(), fields);
            let wire = ocui_core::ipc::ProfileWire::new(p);
            let json = serde_json::to_value(&wire).unwrap();
            assert_eq!(json["kill_switch"], serde_json::Value::Bool(ks));
            assert_eq!(json["allow_lan"], serde_json::Value::Bool(lan));
        }
    }
}
