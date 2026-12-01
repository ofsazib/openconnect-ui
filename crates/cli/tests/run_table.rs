//! Task 036 T-H1..T-H4, T-A2, T-C5, T-C11, T-C12, T-D6, the F2 table and the output shapes:
//! `ocui`'s commands against a fake Helper, a fake Agent and an injected clock.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent::runtime::helper_client::ClientError;
use ocui_cli::app_link::{AgentFailure, AgentPort};
use ocui_cli::args::Command;
use ocui_cli::helper::{HelperPort, HelperStop};
use ocui_cli::output::{Printed, render};
use ocui_cli::run::{Clock, run};
use ocui_core::control::{
    CliRefusal, ControlName, ControlReply, ControlRequest, HelperLink, HostText, ListedProfile,
    ReasonText, StopKind, Target,
};
use ocui_core::ipc::{ExitKind, ExitReason, IpcError, TunnelState};
use ocui_core::profile::ProfileId;

const P1: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1";
const P2: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2";
const NOW: u64 = 1_800_000_000;

fn id(s: &str) -> ProfileId {
    ProfileId::parse(s).unwrap()
}

fn name(s: &str) -> ControlName {
    ControlName::try_from(s).unwrap()
}

struct FakeHelper {
    status: Result<TunnelState, ClientError>,
    stop: Result<HelperStop, ClientError>,
    calls: AtomicUsize,
}

impl FakeHelper {
    fn with(status: Result<TunnelState, ClientError>) -> Self {
        Self {
            status,
            stop: Ok(HelperStop::Disconnected),
            calls: AtomicUsize::new(0),
        }
    }
    fn stopping(stop: Result<HelperStop, ClientError>) -> Self {
        Self {
            stop,
            ..Self::with(Ok(TunnelState::Idle {}))
        }
    }
}

impl HelperPort for FakeHelper {
    fn status(&self) -> impl Future<Output = Result<TunnelState, ClientError>> + Send {
        self.calls.fetch_add(1, Ordering::SeqCst);
        std::future::ready(self.status.clone())
    }
    fn disconnect(&self) -> impl Future<Output = Result<HelperStop, ClientError>> + Send {
        self.calls.fetch_add(1, Ordering::SeqCst);
        std::future::ready(self.stop)
    }
}

/// An Agent that answers every request with `reply`, or never answers.
struct FakeAgent {
    reply: Option<Result<ControlReply, AgentFailure>>,
    seen: Mutex<Vec<ControlRequest>>,
}

