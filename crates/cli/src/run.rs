//! `ocui`'s commands over its two ports and a clock (task 036), OS-neutral: [`run`] returns a
//! [`Success`] or a [`CliError`], which [`crate::output`] prints.
//!
//! - `status`: Helper `Status` (its failure: `NotRunning` or `Closed` → exit 4, any other →
//!   exit 1), then the Agent's `List` within 5 s for the Profile's name (any Agent failure: the
//!   id is shown).
//! - `list`: the Agent's `List` within 5 s; its Helper link `Down` → exit 4.
//! - `connect`: the Agent's `Connect` within `--timeout`; the deadline passing → `timed out`
//!   (the connection closes; the Agent's connect goes on).
//! - `disconnect`: the Agent's `Disconnect` within 30 s; only `NotRunning` (no socket file, or
//!   a stale one) falls back to the Helper's `Disconnect`.
//!
//! Agent failures map by this closed table: `NotRunning` → exit 3 (`agent_not_running`);
//! `HomeUnusable`, `PathTooLong`, `SocketInvalid`, `Unreachable`, `PeerRejected`, `BadReply`,
//! `Closed` → exit 1 with their own kind.

use std::future::Future;
use std::net::IpAddr;
use std::time::Duration;

use agent::runtime::helper_client::ClientError;
use ocui_core::control::{
    CliRefusal, ControlName, ControlReply, ControlRequest, HelperLink, ListedProfile, StopKind,
};
use ocui_core::ipc::TunnelState;
use ocui_core::profile::ProfileId;

use crate::app_link::{AgentFailure, AgentPort};
use crate::args::Command;
use crate::helper::{HelperPort, HelperStop};

/// How long `list` and `status`'s name lookup wait for the Agent.
pub const LIST_DEADLINE: Duration = Duration::from_secs(5);

/// How long `disconnect` waits for the Agent.
pub const DISCONNECT_DEADLINE: Duration = Duration::from_secs(30);

/// Time, injected (tests use a fake).
pub trait Clock: Send + Sync {
    /// Waits `d`.
    fn sleep(&self, d: Duration) -> impl Future<Output = ()> + Send;
    /// The Unix time in seconds.
    fn wall_now(&self) -> u64;
}

/// The real clock.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    async fn sleep(&self, d: Duration) {
        tokio::time::sleep(d).await;
    }

    fn wall_now(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}

/// What a command printed on success (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Success {
    /// `status`.
    Status {
        /// The Tunnel's state.
        state: TunnelState,
        /// Its Profile's name, when the Agent named it.
        name: Option<ControlName>,
        /// The wall time the uptime counts to.
        now: u64,
    },
    /// `list`.
    List(Vec<ListedProfile>),
    /// `connect`.
    Connected {
        /// The Profile.
        profile_id: ProfileId,
        /// Its name.
        name: ControlName,
        /// The address.
        ip: IpAddr,
        /// It was connected before.
        already: bool,
    },
    /// `disconnect`.
    Disconnected {
        /// What stopped (`None`: nothing was connected).
        what: Option<StopKind>,
        /// `true` through the Agent, `false` through the Helper.
        via_agent: bool,
    },
}

/// Why a command failed: its kind (closed list in `output`), message and exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    /// The JSON `error` kind.
    pub kind: &'static str,
    /// The message.
    pub message: String,
    /// The exit status.
    pub code: u8,
}

impl CliError {
    fn failed(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            code: 1,
        }
    }

    fn helper_down() -> Self {
        Self {
            kind: "helper_not_running",
            message: "the Helper is not running".to_owned(),
            code: 4,
        }
    }

    fn timed_out() -> Self {
        Self::failed("timed_out", "timed out")
    }
}

