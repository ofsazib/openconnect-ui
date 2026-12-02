//! The Helper check and the Helper ops (task 029), on the runtime.
//!
//! [`check_task`] runs the existing `Hello` + `Ping` exchange ([`helper_client::ping`], within
//! [`helper_client::HANDSHAKE_DEADLINE`]) and sends one [`UiMsg::HelperChecked`]: the Helper's
//! version, or the [`CheckError`] of the failure (closed mapping: `NotRunning` →
//! `NotRunning`; a `Refused(UnsupportedVersion)` → `UnsupportedVersion`; every other
//! [`ClientError`] → `Other`).
//!
//! [`install_task`] runs one op: [`run_op`] on the blocking pool (the administrator prompt and
//! the script), and sends one [`UiMsg::HelperOpDone`]. It sends the Helper nothing: a `Remove`
//! leaves the kill switch to the uninstall script, which flushes its pf anchor and releases its
//! token only after the job is booted out (`helper-install.sh` `release_kill_switch`), so a
//! Remove that ends `Cancelled`, `Refused` or `Failed` before the script ran leaves the kill
//! switch as it was (task 029 round 2, sec F1). An `Uninstall` (task 029.01) runs the same
//! script; the controller sends the user `Disconnect` before it, not this task. It logs the op,
//! the outcome kind and,
//! for a failure, the code or the refusal kind; never `osascript`'s stderr.

use std::sync::Arc;

use ocui_core::helper_setup::{CheckError, HelperInstaller, HelperOp, InstallOutcome, run_op};
use ocui_core::ipc::{IpcError, Version};

use super::helper_client::{self, ClientError, HANDSHAKE_DEADLINE};
use super::link::HelperEndpoint;
use super::{UiMsg, UiSink, spawn_blocking_traced};

/// The core's view of a check failure (module docs).
#[must_use]
pub const fn check_error(e: ClientError) -> CheckError {
    match e {
        ClientError::NotRunning => CheckError::NotRunning,
        ClientError::Refused(IpcError::UnsupportedVersion) => CheckError::UnsupportedVersion,
        ClientError::Refused(_)
        | ClientError::Io(_)
        | ClientError::TimedOut
        | ClientError::Closed
        | ClientError::BadReply => CheckError::Other,
    }
}

/// Checks the Helper and sends [`UiMsg::HelperChecked`].
pub async fn check_task(helper: HelperEndpoint, sink: Arc<dyn UiSink>) {
    let result: Result<Version, CheckError> = helper_client::ping(&helper, HANDSHAKE_DEADLINE)
        .await
        .map_err(check_error);
    let kind = match &result {
        Ok(_) => "answered",
        Err(CheckError::NotRunning) => "not_running",
        Err(CheckError::UnsupportedVersion) => "unsupported_version",
        Err(CheckError::Other) => "other",
    };
    tracing::info!(event = "helper_check", result = kind);
    let _ = sink.send(UiMsg::HelperChecked(result));
}

/// Runs `op` and sends [`UiMsg::HelperOpDone`] (module docs).
pub async fn install_task(
    installer: Arc<dyn HelperInstaller>,
    op: HelperOp,
    sink: Arc<dyn UiSink>,
) {
    let outcome = spawn_blocking_traced(move || run_op(installer.as_ref(), op))
        .await
        .unwrap_or(InstallOutcome::Failed(ocui_core::helper_setup::FailCode(
            -1,
        )));
    match outcome {
        InstallOutcome::Failed(code) => {
            tracing::warn!(
                event = "helper_op",
                op = op.kind(),
                outcome = "failed",
                code = code.0
            );
        }
        InstallOutcome::Refused(r) => {
            tracing::warn!(
                event = "helper_op",
                op = op.kind(),
                outcome = "refused",
                reason = r.kind()
            );
        }
        InstallOutcome::Done | InstallOutcome::Cancelled => {
            tracing::info!(
                event = "helper_op",
                op = op.kind(),
                outcome = outcome.kind()
            );
        }
    }
    let _ = sink.send(UiMsg::HelperOpDone(op, outcome));
}
