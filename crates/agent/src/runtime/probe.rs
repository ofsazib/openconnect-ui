//! The user connect's fingerprint probe (task 013), run on the tokio runtime.
//!
//! [`probe_task`] encodes `ProbeFingerprint { profile }` before the Helper connection opens (the request has
//! no secret field; no Keychain call is made), sends it with [`PROBE_COMMAND_DEADLINE`] and sends
//! the click's [`UiMsg::ProbeDone`] exactly once through its [`ClickResult`]. Outcomes (closed
//! table; the last row is the `_` arm):
//!
//! | reply | outcome |
//! | --- | --- |
//! | `Fingerprint{pin}`, `pin ≠ PROBE_PIN` | `Pin{id, server, pin}` |
//! | `Fingerprint{PROBE_PIN}`, `ProbeFailed{Network}`, `ProbeFailed{Timeout}` | `Ended(Notice(FingerprintUnavailable))` |
//! | `Refused{AlreadyConnected}` | `Ended(AlreadyConnected)` |
//! | `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` | `Ended(Notice(OpenconnectUnavailable / SpawnFailed))` |
//! | `Refused{Busy}` | `Ended(Notice(HelperBusy))` |
//! | `ProbeFailed{Shutdown}`, any other reply, any `ClientError` | `Ended(Failed)` |
//!
//! `server` is read from the same Profile value the request carries, so a pin is always paired
//! with the server it was probed from (round 2, F1); the trust flow refuses it when the Profile's
//! server has changed since.
//!
//! Log lines carry the Profile id and the outcome kind only (never the pin, name or host).

use std::time::Duration;

use crate::runtime::link::HelperEndpoint;
use ocui_core::ipc::{ProbeFailure, ProfileWire, Reply, Request, TunnelError};
use ocui_core::openconnect::PROBE_PIN;
use ocui_core::profile::{Fingerprint, Profile, ProfileId, ServerUrl};
use ocui_core::ui_model::{ConnectOutcome, Notice};

use super::connect::ClickResult;
use super::helper_client::{self, ClientError};

/// The probe reply's deadline: the handshake (5 s), the Helper's `--version` check (5 s), the
/// probe deadline (20 s) and the drain grace (1 s), with room to spare.
pub const PROBE_COMMAND_DEADLINE: Duration = Duration::from_secs(35);

/// How a probe click ended (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// The server `server` presented this pin to the probe of this Profile: the trust dialog
    /// asks.
    Pin {
        /// The Profile.
        id: ProfileId,
        /// The server the probe was sent for.
        server: ServerUrl,
        /// The presented pin.
        pin: Fingerprint,
    },
    /// No pin: the click ends with this outcome.
    Ended(ConnectOutcome),
}

/// The outcome of a probe reply for Profile `id`, probed at `server` (the module table).
#[must_use]
pub fn outcome_of(
    id: ProfileId,
    server: &ServerUrl,
    reply: Result<Reply, ClientError>,
) -> ProbeOutcome {
    let ended = |o| ProbeOutcome::Ended(o);
    match reply {
        Ok(Reply::Fingerprint { pin }) if pin.as_str() != PROBE_PIN => ProbeOutcome::Pin {
            id,
            server: server.clone(),
            pin,
        },
        Ok(
            Reply::Fingerprint { .. }
            | Reply::ProbeFailed {
                reason: ProbeFailure::Network | ProbeFailure::Timeout,
            },
        ) => ended(ConnectOutcome::Notice(Notice::FingerprintUnavailable)),
        Ok(Reply::Refused {
            error: TunnelError::AlreadyConnected,
        }) => ended(ConnectOutcome::AlreadyConnected),
        Ok(Reply::Refused {
            error: TunnelError::OpenconnectUnavailable { .. },
        }) => ended(ConnectOutcome::Notice(Notice::OpenconnectUnavailable)),
        Ok(Reply::Refused {
            error: TunnelError::SpawnFailed,
        }) => ended(ConnectOutcome::Notice(Notice::SpawnFailed)),
        Ok(Reply::Refused {
            error: TunnelError::Busy,
        }) => ended(ConnectOutcome::Notice(Notice::HelperBusy)),
        _ => ended(ConnectOutcome::Failed),
    }
}

const fn kind(o: &ProbeOutcome) -> &'static str {
    match o {
        ProbeOutcome::Pin { .. } => "pin",
        ProbeOutcome::Ended(ConnectOutcome::Notice(Notice::FingerprintUnavailable)) => {
            "fingerprint_unavailable"
        }
        ProbeOutcome::Ended(ConnectOutcome::AlreadyConnected) => "already_connected",
        ProbeOutcome::Ended(ConnectOutcome::Notice(Notice::HelperBusy)) => "helper_busy",
        ProbeOutcome::Ended(ConnectOutcome::Notice(_)) => "notice",
        ProbeOutcome::Ended(_) => "failed",
    }
}

