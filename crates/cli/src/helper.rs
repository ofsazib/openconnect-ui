//! `ocui`'s Helper port (task 036): `Status` and `Disconnect`, nothing else. The production
//! port is [`XpcHelper`]: the Agent library's [`HelperEndpoint`] (the Helper's XPC Mach
//! service, ADR 0014) and its one-shot `helper_client::command`; the requests it sends are the
//! closed list [`helper_request`] builds.

use std::future::Future;

use agent::runtime::helper_client::{self, ClientError};
use agent::runtime::link::HelperEndpoint;
use ocui_core::ipc::{Reply, Request, TunnelError, TunnelState};

/// The Helper commands `ocui` sends (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperOp {
    /// `Status {}`.
    Status,
    /// `Disconnect {}`.
    Disconnect,
}

/// The request of `op` (the only requests `ocui` builds for the Helper).
#[must_use]
pub const fn helper_request(op: HelperOp) -> Request {
    match op {
        HelperOp::Status => Request::Status {},
        HelperOp::Disconnect => Request::Disconnect {},
    }
}

/// How a Helper `Disconnect` ended (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperStop {
    /// The Tunnel was torn down.
    Disconnected,
    /// No Tunnel ran (`Refused { NotConnected }`).
    NotConnected,
}

/// The two Helper calls `ocui` makes.
pub trait HelperPort: Send + Sync {
    /// The Tunnel's state.
    fn status(&self) -> impl Future<Output = Result<TunnelState, ClientError>> + Send;
    /// Tears the Tunnel down.
    fn disconnect(&self) -> impl Future<Output = Result<HelperStop, ClientError>> + Send;
}

/// The Helper over XPC.
#[derive(Debug, Clone)]
pub struct XpcHelper(pub HelperEndpoint);

/// `Status`'s reply: its state; any other reply → `BadReply`.
fn status_of(reply: Reply) -> Result<TunnelState, ClientError> {
    match reply {
        Reply::Status { state, .. } => Ok(state),
        _ => Err(ClientError::BadReply),
    }
}

/// `Disconnect`'s reply (closed list): `Disconnected` → torn down; `Refused { NotConnected }` →
/// nothing ran; any other reply → `BadReply`.
fn stop_of(reply: &Reply) -> Result<HelperStop, ClientError> {
    match reply {
        Reply::Disconnected { .. } => Ok(HelperStop::Disconnected),
        Reply::Refused {
            error: TunnelError::NotConnected,
        } => Ok(HelperStop::NotConnected),
        _ => Err(ClientError::BadReply),
    }
}

impl HelperPort for XpcHelper {
    async fn status(&self) -> Result<TunnelState, ClientError> {
        status_of(helper_client::command(&self.0, &helper_request(HelperOp::Status)).await?)
    }

    async fn disconnect(&self) -> Result<HelperStop, ClientError> {
        stop_of(&helper_client::command(&self.0, &helper_request(HelperOp::Disconnect)).await?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;
    use ocui_core::ipc::{Teardown, encode};

    /// T-H5: the only frames `ocui` sends the Helper are `Status` and `Disconnect`.
    #[test]
    fn helper_requests_are_status_and_disconnect_only() {
        let frames: Vec<String> = [HelperOp::Status, HelperOp::Disconnect]
            .into_iter()
            .map(|op| {
                let f = encode(&helper_request(op)).unwrap();
                String::from_utf8(f[4..].to_vec()).unwrap()
            })
            .collect();
        assert_eq!(frames, [r#"{"type":"Status"}"#, r#"{"type":"Disconnect"}"#]);
    }

    /// The reply rules of both calls.
    #[test]
    fn reply_rules() {
        assert_eq!(
            status_of(Reply::Status {
                state: TunnelState::Idle {},
                kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
            }),
            Ok(TunnelState::Idle {})
        );
        assert_eq!(status_of(Reply::Kicked {}), Err(ClientError::BadReply));
        assert_eq!(
            stop_of(&Reply::Disconnected {
                how: Teardown::Clean
            }),
            Ok(HelperStop::Disconnected)
        );
        assert_eq!(
            stop_of(&Reply::Refused {
                error: TunnelError::NotConnected
            }),
            Ok(HelperStop::NotConnected)
        );
        assert_eq!(
            stop_of(&Reply::Refused {
                error: TunnelError::Busy
            }),
            Err(ClientError::BadReply)
        );
    }
}