/// An Agent failure's error (module docs' table).
fn agent_error(f: AgentFailure) -> CliError {
    match f {
        AgentFailure::NotRunning => CliError {
            kind: "agent_not_running",
            message: "the OpenConnect UI app is not running".to_owned(),
            code: 3,
        },
        AgentFailure::HomeUnusable => {
            CliError::failed("home_unusable", "HOME is not set to an absolute path")
        }
        AgentFailure::PathTooLong => CliError::failed(
            "socket_path_too_long",
            "the app's control socket path is too long; use the menu",
        ),
        AgentFailure::SocketInvalid => CliError::failed(
            "agent_socket_invalid",
            "the app's control socket path is not a socket",
        ),
        AgentFailure::Unreachable => CliError::failed("agent_unreachable", "cannot reach the app"),
        AgentFailure::PeerRejected => CliError::failed(
            "agent_peer_rejected",
            "the app's control socket belongs to another user",
        ),
        AgentFailure::BadReply => CliError::failed("bad_reply", "the app sent a malformed reply"),
        AgentFailure::Closed => CliError::failed("failed", "the app closed the connection"),
    }
}

/// A Helper failure's error (closed list): `NotRunning` (no Helper answered) and `Closed` (the
/// connection ended with no reply; in `ocui`'s one-shot exchange only a Helper that exits or
/// shuts down does that, so a live Helper ending it would also read as exit 4; task 036.02) →
/// exit 4; `Io`, `TimedOut`, `Refused`, `BadReply` → exit 1.
fn helper_error(e: ClientError) -> CliError {
    match e {
        ClientError::NotRunning | ClientError::Closed => CliError::helper_down(),
        ClientError::Io(_)
        | ClientError::TimedOut
        | ClientError::Refused(_)
        | ClientError::BadReply => CliError::failed("failed", e.to_string()),
    }
}

fn bad_reply() -> CliError {
    CliError::failed("bad_reply", "the app sent an unexpected reply")
}

/// The refusal's error (closed list).
fn refused(
    refusal: CliRefusal,
    name: Option<&ControlName>,
    asked: Option<&ControlName>,
) -> CliError {
    match refusal {
        CliRefusal::NoDefaultProfile => {
            CliError::failed("no_default_profile", "no default Profile")
        }
        CliRefusal::NoSuchProfile => CliError::failed(
            "no_such_profile",
            asked.map_or_else(
                || "no such Profile".to_owned(),
                |n| format!("no Profile named \"{}\"", n.as_str()),
            ),
        ),
        CliRefusal::AlreadyConnecting => {
            CliError::failed("already_connecting", "already connecting")
        }
        CliRefusal::ConnectedToOther => CliError::failed(
            "connected_to_other",
            name.map_or_else(
                || "another Profile is connected; disconnect first".to_owned(),
                |n| format!("\"{}\" is connected; disconnect first", n.as_str()),
            ),
        ),
        CliRefusal::Busy => CliError::failed(
            "busy",
            "the app is busy (a prompt is open or a command is in progress)",
        ),
        CliRefusal::AgentStarting => {
            CliError::failed("agent_starting", "the app is starting; try again")
        }
        CliRefusal::Quitting => CliError::failed("quitting", "the app is quitting"),
    }
}

/// `fut` within `d` by `clock`; `None` when the deadline passed first.
async fn within<C: Clock, T>(clock: &C, d: Duration, fut: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        out = fut => Some(out),
        () = clock.sleep(d) => None,
    }
}

/// Runs `command` (module docs).
///
/// # Errors
/// The command's [`CliError`].
pub async fn run<H: HelperPort, A: AgentPort, C: Clock>(
    command: &Command,
    helper: &H,
    agent: &A,
    clock: &C,
) -> Result<Success, CliError> {
    match command {
        Command::Status => status(helper, agent, clock).await,
        Command::List => list(agent, clock).await,
        Command::Connect { name, timeout } => {
            connect(
                name.as_ref(),
                Duration::from_secs(u64::from(*timeout)),
                agent,
                clock,
            )
            .await
        }
        Command::Disconnect => disconnect(helper, agent, clock).await,
    }
}

