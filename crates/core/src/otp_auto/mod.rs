//! Answering a gateway's code prompt from a stored TOTP secret (task 019): one state value,
//! [`AutoOtp`], on the main thread, that decides per `OtpRequested` whether the Agent reads the
//! Profile's TOTP secret and answers by itself ([`AutoEffect::ReadTotp`]) or opens 018's dialog
//! ([`AutoEffect::Dialog`]). No OS call, no thread: the caller runs the effects.
//!
//! Transitions (closed; the `match`es on `TunnelState` and `ExitReason` are exhaustive, so a new
//! kind fails to compile until it is placed; every pair not listed changes nothing):
//!
//! | input | condition | next | effect |
//! | --- | --- | --- | --- |
//! | `on_requested(p, label, now)` | `p` is manual | pending none, answered none | `Dialog{p, label, now}` |
//! | `on_requested(p, label, now)` | `p` is automatic | pending = a new attempt (the old one disarmed), answered = `p` | `ReadTotp{p, token}` |
//! | `on_done(a, _)` | `a` is not the pending attempt | unchanged | — |
//! | `on_done(a, Sent)` | pending | pending none (answered stays) | — |
//! | `on_done(a, NotAwaiting \| Stale)` | pending | pending none, answered none | — |
//! | `on_done(a, SendFailed \| Unavailable(_))` | pending | pending none, answered none | `Dialog{p, label, requested_at}` |
//! | `AwaitingOtp{q}`, `Connecting{q}` | `q` is the pending Profile, or nothing is pending | unchanged | — |
//! | `AwaitingOtp{q}`, `Connecting{q}` | `q` is not the pending Profile | pending none | — |
//! | `Connected{q}` | — | `q` automatic again, answered none, pending none | — |
//! | `Exited{q, AuthFailed \| UnexpectedPrompt}` | answered = `q` | `q` manual, answered none, pending none | — |
//! | every other `Exited`, `Idle`, `Disconnecting`, `Suspended` | — | answered none, pending none | — |
//! | `on_helper_down`, `on_quit` | — | answered none, pending none | — |
//!
//! "Pending" is the attempt whose task is reading the Keychain or waiting to send; its
//! [`LiveToken`] is live exactly while it is pending: [`AutoOtp`]'s one writer of the pending
//! attempt also writes the token's cell, so every row that ends it disarms the token. The manual
//! set lives in memory only. `Debug` prints Profile ids, the attempt number and the manual count;
//! never a label.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::credentials::CredentialError;
use crate::ipc::{ExitReason, OtpLabel, TunnelState};
use crate::profile::ProfileId;

/// One automatic answer's number (never 0; unique in the process).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AttemptId(u64);

impl AttemptId {
    /// The number.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Whether an attempt is still the pending one; read by the answering task right before it
/// encodes the code.
#[derive(Clone)]
pub struct LiveToken {
    cell: Arc<AtomicU64>,
    attempt: AttemptId,
}

impl LiveToken {
    /// `true` while the attempt is the pending one.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.cell.load(Ordering::SeqCst) == self.attempt.0
    }

    /// The attempt.
    #[must_use]
    pub const fn attempt(&self) -> AttemptId {
        self.attempt
    }
}

/// Two tokens are equal when they name the same attempt.
impl PartialEq for LiveToken {
    fn eq(&self, other: &Self) -> bool {
        self.attempt == other.attempt
    }
}

impl Eq for LiveToken {}

impl fmt::Debug for LiveToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveToken")
            .field("attempt", &self.attempt.0)
            .finish_non_exhaustive()
    }
}

/// How an automatic answer ended (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotpOutcome {
    /// The Helper wrote the code (`Connecting`).
    Sent,
    /// The Helper was not asking for a code any more (`Refused{NotAwaitingOtp}`).
    NotAwaiting,
    /// The attempt stopped being the pending one before its code was encoded; nothing was sent.
    Stale,
    /// Any other reply, no reply, or the frame could not be encoded.
    SendFailed,
    /// The TOTP secret could not be read (`NotFound`, `Locked`, `AccessDenied`, `InvalidTotp`, …).
    Unavailable(CredentialError),
}

impl TotpOutcome {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::NotAwaiting => "not_awaiting",
            Self::Stale => "stale",
            Self::SendFailed => "send_failed",
            Self::Unavailable(CredentialError::NotFound) => "no_secret",
            Self::Unavailable(_) => "unavailable",
        }
    }
}

/// What the caller does (closed list).
#[derive(Debug, PartialEq, Eq)]
pub enum AutoEffect {
    /// Read Profile `profile_id`'s TOTP secret on a worker and answer with it while `token` is
    /// live.
    ReadTotp {
        /// The Profile.
        profile_id: ProfileId,
        /// The attempt's token.
        token: LiveToken,
    },
    /// Open 018's dialog (its countdown from `requested_at`).
    Dialog {
        /// The Profile.
        profile_id: ProfileId,
        /// The prompt's label.
        label: OtpLabel,
        /// When the request reached the Agent.
        requested_at: Instant,
    },
}