/// Probes `profile`'s server and sends the click's [`UiMsg::ProbeDone`] through `result`.
///
/// [`UiMsg::ProbeDone`]: super::UiMsg::ProbeDone
pub async fn probe_task(helper: HelperEndpoint, profile: Profile, result: ClickResult) {
    probe_task_within(helper, profile, result, PROBE_COMMAND_DEADLINE).await;
}

/// [`probe_task`] with the reply deadline `deadline` (tests shorten it).
pub async fn probe_task_within(
    helper: HelperEndpoint,
    profile: Profile,
    result: ClickResult,
    deadline: Duration,
) {
    let id = profile.id();
    let server = profile.fields().server_url().clone();
    let request = Request::ProbeFingerprint {
        profile: ProfileWire::new(profile),
    };
    let outcome = match ocui_core::ipc::encode(&request) {
        Ok(frame) => {
            tracing::info!(event = "probe_sent", profile_id = %id);
            let reply = helper_client::command_frame_within(&helper, &frame, deadline).await;
            if let Err(e) = &reply {
                tracing::warn!(event = "probe_failed", profile_id = %id, error = e.kind());
            }
            outcome_of(id, &server, reply)
        }
        Err(_) => ProbeOutcome::Ended(ConnectOutcome::Failed),
    };
    tracing::info!(event = "probe_outcome", profile_id = %id, outcome = kind(&outcome));
    match outcome {
        ProbeOutcome::Pin { id, server, pin } => result.send_pin(id, server, pin),
        ProbeOutcome::Ended(o) => result.send(o),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use ocui_core::ipc::{UnavailableReason, decode_request, encode};
    use ocui_core::profile::{ProfileFields, ProfileInput};
    use ocui_core::ui_model::{ClickId, Effect, MenuId, ProfileEntry, UiModel};

    use super::*;
    use crate::runtime::connect::ResultKind;
    use crate::runtime::{UiMsg, UiSink};

    const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
    const PIN: &str = "pin-sha256:cHJlc2VudGVkLWJ5LXRoZS1zZXJ2ZXItdDAxMy10c3Q=";

    fn id() -> ProfileId {
        ProfileId::parse(P1).unwrap()
    }

    fn profile() -> Profile {
        let fields = ProfileFields::parse(&ProfileInput {
            name: "Work".into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            ..ProfileInput::default()
        })
        .unwrap();
        Profile::new(id(), fields)
    }

    fn fp(s: &str) -> Fingerprint {
        Fingerprint::try_from(s).unwrap()
    }

    fn server() -> ServerUrl {
        ServerUrl::try_from("vpn.example.com").unwrap()
    }

    #[derive(Default)]
    struct Recorder(Mutex<Vec<UiMsg>>);

    impl UiSink for Recorder {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().unwrap().push(msg);
            true
        }
    }

    fn click() -> ClickId {
        let t = Instant::now();
        let name = ocui_core::profile::ProfileName::try_from("Work").unwrap();
        let mut m = UiModel::new(
            vec![ProfileEntry {
                id: id(),
                name,
                auth: ocui_core::profile::Auth::Password,
                address: None,
            }],
            false,
            t,
        );
        m.on_state(ocui_core::ipc::TunnelState::Idle {}, t, 0);
        match m.on_click(MenuId::Profile(id()), t).as_slice() {
            [Effect::Connect(_, c)] => *c,
            other => panic!("{other:?}"),
        }
    }

    /// Task 013 T35: every row of the module table.
    #[test]
    fn probe_outcome_table() {
        let ended = ProbeOutcome::Ended;
        let refused = |error| Ok(Reply::Refused { error });
        let rows: Vec<(Result<Reply, ClientError>, ProbeOutcome)> = vec![
            (
                Ok(Reply::Fingerprint { pin: fp(PIN) }),
                ProbeOutcome::Pin {
                    id: id(),
                    server: server(),
                    pin: fp(PIN),
                },
            ),
            (
                Ok(Reply::Fingerprint { pin: fp(PROBE_PIN) }),
                ended(ConnectOutcome::Notice(Notice::FingerprintUnavailable)),
            ),
            (
                Ok(Reply::ProbeFailed {
                    reason: ProbeFailure::Network,
                }),
                ended(ConnectOutcome::Notice(Notice::FingerprintUnavailable)),
            ),
            (
                Ok(Reply::ProbeFailed {
                    reason: ProbeFailure::Timeout,
                }),
                ended(ConnectOutcome::Notice(Notice::FingerprintUnavailable)),
            ),
            (
                Ok(Reply::ProbeFailed {
                    reason: ProbeFailure::Shutdown,
                }),
                ended(ConnectOutcome::Failed),
            ),
            (
                refused(TunnelError::AlreadyConnected),
                ended(ConnectOutcome::AlreadyConnected),
            ),
            (
                refused(TunnelError::OpenconnectUnavailable {
                    reason: UnavailableReason::CopyInvalid,
                }),
                ended(ConnectOutcome::Notice(Notice::OpenconnectUnavailable)),
            ),
            (
                refused(TunnelError::SpawnFailed),
                ended(ConnectOutcome::Notice(Notice::SpawnFailed)),
            ),
            (
                refused(TunnelError::Busy),
                ended(ConnectOutcome::Notice(Notice::HelperBusy)),
            ),
            (
                refused(TunnelError::NotConnected),
                ended(ConnectOutcome::Failed),
            ),
            (
                Ok(Reply::Connecting { profile_id: id() }),
                ended(ConnectOutcome::Failed),
            ),
            (Err(ClientError::TimedOut), ended(ConnectOutcome::Failed)),
            (Err(ClientError::NotRunning), ended(ConnectOutcome::Failed)),
            (Err(ClientError::BadReply), ended(ConnectOutcome::Failed)),
            (Err(ClientError::Closed), ended(ConnectOutcome::Failed)),
        ];
        for (reply, want) in rows {
            let name = format!("{reply:?}");
            assert_eq!(outcome_of(id(), &server(), reply), want, "{name}");
        }
    }

    /// A one-connection server: acks `Hello`, records the request body, then runs `answer`.
    fn serve(
        answer: fn(&mut std::os::unix::net::UnixStream),
    ) -> (tempfile::TempDir, HelperEndpoint, Arc<Mutex<Vec<u8>>>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let got = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&got);
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let read = |s: &mut std::os::unix::net::UnixStream| {
                let mut h = [0u8; 4];
                s.read_exact(&mut h).unwrap();
                let mut b = vec![0u8; u32::from_be_bytes(h) as usize];
                s.read_exact(&mut b).unwrap();
                b
            };
            let _hello = read(&mut s);
            s.write_all(
                &encode(&Reply::Hello {
                    protocol_version: 2,
                })
                .unwrap(),
            )
            .unwrap();
            *seen.lock().unwrap() = read(&mut s);
            answer(&mut s);
            std::thread::sleep(Duration::from_secs(2));
        });
        (
            dir,
            HelperEndpoint::socket(path.to_str().unwrap().parse().unwrap()),
            got,
        )
    }

    /// Task 013 T35/AC2: the request is `{type, profile}` with no secret; the pin comes back as
    /// the click's `ProbeDone`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn probe_task_sends_no_secret_and_returns_the_pin() {
        let (_dir, helper, got) = serve(|s| {
            s.write_all(
                &encode(&Reply::Fingerprint {
                    pin: Fingerprint::try_from(PIN).unwrap(),
                })
                .unwrap(),
            )
            .unwrap();
        });
        let sink = Arc::new(Recorder::default());
        let c = click();
        probe_task(
            helper,
            profile(),
            ClickResult::new(sink.clone(), c, ResultKind::Probe),
        )
        .await;
        assert_eq!(
            *sink.0.lock().unwrap(),
            [UiMsg::ProbeDone(
                c,
                ProbeOutcome::Pin {
                    id: id(),
                    server: profile().fields().server_url().clone(),
                    pin: fp(PIN)
                }
            )]
        );
        let body = got.lock().unwrap().clone();
        assert_eq!(
            decode_request(&body),
            Ok(Request::ProbeFingerprint {
                profile: ProfileWire::new(profile())
            })
        );
        // `decode_request` refuses any key but `type` and `profile` (deny_unknown_fields).
        assert!(!String::from_utf8_lossy(&body).contains("secret"));
    }

    /// Task 013 T36: the reply deadline covers the Helper's verify, probe and drain; a silent
    /// Helper past a short deadline ends the click with `Failed`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn probe_deadline_and_a_silent_helper() {
        let sum = helper_client::HANDSHAKE_DEADLINE
            + ocui_core::openconnect::VERSION_DEADLINE
            + ocui_core::tunnel::PROBE_DEADLINE
            + Duration::from_secs(1);
        assert!(
            PROBE_COMMAND_DEADLINE >= sum,
            "{PROBE_COMMAND_DEADLINE:?} < {sum:?}"
        );
        assert_eq!(PROBE_COMMAND_DEADLINE, Duration::from_secs(35));
        let (_dir, helper, _got) = serve(|_| {});
        let sink = Arc::new(Recorder::default());
        let c = click();
        probe_task_within(
            helper,
            profile(),
            ClickResult::new(sink.clone(), c, ResultKind::Probe),
            Duration::from_millis(300),
        )
        .await;
        assert_eq!(
            *sink.0.lock().unwrap(),
            [UiMsg::ProbeDone(
                c,
                ProbeOutcome::Ended(ConnectOutcome::Failed)
            )]
        );
    }
}