impl FakeAgent {
    fn answering(reply: Result<ControlReply, AgentFailure>) -> Self {
        Self {
            reply: Some(reply),
            seen: Mutex::new(Vec::new()),
        }
    }
    fn silent() -> Self {
        Self {
            reply: None,
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl AgentPort for FakeAgent {
    async fn request(&self, request: ControlRequest) -> Result<ControlReply, AgentFailure> {
        self.seen.lock().unwrap().push(request);
        match &self.reply {
            Some(r) => r.clone(),
            None => std::future::pending().await,
        }
    }
}

/// A clock whose deadlines fire at once (`fires`) or never.
struct FakeClock {
    fires: bool,
}

impl Clock for FakeClock {
    async fn sleep(&self, _d: Duration) {
        if !self.fires {
            std::future::pending::<()>().await;
        }
    }
    fn wall_now(&self) -> u64 {
        NOW
    }
}

const NEVER: FakeClock = FakeClock { fires: false };

fn exec(
    command: &Command,
    helper: &FakeHelper,
    agent: &FakeAgent,
    clock: &FakeClock,
    json: bool,
) -> Printed {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let r = rt.block_on(run(command, helper, agent, clock));
    render(&r, json)
}

fn connected(i: &str, since: u64) -> TunnelState {
    TunnelState::Connected {
        profile_id: id(i),
        ip: "10.0.0.2".parse().unwrap(),
        since,
    }
}

fn profiles(helper: HelperLink) -> ControlReply {
    ControlReply::Profiles {
        profiles: vec![
            ListedProfile {
                id: id(P2),
                name: name("Home"),
                host: HostText::try_from("home.example.net".to_owned()).unwrap(),
                default: false,
            },
            ListedProfile {
                id: id(P1),
                name: name("Work"),
                host: HostText::try_from("vpn.example.com".to_owned()).unwrap(),
                default: true,
            },
        ],
        helper,
    }
}

fn connect(n: Option<&str>) -> Command {
    Command::Connect {
        name: n.map(name),
        timeout: 60,
    }
}

/// T-H1: status from the Helper, the name from the Agent, the uptime from the clock.
#[test]
fn status_connected_text() {
    let helper = FakeHelper::with(Ok(connected(P1, NOW - 3723)));
    let agent = FakeAgent::answering(Ok(profiles(HelperLink::Up)));
    let p = exec(&Command::Status, &helper, &agent, &NEVER, false);
    assert_eq!(p.code, 0);
    assert_eq!(p.stdout, "Connected · Work · 10.0.0.2 · up 1h 2m\n");
    assert_eq!(p.stderr, "");
    assert_eq!(*agent.seen.lock().unwrap(), [ControlRequest::List {}]);
}

/// T-H2: with no Agent, status still works and shows the id.
#[test]
fn status_without_agent_shows_the_id() {
    let helper = FakeHelper::with(Ok(connected(P1, NOW)));
    for failure in [AgentFailure::NotRunning, AgentFailure::Unreachable] {
        let agent = FakeAgent::answering(Err(failure));
        let p = exec(&Command::Status, &helper, &agent, &NEVER, false);
        assert_eq!(p.code, 0);
        assert_eq!(p.stdout, format!("Connected · {P1} · 10.0.0.2 · up 0m\n"));
    }
    // An Agent that never answers: the 5 s lookup deadline (fired here) shows the id.
    let agent = FakeAgent::silent();
    let p = exec(
        &Command::Status,
        &helper,
        &agent,
        &FakeClock { fires: true },
        false,
    );
    assert_eq!(p.code, 0);
    assert!(p.stdout.contains(P1));
}

/// T-H3: `status --json` has exactly the documented keys for each of the seven states.
#[test]
fn status_json_every_state() {
    let exited = TunnelState::Exited {
        profile_id: id(P1),
        reason: ExitReason::Exited {
            code_or_signal: ExitKind::Code(2),
        },
        at: NOW,
        was_connected: true,
    };
    let rows: Vec<(TunnelState, &str)> = vec![
        (TunnelState::Idle {}, "Idle"),
        (TunnelState::Connecting { profile_id: id(P1) }, "Connecting"),
        (
            TunnelState::AwaitingOtp { profile_id: id(P1) },
            "AwaitingOtp",
        ),
        (connected(P1, NOW - 10), "Connected"),
        (TunnelState::Disconnecting {}, "Disconnecting"),
        (exited, "Exited"),
        (
            TunnelState::Suspended {
                profile_id: id(P1),
                at: NOW,
            },
            "Suspended",
        ),
    ];
    let want: BTreeSet<&str> = [
        "ok",
        "state",
        "profile_id",
        "profile",
        "ip",
        "uptime_secs",
        "reason",
    ]
    .into();
    for (state, kind) in rows {
        let helper = FakeHelper::with(Ok(state.clone()));
        let agent = FakeAgent::answering(Ok(profiles(HelperLink::Up)));
        let p = exec(&Command::Status, &helper, &agent, &NEVER, true);
        assert_eq!(p.code, 0, "{kind}");
        let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
        let keys: BTreeSet<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, want, "{kind}");
        assert_eq!(v["state"], kind);
        assert_eq!(v["ok"], true);
        let has_profile = !matches!(state, TunnelState::Idle {} | TunnelState::Disconnecting {});
        assert_eq!(v["profile_id"].is_string(), has_profile, "{kind}");
        assert_eq!(v["profile"].is_string(), has_profile, "{kind}");
        assert_eq!(v["ip"].is_string(), kind == "Connected");
        assert_eq!(
            v["uptime_secs"].as_u64(),
            (kind == "Connected").then_some(10)
        );
        assert_eq!(v["reason"].is_string(), kind == "Exited");
    }
}

/// Each Helper failure (closed list, every `ClientError` shape) with its exit status, JSON kind
/// and message.
fn helper_failure_rows() -> [(ClientError, u8, &'static str, String); 7] {
    let down = || "the Helper is not running".to_owned();
    [
        (ClientError::NotRunning, 4, "helper_not_running", down()),
        (ClientError::Closed, 4, "helper_not_running", down()),
        (
            ClientError::TimedOut,
            1,
            "failed",
            ClientError::TimedOut.to_string(),
        ),
        (
            ClientError::BadReply,
            1,
            "failed",
            ClientError::BadReply.to_string(),
        ),
        (
            ClientError::Io(std::io::ErrorKind::ConnectionReset),
            1,
            "failed",
            ClientError::Io(std::io::ErrorKind::ConnectionReset).to_string(),
        ),
        (
            ClientError::Refused(IpcError::PeerRejected),
            1,
            "failed",
            ClientError::Refused(IpcError::PeerRejected).to_string(),
        ),
        (
            ClientError::Refused(IpcError::UnsupportedVersion),
            1,
            "failed",
            ClientError::Refused(IpcError::UnsupportedVersion).to_string(),
        ),
    ]
}

/// Asserts `p` (text mode, or `--json` when `json`) is the failure `(code, kind, message)`.
fn assert_failure(p: &Printed, json: bool, code: u8, kind: &str, message: &str, row: &str) {
    assert_eq!(p.code, code, "{row}");
    if json {
        assert_eq!(p.stderr, "", "{row}");
        let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"ok": false, "error": kind, "message": message}),
            "{row}"
        );
    } else {
        assert_eq!(p.stdout, "", "{row}");
        assert_eq!(p.stderr, format!("ocui: {message}\n"), "{row}");
    }
}