struct Pending {
    profile_id: ProfileId,
    attempt: AttemptId,
    label: OtpLabel,
    requested_at: Instant,
}

/// The auto-answer state. See the module docs.
pub struct AutoOtp {
    cell: Arc<AtomicU64>,
    next: u64,
    pending: Option<Pending>,
    answered: Option<ProfileId>,
    manual: BTreeSet<ProfileId>,
}

impl Default for AutoOtp {
    fn default() -> Self {
        Self {
            cell: Arc::new(AtomicU64::new(0)),
            next: 0,
            pending: None,
            answered: None,
            manual: BTreeSet::new(),
        }
    }
}

impl fmt::Debug for AutoOtp {
    /// Prints ids, the attempt number and the manual count; never the label.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AutoOtp")
            .field(
                "pending",
                &self.pending.as_ref().map(|p| (p.profile_id, p.attempt.0)),
            )
            .field("answered", &self.answered)
            .field("manual", &self.manual.len())
            .finish_non_exhaustive()
    }
}

impl AutoOtp {
    /// Every Profile automatic, nothing pending.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The only writer of `pending`: it also stores the attempt (0 for none) in the token cell.
    fn set_pending(&mut self, pending: Option<Pending>) -> Option<Pending> {
        let value = pending.as_ref().map_or(0, |p| p.attempt.0);
        self.cell.store(value, Ordering::SeqCst);
        std::mem::replace(&mut self.pending, pending)
    }

    fn clear(&mut self) {
        let _ = self.set_pending(None);
        self.answered = None;
    }

    /// Whether `id` is in its manual round (its next prompt opens the dialog).
    #[must_use]
    pub fn is_manual(&self, id: ProfileId) -> bool {
        self.manual.contains(&id)
    }

    /// The Helper asks a code for `profile_id` with `label`, at `now`.
    pub fn on_requested(
        &mut self,
        profile_id: ProfileId,
        label: OtpLabel,
        now: Instant,
    ) -> Vec<AutoEffect> {
        if self.manual.contains(&profile_id) {
            self.clear();
            tracing::info!(event = "totp_manual_round", profile_id = %profile_id);
            return vec![AutoEffect::Dialog {
                profile_id,
                label,
                requested_at: now,
            }];
        }
        self.next = self.next.wrapping_add(1).max(1);
        let attempt = AttemptId(self.next);
        let _ = self.set_pending(Some(Pending {
            profile_id,
            attempt,
            label,
            requested_at: now,
        }));
        self.answered = Some(profile_id);
        vec![AutoEffect::ReadTotp {
            profile_id,
            token: LiveToken {
                cell: Arc::clone(&self.cell),
                attempt,
            },
        }]
    }

    /// The task of `attempt` ended with `outcome`.
    pub fn on_done(&mut self, attempt: AttemptId, outcome: TotpOutcome) -> Vec<AutoEffect> {
        if self.pending.as_ref().map(|p| p.attempt) != Some(attempt) {
            return Vec::new();
        }
        let Some(p) = self.set_pending(None) else {
            return Vec::new();
        };
        match outcome {
            TotpOutcome::Sent => Vec::new(),
            TotpOutcome::NotAwaiting | TotpOutcome::Stale => {
                self.answered = None;
                Vec::new()
            }
            TotpOutcome::SendFailed | TotpOutcome::Unavailable(_) => {
                self.answered = None;
                vec![AutoEffect::Dialog {
                    profile_id: p.profile_id,
                    label: p.label,
                    requested_at: p.requested_at,
                }]
            }
        }
    }

    /// A Tunnel state.
    pub fn on_state(&mut self, state: &TunnelState) {
        match state {
            TunnelState::AwaitingOtp { profile_id } | TunnelState::Connecting { profile_id } => {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.profile_id != *profile_id)
                {
                    let _ = self.set_pending(None);
                }
            }
            TunnelState::Connected { profile_id, .. } => {
                if self.manual.remove(profile_id) {
                    tracing::info!(event = "totp_automatic_again", profile_id = %profile_id);
                }
                self.clear();
            }
            TunnelState::Exited {
                profile_id, reason, ..
            } => {
                let rejected = match reason {
                    ExitReason::AuthFailed | ExitReason::UnexpectedPrompt => true,
                    ExitReason::CertUntrusted { .. }
                    | ExitReason::CertMismatch { .. }
                    | ExitReason::CookieRejected
                    | ExitReason::OtpTimeout
                    | ExitReason::Exited { .. } => false,
                };
                if rejected && self.answered == Some(*profile_id) {
                    self.manual.insert(*profile_id);
                    tracing::info!(event = "totp_code_rejected", profile_id = %profile_id);
                }
                self.clear();
            }
            TunnelState::Idle {}
            | TunnelState::Disconnecting {}
            | TunnelState::Suspended { .. } => {
                self.clear();
            }
        }
    }

    /// The Helper went down.
    pub fn on_helper_down(&mut self) {
        self.clear();
    }

    /// The Agent quits.
    pub fn on_quit(&mut self) {
        self.clear();
    }
}
