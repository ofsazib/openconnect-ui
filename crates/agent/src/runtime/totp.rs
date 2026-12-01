//! The automatic answer to a code prompt from a stored TOTP secret (task 019), run on the tokio
//! runtime, off the main thread.
//!
//! [`totp_task`], in this order:
//!
//! 1. `get_totp(profile)` on the blocking pool; an error ends the task with
//!    `Unavailable(error)` (nothing is sent);
//! 2. `plan_answer(clock.unix_millis())`: with less than 3 s left in the period it sleeps until
//!    the next period starts and uses that period's counter;
//! 3. computes the code and drops the secret;
//! 4. checks the attempt's [`LiveToken`]: not live → `Stale`, nothing is encoded or sent;
//! 5. encodes `ProvideOtp { code }` in a zeroizing buffer before the Helper connection opens and sends it;
//!    the reply maps by 018's table (`Connecting` → `Sent`, `Refused{NotAwaitingOtp}` →
//!    `NotAwaiting`, anything else → `SendFailed`).
//!
//! It logs one `totp_answer` line (Profile id, outcome kind, whether it waited) and sends
//! [`UiMsg::TotpDone`] exactly once: through [`TotpResult::send`], or on drop as `SendFailed`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::runtime::link::HelperEndpoint;
use ocui_core::credentials::CredentialStore;
use ocui_core::ipc::{Request, encode_zeroizing};
use ocui_core::otp_auto::{AttemptId, LiveToken, TotpOutcome};
use ocui_core::otp_prompt::OtpOutcome;
use ocui_core::profile::ProfileId;
use ocui_core::totp::{code_at, plan_answer};

use super::otp::outcome_of;
use super::{UiMsg, UiSink, helper_client, spawn_blocking_traced};

/// The wall clock and timer of the automatic answer.
pub trait TotpClock: Send + Sync + 'static {
    /// Milliseconds since the Unix epoch (0 before it).
    fn unix_millis(&self) -> u64;
    /// Waits `d`.
    fn sleep(&self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// The app's clock: `SystemTime::now` and `tokio::time::sleep`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemTotpClock;

impl TotpClock for SystemTotpClock {
    fn unix_millis(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    fn sleep(&self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(tokio::time::sleep(d))
    }
}

/// The one result of an automatic answer: [`TotpResult::send`] sends it; dropping it unsent
/// sends `TotpDone(SendFailed)`.
pub struct TotpResult {
    sink: Arc<dyn UiSink>,
    attempt: AttemptId,
    sent: bool,
}

impl TotpResult {
    /// The result of `attempt`, sent to `sink`.
    #[must_use]
    pub fn new(sink: Arc<dyn UiSink>, attempt: AttemptId) -> Self {
        Self {
            sink,
            attempt,
            sent: false,
        }
    }

    /// Sends `outcome`.
    pub fn send(mut self, outcome: TotpOutcome) {
        self.sent = true;
        let _ = self.sink.send(UiMsg::TotpDone {
            attempt: self.attempt,
            outcome,
        });
    }
}

impl Drop for TotpResult {
    fn drop(&mut self) {
        if !self.sent {
            let _ = self.sink.send(UiMsg::TotpDone {
                attempt: self.attempt,
                outcome: TotpOutcome::SendFailed,
            });
        }
    }
}

/// What one automatic answer needs.
pub struct TotpJob {
    /// The Profile the Helper asks a code for.
    pub profile_id: ProfileId,
    /// The attempt's token (checked right before the code is encoded).
    pub token: LiveToken,
    /// The credential store (read on the blocking pool).
    pub store: Arc<dyn CredentialStore>,
    /// The Helper endpoint.
    pub helper: HelperEndpoint,
    /// The clock and timer.
    pub clock: Arc<dyn TotpClock>,
    /// Where `TotpDone` goes.
    pub sink: Arc<dyn UiSink>,
}

/// Runs one automatic answer (see the module docs).
pub async fn totp_task(job: TotpJob) {
    let result = TotpResult::new(Arc::clone(&job.sink), job.token.attempt());
    let (outcome, waited) = answer(&job).await;
    tracing::info!(
        event = "totp_answer",
        profile_id = %job.profile_id,
        outcome = outcome.kind(),
        waited
    );
    result.send(outcome);
}

async fn answer(job: &TotpJob) -> (TotpOutcome, bool) {
    let store = Arc::clone(&job.store);
    let id = job.profile_id;
    let read = spawn_blocking_traced(move || store.get_totp(id)).await;
    let secret = match read {
        Ok(Ok(secret)) => secret,
        Ok(Err(e)) => return (TotpOutcome::Unavailable(e), false),
        Err(_) => return (TotpOutcome::SendFailed, false),
    };
    let plan = plan_answer(job.clock.unix_millis());
    let waited = !plan.wait.is_zero();
    if waited {
        job.clock.sleep(plan.wait).await;
    }
    let code = code_at(&secret, plan.counter);
    drop(secret);
    if !job.token.is_live() {
        return (TotpOutcome::Stale, waited);
    }
    let request = Request::ProvideOtp { code };
    let frame = encode_zeroizing(&request);
    drop(request);
    let outcome = match frame {
        Ok(frame) => match outcome_of(&helper_client::command_frame(&job.helper, &frame).await) {
            OtpOutcome::Sent => TotpOutcome::Sent,
            OtpOutcome::NotAwaiting => TotpOutcome::NotAwaiting,
            OtpOutcome::Failed => TotpOutcome::SendFailed,
        },
        Err(_) => TotpOutcome::SendFailed,
    };
    (outcome, waited)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<UiMsg>>);

    impl UiSink for Recorder {
        fn send(&self, msg: UiMsg) -> bool {
            self.0.lock().unwrap().push(msg);
            true
        }
    }

    /// The result is sent exactly once, `SendFailed` on drop.
    #[test]
    fn result_sent_once() {
        let mut auto = ocui_core::otp_auto::AutoOtp::new();
        let id = ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap();
        let label = ocui_core::ipc::OtpLabel::from_line(b"Code:").unwrap();
        let fx = auto.on_requested(id, label, std::time::Instant::now());
        let [ocui_core::otp_auto::AutoEffect::ReadTotp { token, .. }] = fx.as_slice() else {
            panic!("{fx:?}")
        };
        let attempt = token.attempt();
        let sink = Arc::new(Recorder::default());
        TotpResult::new(sink.clone(), attempt).send(TotpOutcome::Sent);
        drop(TotpResult::new(sink.clone(), attempt));
        assert_eq!(
            *sink.0.lock().unwrap(),
            [
                UiMsg::TotpDone {
                    attempt,
                    outcome: TotpOutcome::Sent
                },
                UiMsg::TotpDone {
                    attempt,
                    outcome: TotpOutcome::SendFailed
                }
            ]
        );
    }

    /// The system clock reads a time after 2020 and sleeps.
    #[tokio::test]
    async fn system_clock() {
        let c = SystemTotpClock;
        assert!(c.unix_millis() > 1_577_836_800_000);
        c.sleep(Duration::from_millis(1)).await;
    }
}