/// T-H4, task 036.02: Helper failures: `NotRunning` and `Closed` → exit 4 (`NotRunning` is also
/// what `sudo ocui status` gets: Known limit 11); `Io`, `TimedOut`, `Refused`, `BadReply` → exit 1.
#[test]
fn status_helper_failures() {
    let agent = FakeAgent::answering(Ok(profiles(HelperLink::Up)));
    for (e, code, kind, message) in helper_failure_rows() {
        for json in [false, true] {
            let p = exec(
                &Command::Status,
                &FakeHelper::with(Err(e)),
                &agent,
                &NEVER,
                json,
            );
            assert_failure(
                &p,
                json,
                code,
                kind,
                &message,
                &format!("{e:?} json={json}"),
            );
        }
    }
}

/// Task 036.02: `disconnect` without the Agent falls back to the Helper; its failures map like
/// `status`'s (`NotRunning` and `Closed` → exit 4, the rest → exit 1).
#[test]
fn disconnect_helper_fallback_failures() {
    for (e, code, kind, message) in helper_failure_rows() {
        for json in [false, true] {
            let helper = FakeHelper::stopping(Err(e));
            let p = exec(
                &Command::Disconnect,
                &helper,
                &FakeAgent::answering(Err(AgentFailure::NotRunning)),
                &NEVER,
                json,
            );
            assert_eq!(helper.calls.load(Ordering::SeqCst), 1, "{e:?}");
            assert_failure(
                &p,
                json,
                code,
                kind,
                &message,
                &format!("{e:?} json={json}"),
            );
        }
    }
}

