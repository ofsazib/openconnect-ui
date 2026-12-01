//! The code dialog's `ProvideOtp`, run on the tokio runtime (task 018).
//!
//! [`otp_task`] encodes the whole `ProvideOtp { code }` frame (in a zeroizing buffer) **before**
//! the Helper connection is opened, sends it as one command and sends [`UiMsg::OtpSent`] exactly once:
//! through [`OtpResult::send`], or on drop (the task panicked or was dropped) as `Failed`. Reply
//! outcomes (closed table):
//!
//! | reply | outcome |
//! | --- | --- |
//! | `Connecting` | `Sent` |
//! | `Refused{NotAwaitingOtp}` | `NotAwaiting` |
//! | any other reply, any `ClientError`, an encode error | `Failed` |
//!
//! The code lives in the `OtpCode`, the `Request` and the frame buffer, each dropped (zeroized)
//! when the task returns; the log line carries the outcome kind only.

use std::sync::Arc;

use crate::runtime::link::HelperEndpoint;
use ocui_core::ipc::{OtpCode, Reply, Request, TunnelError, encode_zeroizing};
use ocui_core::otp_prompt::OtpOutcome;

use super::helper_client::{self, ClientError};
use super::{UiMsg, UiSink};

/// The outcome of a `ProvideOtp` reply (closed table in the module docs).
#[must_use]
pub const fn outcome_of(reply: &Result<Reply, ClientError>) -> OtpOutcome {
    match reply {
        Ok(Reply::Connecting { .. }) => OtpOutcome::Sent,
        Ok(Reply::Refused {
            error: TunnelError::NotAwaitingOtp,
        }) => OtpOutcome::NotAwaiting,
        _ => OtpOutcome::Failed,
    }
}

/// The one result of a `ProvideOtp`: [`OtpResult::send`] sends it; dropping it unsent sends
/// `OtpSent(Failed)`.
pub struct OtpResult {
    sink: Arc<dyn UiSink>,
    sent: bool,
}

impl OtpResult {
    /// The result, sent to `sink`.
    #[must_use]
    pub fn new(sink: Arc<dyn UiSink>) -> Self {
        Self { sink, sent: false }
    }

    /// Sends `outcome`.
    pub fn send(mut self, outcome: OtpOutcome) {
        self.sent = true;
        let _ = self.sink.send(UiMsg::OtpSent(outcome));
    }
}

impl Drop for OtpResult {
    fn drop(&mut self) {
        if !self.sent {
            let _ = self.sink.send(UiMsg::OtpSent(OtpOutcome::Failed));
        }
    }
}

/// Sends `ProvideOtp { code }` and reports its outcome through `result`.
pub async fn otp_task(helper: HelperEndpoint, code: OtpCode, result: OtpResult) {
    let request = Request::ProvideOtp { code };
    let frame = encode_zeroizing(&request);
    drop(request);
    let outcome = match frame {
        Ok(frame) => outcome_of(&helper_client::command_frame(&helper, &frame).await),
        Err(_) => OtpOutcome::Failed,
    };
    tracing::info!(event = "otp_outcome", outcome = outcome.kind());
    result.send(outcome);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ocui_core::ipc::{IpcError, TunnelState};
    use ocui_core::profile::ProfileId;

    use super::*;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<UiMsg>>);

    impl UiSink for Recorder {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().unwrap().push(msg);
            true
        }
    }

    /// The reply table (closed).
    #[test]
    fn outcome_table() {
        let id = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap();
        let rows = [
            (Ok(Reply::Connecting { profile_id: id }), OtpOutcome::Sent),
            (
                Ok(Reply::Refused {
                    error: TunnelError::NotAwaitingOtp,
                }),
                OtpOutcome::NotAwaiting,
            ),
            (
                Ok(Reply::Refused {
                    error: TunnelError::NotConnected,
                }),
                OtpOutcome::Failed,
            ),
            (
                Ok(Reply::Status {
                    state: TunnelState::Idle {},
                    kill_switch: ocui_core::killswitch::KillSwitchStatus::Inactive,
                }),
                OtpOutcome::Failed,
            ),
            (
                Ok(Reply::Error {
                    code: IpcError::Malformed,
                }),
                OtpOutcome::Failed,
            ),
            (Err(ClientError::NotRunning), OtpOutcome::Failed),
            (Err(ClientError::TimedOut), OtpOutcome::Failed),
        ];
        for (reply, want) in rows {
            assert_eq!(outcome_of(&reply), want, "{reply:?}");
        }
    }

    /// The result is sent exactly once, `Failed` on drop.
    #[test]
    fn result_sent_once() {
        let sink = Arc::new(Recorder::default());
        OtpResult::new(sink.clone()).send(OtpOutcome::Sent);
        drop(OtpResult::new(sink.clone()));
        assert_eq!(
            *sink.0.lock().unwrap(),
            [
                UiMsg::OtpSent(OtpOutcome::Sent),
                UiMsg::OtpSent(OtpOutcome::Failed)
            ]
        );
    }
}
