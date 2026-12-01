//! What `ocui` prints and its exit status (task 036). Text: the command's lines on stdout, an
//! error as `ocui: <message>` on stderr. `--json`: one object on stdout, success
//! `{"ok":true,…}` or failure `{"ok":false,"error":<kind>,"message":<text>}`, nothing on stderr.
//! Every printed name comes from a [`ControlName`] (no control character); every other text is
//! made here or by `ocui_core`'s fixed texts.

use std::time::Duration;

use ocui_core::control::{ControlName, StopKind};
use ocui_core::ipc::TunnelState;
use ocui_core::profile::ProfileId;
use ocui_core::ui_model::{reason_text, uptime_text};
use serde_json::{Value, json};

use crate::run::{CliError, Success};

/// What to print and the exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed {
    /// The exit status.
    pub code: u8,
    /// stdout.
    pub stdout: String,
    /// stderr.
    pub stderr: String,
}

/// The JSON `state` name of each Tunnel state (closed list).
const fn state_name(state: &TunnelState) -> &'static str {
    match state {
        TunnelState::Idle {} => "Idle",
        TunnelState::Connecting { .. } => "Connecting",
        TunnelState::AwaitingOtp { .. } => "AwaitingOtp",
        TunnelState::Connected { .. } => "Connected",
        TunnelState::Disconnecting {} => "Disconnecting",
        TunnelState::Exited { .. } => "Exited",
        TunnelState::Suspended { .. } => "Suspended",
    }
}

fn shown(id: ProfileId, name: Option<&ControlName>) -> String {
    name.map_or_else(|| id.to_string(), |n| n.as_str().to_owned())
}

fn status_text(state: &TunnelState, name: Option<&ControlName>, now: u64) -> String {
    match state {
        TunnelState::Idle {} => "Idle".to_owned(),
        TunnelState::Disconnecting {} => "Disconnecting".to_owned(),
        TunnelState::Connecting { profile_id } => {
            format!("Connecting · {}", shown(*profile_id, name))
        }
        TunnelState::AwaitingOtp { profile_id } => {
            format!("Waiting for code · {}", shown(*profile_id, name))
        }
        TunnelState::Connected {
            profile_id,
            ip,
            since,
        } => format!(
            "Connected · {} · {ip} · {}",
            shown(*profile_id, name),
            uptime_text(Duration::from_secs(now.saturating_sub(*since)))
        ),
        TunnelState::Exited {
            profile_id, reason, ..
        } => format!(
            "Exited · {} · {}",
            shown(*profile_id, name),
            reason_text(reason)
        ),
        TunnelState::Suspended { profile_id, .. } => {
            format!("Suspended · {}", shown(*profile_id, name))
        }
    }
}

fn status_json(state: &TunnelState, name: Option<&ControlName>, now: u64) -> Value {
    let (id, ip, uptime, reason) = match state {
        TunnelState::Idle {} | TunnelState::Disconnecting {} => (None, None, None, None),
        TunnelState::Connecting { profile_id }
        | TunnelState::AwaitingOtp { profile_id }
        | TunnelState::Suspended { profile_id, .. } => (Some(*profile_id), None, None, None),
        TunnelState::Connected {
            profile_id,
            ip,
            since,
        } => (
            Some(*profile_id),
            Some(ip.to_string()),
            Some(now.saturating_sub(*since)),
            None,
        ),
        TunnelState::Exited {
            profile_id, reason, ..
        } => (Some(*profile_id), None, None, Some(reason_text(reason))),
    };
    json!({
        "ok": true,
        "state": state_name(state),
        "profile_id": id.map(|i| i.to_string()),
        "profile": name.map(ControlName::as_str),
        "ip": ip,
        "uptime_secs": uptime,
        "reason": reason,
    })
}

const fn stop_result(what: Option<StopKind>) -> &'static str {
    match what {
        None => "not_connected",
        Some(StopKind::Disconnect) => "disconnected",
        Some(StopKind::ReconnectCancelled) => "reconnect_cancelled",
        Some(StopKind::ConnectCancelled) => "connect_cancelled",
    }
}

const fn stop_text(what: Option<StopKind>) -> &'static str {
    match what {
        None => "Not connected",
        Some(StopKind::Disconnect) => "Disconnected",
        Some(StopKind::ReconnectCancelled) => "Reconnect cancelled",
        Some(StopKind::ConnectCancelled) => "Connect cancelled",
    }
}

/// The success's text and JSON.
fn success(s: &Success) -> (String, Value) {
    match s {
        Success::Status { state, name, now } => (
            status_text(state, name.as_ref(), *now),
            status_json(state, name.as_ref(), *now),
        ),
        Success::List(profiles) => {
            let text = profiles
                .iter()
                .map(|p| {
                    let mark = if p.default { "★" } else { " " };
                    format!("{mark} {}  {}", p.name.as_str(), p.host.as_str())
                })
                .collect::<Vec<_>>()
                .join("\n");
            let list: Vec<Value> = profiles
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id.to_string(),
                        "name": p.name.as_str(),
                        "host": p.host.as_str(),
                        "default": p.default,
                    })
                })
                .collect();
            (text, json!({"ok": true, "profiles": list}))
        }
        Success::Connected {
            profile_id,
            name,
            ip,
            already,
        } => {
            let lead = if *already {
                "Already connected to"
            } else {
                "Connected to"
            };
            (
                format!("{lead} {} ({ip})", name.as_str()),
                json!({
                    "ok": true,
                    "profile_id": profile_id.to_string(),
                    "profile": name.as_str(),
                    "ip": ip.to_string(),
                    "already_connected": already,
                }),
            )
        }
        Success::Disconnected { what, via_agent } => (
            stop_text(*what).to_owned(),
            json!({
                "ok": true,
                "result": stop_result(*what),
                "via": if *via_agent { "agent" } else { "helper" },
            }),
        ),
    }
}

/// What to print for `result`.
#[must_use]
pub fn render(result: &Result<Success, CliError>, json_mode: bool) -> Printed {
    match result {
        Ok(s) => {
            let (text, value) = success(s);
            let stdout = if json_mode { value.to_string() } else { text };
            Printed {
                code: 0,
                stdout: if stdout.is_empty() {
                    stdout
                } else {
                    format!("{stdout}\n")
                },
                stderr: String::new(),
            }
        }
        Err(e) if json_mode => Printed {
            code: e.code,
            stdout: format!(
                "{}\n",
                json!({"ok": false, "error": e.kind, "message": e.message})
            ),
            stderr: String::new(),
        },
        Err(e) => Printed {
            code: e.code,
            stdout: String::new(),
            stderr: format!("ocui: {}\n", e.message),
        },
    }
}