/// T-C11, T-C2 (unit), T-C8: connect outcomes.
#[test]
fn connect_outcomes() {
    let helper = FakeHelper::with(Ok(TunnelState::Idle {}));
    let ok = ControlReply::Connected {
        profile_id: id(P1),
        name: name("Work"),
        ip: "10.0.0.2".parse().unwrap(),
        already: false,
    };
    let agent = FakeAgent::answering(Ok(ok));
    let p = exec(&connect(Some("work")), &helper, &agent, &NEVER, false);
    assert_eq!(
        (p.code, p.stdout.as_str()),
        (0, "Connected to Work (10.0.0.2)\n")
    );
    assert_eq!(
        *agent.seen.lock().unwrap(),
        [ControlRequest::Connect {
            profile: Target::Name(name("work"))
        }]
    );
    let already = ControlReply::Connected {
        profile_id: id(P1),
        name: name("Work"),
        ip: "10.0.0.2".parse().unwrap(),
        already: true,
    };
    let agent = FakeAgent::answering(Ok(already));
    let p = exec(&connect(None), &helper, &agent, &NEVER, false);
    assert_eq!(
        (p.code, p.stdout.as_str()),
        (0, "Already connected to Work (10.0.0.2)\n")
    );
    assert_eq!(
        *agent.seen.lock().unwrap(),
        [ControlRequest::Connect {
            profile: Target::Default
        }]
    );
    let p = exec(&connect(None), &helper, &agent, &NEVER, true);
    let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
    assert_eq!(v["already_connected"], true);
    assert_eq!(v["profile"], "Work");
    assert_eq!(v["ip"], "10.0.0.2");
}

/// T-C12, refusals: exit 1 with each message; `HelperDown` → 4.
#[test]
fn connect_failures() {
    let helper = FakeHelper::with(Ok(TunnelState::Idle {}));
    let rows: Vec<(Option<&str>, ControlReply, u8, &str)> = vec![
        (
            Some("work"),
            ControlReply::Failed {
                reason: ReasonText::lossy("Error: authentication failed"),
            },
            1,
            "ocui: Error: authentication failed\n",
        ),
        (
            None,
            ControlReply::Refused {
                refusal: CliRefusal::NoDefaultProfile,
                name: None,
            },
            1,
            "ocui: no default Profile\n",
        ),
        (
            Some("nope"),
            ControlReply::Refused {
                refusal: CliRefusal::NoSuchProfile,
                name: None,
            },
            1,
            "ocui: no Profile named \"nope\"\n",
        ),
        (
            Some("work"),
            ControlReply::Refused {
                refusal: CliRefusal::AlreadyConnecting,
                name: None,
            },
            1,
            "ocui: already connecting\n",
        ),
        (
            Some("work"),
            ControlReply::Refused {
                refusal: CliRefusal::ConnectedToOther,
                name: Some(name("Home")),
            },
            1,
            "ocui: \"Home\" is connected; disconnect first\n",
        ),
        (
            Some("work"),
            ControlReply::HelperDown {},
            4,
            "ocui: the Helper is not running\n",
        ),
        (
            Some("work"),
            ControlReply::NotConnected {},
            1,
            "ocui: the app sent an unexpected reply\n",
        ),
    ];
    for (n, reply, code, err) in rows {
        let agent = FakeAgent::answering(Ok(reply));
        let p = exec(&connect(n), &helper, &agent, &NEVER, false);
        assert_eq!(
            (p.code, p.stderr.as_str(), p.stdout.as_str()),
            (code, err, "")
        );
    }
}

/// T-C5: the deadline passes first → exit 1 `timed out`.
#[test]
fn connect_times_out() {
    let helper = FakeHelper::with(Ok(TunnelState::Idle {}));
    let agent = FakeAgent::silent();
    let p = exec(
        &connect(Some("work")),
        &helper,
        &agent,
        &FakeClock { fires: true },
        false,
    );
    assert_eq!((p.code, p.stderr.as_str()), (1, "ocui: timed out\n"));
    let p = exec(
        &connect(Some("work")),
        &helper,
        &agent,
        &FakeClock { fires: true },
        true,
    );
    let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
    assert_eq!(v["error"], "timed_out");
}