async fn status<H: HelperPort, A: AgentPort, C: Clock>(
    helper: &H,
    agent: &A,
    clock: &C,
) -> Result<Success, CliError> {
    let state = helper.status().await.map_err(helper_error)?;
    let id = match &state {
        TunnelState::Connecting { profile_id }
        | TunnelState::AwaitingOtp { profile_id }
        | TunnelState::Connected { profile_id, .. }
        | TunnelState::Exited { profile_id, .. }
        | TunnelState::Suspended { profile_id, .. } => Some(*profile_id),
        TunnelState::Idle {} | TunnelState::Disconnecting {} => None,
    };
    let name = match id {
        None => None,
        Some(id) => {
            match within(clock, LIST_DEADLINE, agent.request(ControlRequest::List {})).await {
                Some(Ok(ControlReply::Profiles { profiles, .. })) => {
                    profiles.into_iter().find(|p| p.id == id).map(|p| p.name)
                }
                _ => None,
            }
        }
    };
    Ok(Success::Status {
        state,
        name,
        now: clock.wall_now(),
    })
}

async fn list<A: AgentPort, C: Clock>(agent: &A, clock: &C) -> Result<Success, CliError> {
    match within(clock, LIST_DEADLINE, agent.request(ControlRequest::List {})).await {
        None => Err(CliError::timed_out()),
        Some(Err(f)) => Err(agent_error(f)),
        Some(Ok(ControlReply::Profiles {
            helper: HelperLink::Down,
            ..
        })) => Err(CliError::helper_down()),
        Some(Ok(ControlReply::Profiles { profiles, .. })) => Ok(Success::List(profiles)),
        Some(Ok(_)) => Err(bad_reply()),
    }
}

async fn connect<A: AgentPort, C: Clock>(
    name: Option<&ControlName>,
    timeout: Duration,
    agent: &A,
    clock: &C,
) -> Result<Success, CliError> {
    let request = ControlRequest::Connect {
        profile: Command::target(name),
    };
    match within(clock, timeout, agent.request(request)).await {
        None => Err(CliError::timed_out()),
        Some(Err(f)) => Err(agent_error(f)),
        Some(Ok(ControlReply::Connected {
            profile_id,
            name,
            ip,
            already,
        })) => Ok(Success::Connected {
            profile_id,
            name,
            ip,
            already,
        }),
        Some(Ok(ControlReply::Failed { reason })) => {
            Err(CliError::failed("failed", reason.as_str()))
        }
        Some(Ok(ControlReply::Refused {
            refusal,
            name: other,
        })) => Err(refused(refusal, other.as_ref(), name)),
        Some(Ok(ControlReply::HelperDown {})) => Err(CliError::helper_down()),
        Some(Ok(_)) => Err(bad_reply()),
    }
}

async fn disconnect<H: HelperPort, A: AgentPort, C: Clock>(
    helper: &H,
    agent: &A,
    clock: &C,
) -> Result<Success, CliError> {
    match within(
        clock,
        DISCONNECT_DEADLINE,
        agent.request(ControlRequest::Disconnect {}),
    )
    .await
    {
        None => Err(CliError::timed_out()),
        Some(Err(AgentFailure::NotRunning)) => match helper.disconnect().await {
            Ok(HelperStop::Disconnected) => Ok(Success::Disconnected {
                what: Some(StopKind::Disconnect),
                via_agent: false,
            }),
            Ok(HelperStop::NotConnected) => Ok(Success::Disconnected {
                what: None,
                via_agent: false,
            }),
            Err(e) => Err(helper_error(e)),
        },
        Some(Err(f)) => Err(agent_error(f)),
        Some(Ok(ControlReply::Disconnected { what })) => Ok(Success::Disconnected {
            what: Some(what),
            via_agent: true,
        }),
        Some(Ok(ControlReply::NotConnected {})) => Ok(Success::Disconnected {
            what: None,
            via_agent: true,
        }),
        Some(Ok(ControlReply::HelperDown {})) => Err(CliError::helper_down()),
        Some(Ok(ControlReply::Refused { refusal, name })) => {
            Err(refused(refusal, name.as_ref(), None))
        }
        Some(Ok(_)) => Err(bad_reply()),
    }
}