/// F2 table (T-A1, T-A2, T-A7..T-A12 at the `run` level): each Agent failure's exit status for
/// `connect` and `list`, and whether `disconnect` falls back to the Helper (only `NotRunning`).
#[test]
fn agent_failure_table() {
    let rows: [(AgentFailure, u8, &str, bool); 8] = [
        (AgentFailure::HomeUnusable, 1, "home_unusable", false),
        (AgentFailure::PathTooLong, 1, "socket_path_too_long", false),
        (AgentFailure::NotRunning, 3, "agent_not_running", true),
        (
            AgentFailure::SocketInvalid,
            1,
            "agent_socket_invalid",
            false,
        ),
        (AgentFailure::Unreachable, 1, "agent_unreachable", false),
        (AgentFailure::PeerRejected, 1, "agent_peer_rejected", false),
        (AgentFailure::BadReply, 1, "bad_reply", false),
        (AgentFailure::Closed, 1, "failed", false),
    ];
    for (failure, code, kind, fallback) in rows {
        for command in [connect(Some("work")), Command::List] {
            let helper = FakeHelper::with(Ok(TunnelState::Idle {}));
            let agent = FakeAgent::answering(Err(failure));
            let p = exec(&command, &helper, &agent, &NEVER, true);
            assert_eq!(p.code, code, "{failure:?} {command:?}");
            let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
            assert_eq!(v["error"], kind, "{failure:?}");
            assert_eq!(helper.calls.load(Ordering::SeqCst), 0);
        }
        let helper = FakeHelper::stopping(Ok(HelperStop::Disconnected));
        let agent = FakeAgent::answering(Err(failure));
        let p = exec(&Command::Disconnect, &helper, &agent, &NEVER, false);
        assert_eq!(
            helper.calls.load(Ordering::SeqCst),
            usize::from(fallback),
            "{failure:?}"
        );
        if fallback {
            assert_eq!((p.code, p.stdout.as_str()), (0, "Disconnected\n"));
        } else {
            assert_eq!(p.code, 1, "{failure:?}");
        }
    }
}

/// T-A2: without the Helper every command exits 4.
#[test]
fn no_helper_is_exit_4() {
    let down = FakeHelper::with(Err(ClientError::NotRunning));
    let p = exec(&Command::Status, &down, &FakeAgent::silent(), &NEVER, false);
    assert_eq!(p.code, 4);
    let down = FakeHelper::stopping(Err(ClientError::NotRunning));
    let p = exec(
        &Command::Disconnect,
        &down,
        &FakeAgent::answering(Err(AgentFailure::NotRunning)),
        &NEVER,
        false,
    );
    assert_eq!(p.code, 4);
    let up = FakeHelper::with(Ok(TunnelState::Idle {}));
    let p = exec(
        &connect(Some("work")),
        &up,
        &FakeAgent::answering(Ok(ControlReply::HelperDown {})),
        &NEVER,
        false,
    );
    assert_eq!(p.code, 4);
    let p = exec(
        &Command::List,
        &up,
        &FakeAgent::answering(Ok(profiles(HelperLink::Down))),
        &NEVER,
        false,
    );
    assert_eq!((p.code, p.stdout.as_str()), (4, ""));
    let p = exec(
        &Command::Disconnect,
        &up,
        &FakeAgent::answering(Ok(ControlReply::HelperDown {})),
        &NEVER,
        false,
    );
    assert_eq!(p.code, 4);
}

/// T-L2, T-L3: `list` text, JSON, and `Starting` lists.
#[test]
fn list_outputs() {
    let helper = FakeHelper::with(Ok(TunnelState::Idle {}));
    let agent = FakeAgent::answering(Ok(profiles(HelperLink::Starting)));
    let p = exec(&Command::List, &helper, &agent, &NEVER, false);
    assert_eq!(
        (p.code, p.stdout.as_str()),
        (0, "  Home  home.example.net\n★ Work  vpn.example.com\n")
    );
    let p = exec(&Command::List, &helper, &agent, &NEVER, true);
    let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
    assert_eq!(v["ok"], true);
    let first = v["profiles"][1].as_object().unwrap();
    let keys: BTreeSet<&str> = first.keys().map(String::as_str).collect();
    assert_eq!(keys, ["default", "host", "id", "name"].into());
    assert_eq!(first["default"], true);
    let p = exec(
        &Command::List,
        &helper,
        &FakeAgent::silent(),
        &FakeClock { fires: true },
        false,
    );
    assert_eq!(p.code, 1);
}

/// T-D6 and the Agent path of `disconnect`.
#[test]
fn disconnect_outcomes() {
    let agent_rows: Vec<(ControlReply, u8, &str)> = vec![
        (
            ControlReply::Disconnected {
                what: StopKind::Disconnect,
            },
            0,
            "Disconnected\n",
        ),
        (
            ControlReply::Disconnected {
                what: StopKind::ReconnectCancelled,
            },
            0,
            "Reconnect cancelled\n",
        ),
        (
            ControlReply::Disconnected {
                what: StopKind::ConnectCancelled,
            },
            0,
            "Connect cancelled\n",
        ),
        (ControlReply::NotConnected {}, 0, "Not connected\n"),
        (
            ControlReply::Refused {
                refusal: CliRefusal::Busy,
                name: None,
            },
            1,
            "",
        ),
    ];
    for (reply, code, out) in agent_rows {
        let helper = FakeHelper::stopping(Ok(HelperStop::Disconnected));
        let p = exec(
            &Command::Disconnect,
            &helper,
            &FakeAgent::answering(Ok(reply)),
            &NEVER,
            false,
        );
        assert_eq!((p.code, p.stdout.as_str()), (code, out));
        assert_eq!(helper.calls.load(Ordering::SeqCst), 0);
    }
    let rows: Vec<(Result<HelperStop, ClientError>, u8, &str, &str)> = vec![
        (Ok(HelperStop::Disconnected), 0, "disconnected", "helper"),
        (Ok(HelperStop::NotConnected), 0, "not_connected", "helper"),
    ];
    for (stop, code, result, via) in rows {
        let helper = FakeHelper::stopping(stop);
        let p = exec(
            &Command::Disconnect,
            &helper,
            &FakeAgent::answering(Err(AgentFailure::NotRunning)),
            &NEVER,
            true,
        );
        assert_eq!(p.code, code);
        let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
        assert_eq!(
            (v["result"].as_str(), v["via"].as_str()),
            (Some(result), Some(via))
        );
    }
    let helper = FakeHelper::stopping(Err(ClientError::TimedOut));
    let p = exec(
        &Command::Disconnect,
        &helper,
        &FakeAgent::answering(Err(AgentFailure::NotRunning)),
        &NEVER,
        false,
    );
    assert_eq!(p.code, 1);
    let p = exec(
        &Command::Disconnect,
        &FakeHelper::stopping(Ok(HelperStop::Disconnected)),
        &FakeAgent::silent(),
        &FakeClock { fires: true },
        false,
    );
    assert_eq!((p.code, p.stderr.as_str()), (1, "ocui: timed out\n"));
}

/// Task 037: `ocui` never sends `Activate`; an `Activated {}` reply to `list`, `connect` or
/// `disconnect` is an unexpected reply (exit 1, `bad_reply`), and the Helper is not asked.
#[test]
fn activated_reply_is_unexpected() {
    for command in [Command::List, connect(Some("work")), Command::Disconnect] {
        let helper = FakeHelper::stopping(Ok(HelperStop::Disconnected));
        let agent = FakeAgent::answering(Ok(ControlReply::Activated {}));
        let p = exec(&command, &helper, &agent, &NEVER, false);
        assert_eq!(
            (p.code, p.stderr.as_str(), p.stdout.as_str()),
            (1, "ocui: the app sent an unexpected reply\n", ""),
            "{command:?}"
        );
        assert_eq!(helper.calls.load(Ordering::SeqCst), 0, "{command:?}");
        let p = exec(&command, &helper, &agent, &NEVER, true);
        let v: serde_json::Value = serde_json::from_str(&p.stdout).unwrap();
        assert_eq!(v["error"], "bad_reply", "{command:?}: {}", p.stdout);
        for seen in agent.seen.lock().unwrap().iter() {
            assert!(
                !matches!(seen, ControlRequest::Activate { .. }),
                "{command:?} sent {seen:?}"
            );
        }
    }
}
